//! Brings the window back when its web view's page process dies (a crash playing a video, for one). Without this the
//! window stayed blank and unresponsive while the core went on (toasts still came). The page is loaded again and asks
//! the core for its state as on start; if WebView2's whole browser process went, the app restarts. Each one is logged
//! and reported to omnia's server by itself (`crash_reports`), with rate limits so a bad page or broken runtime cannot
//! trap the app in an endless reload or restart loop.

use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tauri::{AppHandle, Manager};

/// Sliding window for page/render process reloads.
const RELOAD_WINDOW: Duration = Duration::from_secs(60);
/// Maximum automatic reloads allowed within [`RELOAD_WINDOW`].
const MAX_RELOADS_IN_WINDOW: usize = 3;
/// Increasing delay before the 1st, 2nd, and 3rd reload within [`RELOAD_WINDOW`].
const RELOAD_BACKOFFS: [Duration; MAX_RELOADS_IN_WINDOW] = [
    Duration::ZERO,
    Duration::from_millis(500),
    Duration::from_secs(2),
];

/// Sliding window for Windows WebView2 browser-process restarts (5 minutes).
#[cfg_attr(not(windows), allow(dead_code))]
const RESTART_WINDOW_SECS: u64 = 5 * 60;
/// Maximum automatic app restarts allowed within [`RESTART_WINDOW_SECS`].
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_RESTARTS_IN_WINDOW: usize = 2;
/// File inside `omnia_core::matrix::store::data_dir()` storing recent automatic restart timestamps.
#[cfg_attr(not(windows), allow(dead_code))]
const RESTARTS_FILE: &str = "webview_restarts.json";

/// Sliding-window rate limiter with increasing backoff for page/render process reloads.
#[derive(Default)]
struct ReloadGuard {
    reloads: Vec<Instant>,
}

impl ReloadGuard {
    fn new() -> Self {
        Self::default()
    }

    #[cfg_attr(not(any(windows, target_os = "linux", target_os = "macos")), allow(dead_code))]
    fn record(&mut self) -> Option<Duration> {
        self.record_at(Instant::now())
    }

    /// Records a crash at `now` and returns the backoff delay before reloading, or `None` if the cap is exceeded.
    fn record_at(&mut self, now: Instant) -> Option<Duration> {
        self.reloads.retain(|&at| now.saturating_duration_since(at) < RELOAD_WINDOW);
        let attempt = self.reloads.len();
        if attempt >= MAX_RELOADS_IN_WINDOW {
            return None;
        }
        self.reloads.push(now);
        Some(RELOAD_BACKOFFS[attempt])
    }
}

/// Prunes restart timestamps outside `[now_secs - window_secs, now_secs]` and records `now_secs` if under `max_restarts`.
/// Returns `true` when an automatic restart is permitted.
#[cfg_attr(not(windows), allow(dead_code))]
fn record_restart_in_window(timestamps: &mut Vec<u64>, now_secs: u64, window_secs: u64, max_restarts: usize) -> bool {
    timestamps.retain(|&t| t <= now_secs && now_secs - t < window_secs);
    if timestamps.len() >= max_restarts {
        return false;
    }
    timestamps.push(now_secs);
    true
}

/// Persists recent browser-process restart timestamps under `data_dir` so the cap survives across app restarts.
/// Returns `true` when another automatic restart is allowed.
#[cfg_attr(not(windows), allow(dead_code))]
fn try_record_browser_restart(data_dir: &Path, now_secs: u64) -> bool {
    let path = data_dir.join(RESTARTS_FILE);
    let mut timestamps: Vec<u64> = std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let allowed = record_restart_in_window(&mut timestamps, now_secs, RESTART_WINDOW_SECS, MAX_RESTARTS_IN_WINDOW);
    if let Err(e) = std::fs::create_dir_all(data_dir)
        .and_then(|()| serde_json::to_vec(&timestamps).map_err(std::io::Error::other))
        .and_then(|bytes| std::fs::write(&path, bytes))
    {
        tracing::warn!("Couldn't save web view restart history: {e}");
    }
    allowed
}

#[cfg_attr(not(windows), allow(dead_code))]
fn now_unix_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn watch(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let handle = app.clone();
    let result = window.with_webview(move |webview| {
        #[cfg(windows)]
        windows::watch(webview, handle);
        #[cfg(target_os = "linux")]
        linux::watch(webview, handle);
        #[cfg(target_os = "macos")]
        macos::watch(webview, handle);
        #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
        let _ = webview;
    });
    if let Err(e) = result {
        tracing::warn!("Couldn't watch the web view for crashes: {e}");
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::sync::Mutex;

    use tauri::{AppHandle, Manager};
    use webkit2gtk::{WebViewExt, WebProcessTerminationReason};

    use super::{MAX_RELOADS_IN_WINDOW, RELOAD_WINDOW, ReloadGuard};

    pub fn watch(webview: tauri::webview::PlatformWebview, app: AppHandle) {
        let guard = Mutex::new(ReloadGuard::new());
        webview.inner().connect_web_process_terminated(move |view, reason| {
            let reason = match reason {
                WebProcessTerminationReason::Crashed => "crashed",
                WebProcessTerminationReason::ExceededMemoryLimit => "ran out of memory",
                WebProcessTerminationReason::TerminatedByApi => return,
                _ => "stopped",
            };
            crate::crash_reports::send_webview_crash(&app, &format!("page process {reason}"));
            let delay = guard.lock().unwrap_or_else(|e| e.into_inner()).record();
            match delay {
                Some(d) if d.is_zero() => {
                    tracing::error!("The web view's page process {reason}; loading the page again");
                    view.reload();
                }
                Some(d) => {
                    tracing::error!(
                        "The web view's page process {reason}; loading the page again in {}ms",
                        d.as_millis()
                    );
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(d).await;
                        let reload_app = app.clone();
                        let _ = app.run_on_main_thread(move || {
                            if let Some(window) = reload_app.get_webview_window("main") {
                                let _ = window.with_webview(|wv| wv.inner().reload());
                            }
                        });
                    });
                }
                None => {
                    tracing::error!(
                        "The web view's page process {reason} more than {} times in {}s; stopping automatic reloads",
                        MAX_RELOADS_IN_WINDOW,
                        RELOAD_WINDOW.as_secs()
                    );
                }
            }
        });
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{Arc, Mutex};

    use tauri::{AppHandle, Manager};

    use super::{MAX_RELOADS_IN_WINDOW, RELOAD_WINDOW, ReloadGuard};

    /// Loads the page again (main thread, where Tauri's `with_webview` callback and WebKit's delegate run).
    fn reload(app: &AppHandle) {
        if let Some(window) = app.get_webview_window("main")
            && let Err(e) = window.reload()
        {
            tracing::warn!("Couldn't load the page again: {e}");
        }
    }

    pub fn watch(webview: tauri::webview::PlatformWebview, app: AppHandle) {
        let guard = Mutex::new(ReloadGuard::new());
        let on_crash: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            crate::crash_reports::send_webview_crash(&app, "WKWebView's content process stopped");
            let delay = guard.lock().unwrap_or_else(|e| e.into_inner()).record();
            match delay {
                Some(d) if d.is_zero() => {
                    tracing::error!("WKWebView's content process stopped; loading the page again");
                    reload(&app);
                }
                Some(d) => {
                    tracing::error!(
                        "WKWebView's content process stopped; loading the page again in {}ms",
                        d.as_millis()
                    );
                    let app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        tokio::time::sleep(d).await;
                        let reload_app = app.clone();
                        let _ = app.run_on_main_thread(move || reload(&reload_app));
                    });
                }
                None => {
                    tracing::error!(
                        "WKWebView's content process stopped more than {} times in {}s; stopping automatic reloads",
                        MAX_RELOADS_IN_WINDOW,
                        RELOAD_WINDOW.as_secs()
                    );
                }
            }
        });
        if let Err(e) = omnia_os::install_wkwebview_crash_handler(webview.inner(), on_crash) {
            tracing::warn!("Couldn't watch WKWebView for crashes: {e:#}");
        }
    }
}

#[cfg(windows)]
mod windows {
    use std::sync::Mutex;

    use tauri::{AppHandle, Manager};
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED, COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    use webview2_com::ProcessFailedEventHandler;

    use super::{
        MAX_RELOADS_IN_WINDOW, MAX_RESTARTS_IN_WINDOW, RELOAD_WINDOW, RESTART_WINDOW_SECS, ReloadGuard, now_unix_secs,
        try_record_browser_restart,
    };

    pub fn watch(webview: tauri::webview::PlatformWebview, app: AppHandle) {
        let guard = Mutex::new(ReloadGuard::new());
        let result = unsafe {
            let Ok(core) = webview.controller().CoreWebView2() else { return };
            let handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
                let kind = match &args {
                    Some(args) => {
                        let mut kind = Default::default();
                        args.ProcessFailedKind(&mut kind)?;
                        kind
                    }
                    None => return Ok(()),
                };
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                    let data_dir = omnia_core::matrix::store::data_dir();
                    // Sent at the next start, which restarting now would cut off.
                    omnia_core::bug_report::keep_crash(&data_dir, "web view: WebView2's browser process exited");
                    if try_record_browser_restart(&data_dir, now_unix_secs()) {
                        tracing::error!("WebView2's browser process exited; restarting omnia");
                        app.restart();
                    } else {
                        tracing::error!(
                            "WebView2's browser process exited more than {} times in {}s; not restarting automatically",
                            MAX_RESTARTS_IN_WINDOW,
                            RESTART_WINDOW_SECS
                        );
                    }
                } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
                {
                    let what = if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED { "exited" } else { "hung" };
                    crate::crash_reports::send_webview_crash(&app, &format!("WebView2's page process {what}"));
                    let delay = guard.lock().unwrap_or_else(|e| e.into_inner()).record();
                    match delay {
                        Some(d) if d.is_zero() => {
                            tracing::error!("WebView2's page process {what}; loading the page again");
                            if let Some(view) = sender {
                                view.Reload()?;
                            }
                        }
                        Some(d) => {
                            tracing::error!(
                                "WebView2's page process {what}; loading the page again in {}ms",
                                d.as_millis()
                            );
                            let app = app.clone();
                            tauri::async_runtime::spawn(async move {
                                tokio::time::sleep(d).await;
                                let reload_app = app.clone();
                                let _ = app.run_on_main_thread(move || {
                                    if let Some(window) = reload_app.get_webview_window("main") {
                                        // Still inside the `unsafe` block above.
                                        let _ = window.with_webview(|wv| {
                                            if let Ok(core) = wv.controller().CoreWebView2() {
                                                let _ = core.Reload();
                                            }
                                        });
                                    }
                                });
                            });
                        }
                        None => {
                            tracing::error!(
                                "WebView2's page process {what} more than {} times in {}s; stopping automatic reloads",
                                MAX_RELOADS_IN_WINDOW,
                                RELOAD_WINDOW.as_secs()
                            );
                        }
                    }
                } else {
                    // A GPU or helper process: WebView2 starts it again by itself.
                    tracing::warn!("A WebView2 process failed (kind {})", kind.0);
                }
                Ok(())
            }));
            let mut token = 0i64;
            core.add_ProcessFailed(&handler, &mut token)
        };
        if let Err(e) = result {
            tracing::warn!("Couldn't watch WebView2 for crashes: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reload_guard_backs_off_then_trips_cap_and_recovers_after_window() {
        let mut guard = ReloadGuard::new();
        let t0 = Instant::now();

        assert_eq!(guard.record_at(t0), Some(Duration::ZERO));
        assert_eq!(guard.record_at(t0 + Duration::from_secs(5)), Some(Duration::from_millis(500)));
        assert_eq!(guard.record_at(t0 + Duration::from_secs(10)), Some(Duration::from_secs(2)));
        // 4th crash within the 60s window trips the cap.
        assert_eq!(guard.record_at(t0 + Duration::from_secs(15)), None);
        assert_eq!(guard.record_at(t0 + Duration::from_secs(59)), None);

        // Once the first crash falls outside the 60s window, one slot opens (with the 3rd-slot backoff).
        assert_eq!(guard.record_at(t0 + RELOAD_WINDOW), Some(Duration::from_secs(2)));
        assert_eq!(guard.record_at(t0 + RELOAD_WINDOW + Duration::from_secs(1)), None);

        // After the entire window expires with no crashes, backoff resets to immediate.
        assert_eq!(guard.record_at(t0 + RELOAD_WINDOW * 2 + Duration::from_secs(1)), Some(Duration::ZERO));
    }

    #[test]
    fn restart_window_prunes_old_and_future_entries_and_enforces_cap() {
        let mut timestamps = vec![100, 150, 9999];
        // At t = 500 with window 300s: 100 and 150 are expired (>=300s old), 9999 is in the future.
        assert!(record_restart_in_window(&mut timestamps, 500, RESTART_WINDOW_SECS, MAX_RESTARTS_IN_WINDOW));
        assert_eq!(timestamps, vec![500]);

        assert!(record_restart_in_window(&mut timestamps, 600, RESTART_WINDOW_SECS, MAX_RESTARTS_IN_WINDOW));
        assert_eq!(timestamps, vec![500, 600]);

        // 3rd restart within 5 minutes is refused.
        assert!(!record_restart_in_window(&mut timestamps, 799, RESTART_WINDOW_SECS, MAX_RESTARTS_IN_WINDOW));
        assert_eq!(timestamps, vec![500, 600]);

        // Once t = 800, 500 has expired (800 - 500 == 300), so another restart is allowed.
        assert!(record_restart_in_window(&mut timestamps, 800, RESTART_WINDOW_SECS, MAX_RESTARTS_IN_WINDOW));
        assert_eq!(timestamps, vec![600, 800]);
    }

    #[test]
    fn persisted_browser_restart_guard_survives_across_calls_and_prunes_file() {
        let dir = std::env::temp_dir().join(format!(
            "omnia-webview-restart-test-{}-{}",
            std::process::id(),
            now_unix_secs()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        // Corrupt file is tolerated and treated as empty.
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(RESTARTS_FILE), b"not-json").unwrap();

        assert!(try_record_browser_restart(&dir, 1_000));
        assert!(try_record_browser_restart(&dir, 1_100));
        assert!(!try_record_browser_restart(&dir, 1_200));

        // After the first entry expires at 1_300, a new restart is allowed and 1_000 is pruned on disk.
        assert!(try_record_browser_restart(&dir, 1_300));
        let saved: Vec<u64> = serde_json::from_slice(&std::fs::read(dir.join(RESTARTS_FILE)).unwrap()).unwrap();
        assert_eq!(saved, vec![1_100, 1_300]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
