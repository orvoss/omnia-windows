//! Sharing a message's file with other apps: opening it with the default app, macOS's share sheet and Quick Look, and
//! copying an image to the clipboard.

use std::path::PathBuf;

use tauri::State;
use tauri_plugin_opener::OpenerExt;

use crate::AppState;

/// The private folder files handed to other apps are written to (`omnia_os::files`: the user's own cache folder, never
/// the shared `/tmp`).
fn open_folder() -> std::io::Result<PathBuf> {
    omnia_os::files::private_dir("open")
}

/// Writes a message's file (`key` from its media) to a new private folder under its own name and opens it with the
/// system's default app. Files of earlier calls are removed once stale (see [`write_temp`]).
#[tauri::command]
pub async fn open_media_with(app: tauri::AppHandle, state: State<'_, AppState>, key: String, filename: String) -> Result<(), String> {
    let (bytes, _) = media_bytes(&state, &key, "That file can't be opened").await?;
    open_bytes(&app, bytes, &filename).await
}

/// Writes `bytes` to a new private folder as `filename` and opens it.
async fn open_bytes(app: &tauri::AppHandle, bytes: Vec<u8>, filename: &str) -> Result<(), String> {
    let path = write_temp(bytes, filename).await.map_err(|e| format!("Couldn't open the file: {e}"))?;
    app.opener().open_path(path.to_string_lossy(), None::<&str>).map_err(|e| format!("Couldn't open the file: {e}"))?;
    Ok(())
}

/// Writes `bytes` as `filename` (made safe, [`omnia_core::file_names::safe_file_name`]) to a new folder of its own in
/// the private folder and returns its path. Each call has its own folder, so previews open at once keep their files;
/// only ones older than [`omnia_os::files::STALE_AFTER`] are removed.
async fn write_temp(bytes: Vec<u8>, filename: &str) -> std::io::Result<PathBuf> {
    let name = omnia_core::file_names::safe_file_name(filename);
    tauri::async_runtime::spawn_blocking(move || write_temp_in(&open_folder()?, &bytes, &name))
        .await
        .map_err(std::io::Error::other)?
}

fn write_temp_in(root: &std::path::Path, bytes: &[u8], name: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;

    omnia_os::files::prune_stale(root, omnia_os::files::STALE_AFTER);
    let path = omnia_os::files::unique_subdir(root)?.join(name);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    file.write_all(bytes)?;
    Ok(path)
}

/// A message's file (`key` from its media) and its type, downloaded (or from the cache).
async fn media_bytes(state: &State<'_, AppState>, key: &str, refusal: &str) -> Result<(Vec<u8>, String), String> {
    if !omnia_core::matrix::media::is_media_key(key) {
        return Err(refusal.to_owned());
    }
    state.session().await?.media(key, None).await.map_err(|e| {
        tracing::warn!("{e:#}");
        e.to_string()
    })
}

/// Shows macOS's share sheet for a message's file (written to the private folder as `filename`), pointing at
/// (`x`, `y`) in the window, in CSS pixels from its top-left. macOS only.
#[tauri::command]
pub async fn share_media(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    key: String,
    filename: String,
    x: f64,
    y: f64,
) -> Result<(), String> {
    let (bytes, _) = media_bytes(&state, &key, "That file can't be shared").await?;
    let path = write_temp(bytes, &filename).await.map_err(|e| format!("Couldn't share the file: {e}"))?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let main_app = app.clone();
    app.run_on_main_thread(move || {
        let _ = tx.send(show_share_sheet(&main_app, &path, x, y));
    })
    .map_err(|e| format!("Couldn't share the file: {e}"))?;
    rx.await.map_err(|_| "Couldn't share the file".to_owned())?
}

/// The share sheet, on the main thread.
fn show_share_sheet(app: &tauri::AppHandle, path: &std::path::Path, x: f64, y: f64) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;

        let window = app.get_webview_window("main").ok_or_else(|| "No window to share from".to_owned())?;
        let view = window.ns_view().map_err(|e| format!("Couldn't share the file: {e}"))?;
        omnia_os::show_share_sheet(view, path, x, y).map_err(|e| format!("Couldn't share the file: {e:#}"))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, path, x, y);
        Err("Sharing is only available on macOS".to_owned())
    }
}

/// Previews a message's file (written to the private folder as `filename`) in macOS's Quick Look. macOS only.
#[tauri::command]
pub async fn quick_look_media(state: State<'_, AppState>, key: String, filename: String) -> Result<(), String> {
    let (bytes, _) = media_bytes(&state, &key, "That file can't be previewed").await?;
    let path = write_temp(bytes, &filename).await.map_err(|e| format!("Couldn't preview the file: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || omnia_os::quick_look_file(&path))
        .await
        .map_err(|e| format!("Couldn't preview the file: {e}"))?
        .map_err(|e| format!("Couldn't preview the file: {e:#}"))
}

/// Puts a message's image on the clipboard (as the user's own copy: Clipboard Sync sends it on like any other).
#[tauri::command]
pub async fn copy_media_image(app: tauri::AppHandle, state: State<'_, AppState>, key: String) -> Result<(), String> {
    let (bytes, mime) = media_bytes(&state, &key, "That image can't be copied").await?;
    tauri::async_runtime::spawn_blocking(move || crate::desktop::write_image_to_clipboard_now(&app, bytes, &mime))
        .await
        .map_err(|e| format!("Couldn't copy the image: {e}"))?
}

/// Downloads a Telegram comment's file, writes it to the private folder under `filename` and opens it with the
/// system's default app (see [`open_media_with`]).
#[tauri::command]
pub async fn open_telegram_comment_file(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    room: String,
    event_id: String,
    comment: i64,
    filename: String,
) -> Result<(), String> {
    let (bytes, _) = state.session().await?.telegram_comment_file(&room, &event_id, comment).await.map_err(|e| {
        tracing::warn!("{e:#}");
        e.to_string()
    })?;
    open_bytes(&app, bytes, &filename).await
}

#[cfg(test)]
mod tests {
    use super::write_temp_in;

    #[test]
    fn files_opened_at_once_keep_their_own_folders() {
        let base = std::env::temp_dir().join(format!("omnia-share-test-{}", omnia_os::files::unique_name()));
        let root = omnia_os::files::private_dir_in(&base, "open").unwrap();
        let first = write_temp_in(&root, b"one", "a.pdf").unwrap();
        let second = write_temp_in(&root, b"two", "a.pdf").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        assert_eq!(std::fs::read(&second).unwrap(), b"two");
        assert!(first.starts_with(&root) && second.starts_with(&root));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
