//! `matrix:` links from other apps open in omnia, at the message: To-Do's link back to a task's message ("Make task",
//! `todo.rs`), or any app's. omnia registers itself for the scheme (the installer on Windows, and each start, which
//! also covers the AppImage); a link that starts omnia, or reaches the running one through the single-instance
//! plugin, is handed to the window, which opens it like a link in a message (`openMatrixLink`).

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_deep_link::DeepLinkExt;

/// The link that came before the window was listening (one that started omnia).
#[derive(Default)]
pub struct PendingLink(Mutex<Option<String>>);

pub fn setup(app: &AppHandle) {
    // Development builds leave the computer's handler alone.
    #[cfg(not(debug_assertions))]
    if let Err(e) = app.deep_link().register_all() {
        tracing::warn!("Couldn't register omnia for matrix: links: {e}");
    }
    if let Ok(Some(urls)) = app.deep_link().get_current() {
        open(app, urls);
    }
    let handle = app.clone();
    app.deep_link().on_open_url(move |event| open(&handle, event.urls()));
}

fn open(app: &AppHandle, urls: Vec<url::Url>) {
    let Some(link) = urls.into_iter().rev().find(|u| u.scheme() == "matrix").map(String::from) else { return };
    crate::desktop::show_window(app);
    *app.state::<PendingLink>().0.lock().unwrap_or_else(|e| e.into_inner()) = Some(link.clone());
    let _ = app.emit("open-link", link);
}

/// The link that's waiting, once: the window asks when it's ready, in case the link came before it listened.
#[tauri::command]
pub fn take_pending_link(pending: State<'_, PendingLink>) -> Option<String> {
    pending.0.lock().unwrap_or_else(|e| e.into_inner()).take()
}
