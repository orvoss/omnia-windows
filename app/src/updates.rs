//! Updates through omnia-server's `updates` service, which reads this repo's GitHub releases (the repo is private,
//! so the app can't read them itself). The service only answers signed-in omnia sessions, so the check sends the
//! session's access token. Builds are signed with the updater key; the plugin refuses anything else.

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_updater::UpdaterExt;

use crate::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    version: String,
    notes: Option<String>,
}

/// Looks for a newer build. Returns it, or `None` when this is the newest.
#[tauri::command]
pub async fn check_for_update(app: AppHandle, state: State<'_, AppState>) -> Result<Option<UpdateInfo>, String> {
    if cfg!(debug_assertions) {
        return Ok(None);
    }
    let base = omnia_core::config::homeserver_url();
    if base.is_empty() {
        return Ok(None);
    }
    let endpoint = tauri::Url::parse(&format!("{}/_omnia/updates/windows/latest.json", base.trim_end_matches('/')))
        .map_err(|e| e.to_string())?;
    let token = state.session().await?.access_token().ok_or("Not signed in")?;
    let update = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|e| e.to_string())?
        .header("Authorization", format!("Bearer {token}"))
        .map_err(|e| e.to_string())?
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| {
            tracing::warn!("Update check failed: {e}");
            match e {
                tauri_plugin_updater::Error::TargetNotFound(_) | tauri_plugin_updater::Error::TargetsNotFound(_) => {
                    "No update for this platform in the latest release".to_owned()
                }
                other => other.to_string(),
            }
        })?;
    let info = update.as_ref().map(|u| UpdateInfo { version: u.version.clone(), notes: u.body.clone() });
    *state.update.lock().await = update;
    Ok(info)
}

/// Downloads and installs the update found by [`check_for_update`], then restarts omnia. The update stays found
/// until it's installed, so one that fails to download can be tried again; a second click while it downloads is told
/// so.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let Some(_installing) = Installing::begin(&state.installing) else { return Err("The update is already installing".into()) };
    let update = found(&state.update).await?;
    update.download_and_install(|_, _| {}, || {}).await.map_err(|e| {
        tracing::warn!("Installing the update failed: {e}");
        e.to_string()
    })?;
    #[cfg(target_os = "linux")]
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        match relaunch_appimage(&appimage) {
            Ok(()) => {
                app.exit(0);
                // `exit` only asks the event loop to stop; this command doesn't return.
                return std::future::pending().await;
            }
            Err(e) => tracing::warn!("Couldn't restart the AppImage cleanly, restarting the usual way: {e}"),
        }
    }
    app.restart();
}

/// One install at a time: held while an update downloads and installs, let go when that ends (failed or not).
struct Installing<'a>(&'a AtomicBool);

impl<'a> Installing<'a> {
    fn begin(flag: &'a AtomicBool) -> Option<Self> {
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok().then_some(Installing(flag))
    }
}

impl Drop for Installing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The update to install, left in place (not taken) so a failed download can be retried without checking again.
async fn found<T: Clone>(slot: &tokio::sync::Mutex<Option<T>>) -> Result<T, String> {
    slot.lock().await.clone().ok_or_else(|| "No update to install".to_owned())
}

/// Starts the updated AppImage once this one has gone, outside the old one's mount.
///
/// Tauri's restart starts the new AppImage from inside the old one: in its folder (AppRun's `cd` into the mount) and
/// with its environment (search paths into the mount). The new AppImage's own mount process then keeps the old mount
/// in use, so the old AppImage (by then deleted) never unmounts and its process stays behind after every update. So
/// the new one starts from where omnia was first started, without the old mount's paths, and only after this process
/// has exited (and given up the single-instance name it would otherwise hand its start to). It also starts without
/// the descriptors this process inherited from the old AppImage's runtime (the read end of its keep-alive pipe, fd 3,
/// and a directory fd on its mount, fd 1023): carried into the new omnia and its web view processes, they kept the
/// old mount's process alive for as long as the new omnia ran (found on the owner's PC, 2026-11-11).
#[cfg(target_os = "linux")]
fn relaunch_appimage(appimage: &std::ffi::OsStr) -> std::io::Result<()> {
    use std::process::{Command, Stdio};

    let appdir = std::env::var("APPDIR").ok().filter(|d| !d.is_empty());
    let dir = std::env::var_os("OWD")
        .map(std::path::PathBuf::from)
        .filter(|d| d.is_dir())
        .or_else(|| std::env::var_os("HOME").map(std::path::PathBuf::from))
        .unwrap_or_else(|| "/".into());

    let mut command = Command::new("/bin/sh");
    // Waits up to 15 s for this process to go, then starts the AppImage in its place.
    command
        .arg("-c")
        .arg(r#"i=0; while kill -0 "$1" 2>/dev/null && [ $i -lt 150 ]; do sleep 0.1; i=$((i+1)); done; exec "$2""#)
        .arg("omnia-restart")
        .arg(std::process::id().to_string())
        .arg(appimage)
        .current_dir(dir)
        .stdin(Stdio::null())
        .env_clear()
        .envs(clean_env(std::env::vars_os(), appdir.as_deref()));
    // SAFETY: between fork and exec only `close_range`, a plain system call, runs.
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| {
            if libc::close_range(3, libc::c_uint::MAX, 0) != 0 {
                // Kernels before 5.9: close them one by one.
                for fd in 3..=1024 {
                    libc::close(fd);
                }
            }
            Ok(())
        });
    }
    command.spawn().map(|_| ())
}

/// The environment without what an AppImage's start added: its own variables, and every search path into its mount
/// (a variable left empty is dropped).
#[cfg(target_os = "linux")]
fn clean_env(
    vars: impl Iterator<Item = (std::ffi::OsString, std::ffi::OsString)>,
    appdir: Option<&str>,
) -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    const APPIMAGE_VARS: [&str; 4] = ["APPDIR", "APPIMAGE", "ARGV0", "OWD"];
    vars.filter(|(k, _)| !APPIMAGE_VARS.iter().any(|v| k == v))
        .filter_map(|(k, v)| {
            let Some(appdir) = appdir else { return Some((k, v)) };
            let Some(value) = v.to_str() else { return Some((k, v)) };
            if !value.contains(appdir) {
                return Some((k, v));
            }
            let kept: Vec<&str> = value.split(':').filter(|p| !p.is_empty() && !p.starts_with(appdir)).collect();
            (!kept.is_empty()).then(|| (k, kept.join(":").into()))
        })
        .collect()
}

#[cfg(test)]
mod install_tests {
    use super::*;

    #[test]
    fn only_one_install_runs_at_a_time() {
        let flag = AtomicBool::new(false);
        let first = Installing::begin(&flag).expect("nothing was installing");
        assert!(Installing::begin(&flag).is_none(), "a second install started alongside the first");
        drop(first);
        assert!(Installing::begin(&flag).is_some(), "a failed install kept the next one from starting");
    }

    #[tokio::test]
    async fn a_failed_install_leaves_the_update_to_retry() {
        let slot = tokio::sync::Mutex::new(Some("26.11.2"));
        let flag = AtomicBool::new(false);
        for _ in 0..2 {
            let _installing = Installing::begin(&flag).unwrap();
            let update = found(&slot).await.unwrap();
            // The download fails here; the update must still be there for the retry.
            assert_eq!(update, "26.11.2");
        }
        assert_eq!(*slot.lock().await, Some("26.11.2"));
        assert!(found(&tokio::sync::Mutex::new(None::<&str>)).await.is_err());
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::clean_env;
    use std::ffi::OsString;

    fn env(pairs: &[(&str, &str)]) -> Vec<(OsString, OsString)> {
        pairs.iter().map(|(k, v)| (OsString::from(k), OsString::from(v))).collect()
    }

    #[test]
    fn the_old_mount_is_left_out_of_the_restart() {
        let m = "/tmp/.mount_omnia.AB12";
        let vars = env(&[
            ("APPDIR", m),
            ("APPIMAGE", "/home/d/Applications/omnia.AppImage"),
            ("OWD", "/home/d"),
            ("PATH", "/tmp/.mount_omnia.AB12/usr/bin/:/usr/local/bin:/usr/bin"),
            ("LD_LIBRARY_PATH", "/tmp/.mount_omnia.AB12/usr/lib/:/tmp/.mount_omnia.AB12/lib/:"),
            ("XDG_DATA_DIRS", "/tmp/.mount_omnia.AB12/usr/share:/usr/share:/usr/local/share"),
            ("GTK_EXE_PREFIX", "/tmp/.mount_omnia.AB12//usr"),
            ("HOME", "/home/d"),
        ]);
        assert_eq!(
            clean_env(vars.into_iter(), Some(m)),
            env(&[("PATH", "/usr/local/bin:/usr/bin"), ("XDG_DATA_DIRS", "/usr/share:/usr/local/share"), ("HOME", "/home/d")])
        );
    }

    #[test]
    fn without_a_mount_only_the_appimage_variables_go() {
        let vars = env(&[("APPIMAGE", "/a.AppImage"), ("PATH", "/usr/bin")]);
        assert_eq!(clean_env(vars.into_iter(), None), env(&[("PATH", "/usr/bin")]));
    }
}
