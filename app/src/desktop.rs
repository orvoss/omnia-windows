//! The desktop around the window: the tray icon, closing to the tray, starting with the computer, toasts, and the
//! unread count on the tray icon and the taskbar.
//!
//! The settings here belong to this computer (`desktop.json` in the app's config folder), not the account: the
//! phone's per-network Android channels become the per-network sounds here.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use omnia_core::matrix::relay::RelaySettings;
use omnia_core::omnia::network::Network;
use omnia_core::omnia::notification_rules::{Toast, ToastKind};
use omnia_core::omnia::relay::{
    CallAction, CallToast, ClipboardContent, ClipboardHistory, ClipboardOffer, MAX_CLIPBOARD_BLOB_MB, MIN_CLIPBOARD_BLOB_MB,
    RecentClipboardItem, RecentClipboardKind, clamp_blob_limit_bytes,
};
use omnia_core::omnia::verification_codes::code_in;
use omnia_core::{CoreEvent, Omnia};
use omnia_os::{Activation, Sound, ToastSpec};
use serde::{Deserialize, Serialize};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::ManagerExt;

use crate::AppState;

/// The argument the computer starts omnia with (see `lib.rs`): start in the tray, without the window.
pub const START_HIDDEN: &str = "--hidden";

/// The sound key of chats on no network, and of reminders.
const MATRIX_SOUND: &str = "matrix";
const REMINDER_SOUND: &str = "reminders";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DesktopSettings {
    /// Show toasts at all.
    pub notifications: bool,
    /// Show the message's text in toasts (else "New message").
    pub message_previews: bool,
    /// Closing the window keeps omnia running in the tray.
    pub close_to_tray: bool,
    /// Each network's sound (bridge name), `matrix` for other chats, `reminders`. Missing means the default sound.
    pub sounds: BTreeMap<String, Sound>,
    /// Starting with the computer was turned on once, on the first run (on by default; the owner, 2026-11-01).
    /// After that it's the user's choice.
    pub start_with_computer_set_up: bool,
    /// Light, dark, or the computer's.
    pub theme: Theme,
    /// Show the unread count on the taskbar button (Linux: the launcher's count). The tray icon's dot stays.
    pub taskbar_count: bool,
    /// macOS: show the unread count beside the menu bar icon (the icon itself stays either way).
    pub menu_bar_count: bool,
    /// Clipboard sync: copied text, images, and files go to the user's other devices, and theirs arrive here
    /// (the phone's switch is off by default too).
    pub clipboard_sync: bool,
    /// Share clipboard changes from this computer to other devices (on by default when Clipboard sync is enabled).
    pub clipboard_send: bool,
    /// Accept clipboard updates from other devices on this computer (on by default when Clipboard sync is enabled).
    pub clipboard_receive: bool,
    /// Automatically put incoming clipboard text, images, and files straight onto this computer's clipboard.
    pub clipboard_auto_copy: bool,
    /// Legacy combined media toggle kept for migration from older settings files.
    pub clipboard_media: bool,
    /// Sync copied images alongside text (on by default).
    pub clipboard_images: bool,
    /// Sync copied files and zipped folders/multi-file bundles alongside text (on by default).
    pub clipboard_files: bool,
    /// Maximum binary item size in MiB (1..=20, default 20).
    pub clipboard_max_mb: u32,
    /// Optional custom folder where saved clipboard files/images go (`None` = system Downloads).
    pub clipboard_download_dir: Option<String>,
    /// Calls on the user's other phone show here (ringing, then missed). Only phones that send them have any.
    pub call_relay: bool,
    /// Show a preview card under messages with a link (the homeserver fetches the page; on by default).
    pub link_previews: bool,
}

/// The window's theme (the phone's is Element's own setting, also per device).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    /// Follows Windows' (or the desktop's) light or dark mode.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    fn tauri(self) -> Option<tauri::Theme> {
        match self {
            Theme::System => None,
            Theme::Light => Some(tauri::Theme::Light),
            Theme::Dark => Some(tauri::Theme::Dark),
        }
    }
}

/// Windows 11's Mica backdrop behind the window (the window is transparent on Windows, `tauri.windows.conf.json`;
/// the page stays opaque except the rail of views, and only once this worked). Not on Windows 10 or Linux.
fn apply_mica(app: &AppHandle) {
    if !omnia_os::supports_mica() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    let effects = tauri::window::EffectsBuilder::new().effect(tauri::window::Effect::Mica).build();
    match window.set_effects(effects) {
        Ok(()) => app.state::<Desktop>().mica.store(true, Ordering::Relaxed),
        Err(e) => tracing::warn!("No Mica backdrop: {e}"),
    }
}

/// macOS's sidebar vibrancy behind the window (transparent with an overlay title bar on macOS,
/// `tauri.macos.conf.json`; the page lets it show behind the rail of views, like Mica on Windows 11).
fn apply_vibrancy(app: &AppHandle) {
    if !omnia_os::supports_vibrancy() {
        return;
    }
    let Some(window) = app.get_webview_window("main") else { return };
    let effects = tauri::window::EffectsBuilder::new()
        .effect(tauri::window::Effect::Sidebar)
        .state(tauri::window::EffectState::FollowsWindowActiveState)
        .build();
    match window.set_effects(effects) {
        Ok(()) => app.state::<Desktop>().vibrancy.store(true, Ordering::Relaxed),
        Err(e) => tracing::warn!("No vibrancy backdrop: {e}"),
    }
}

/// The window's title bar (and the page's light or dark mode, when it follows the computer) in `theme`.
fn apply_theme(app: &AppHandle, theme: Theme) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_theme(theme.tauri());
    }
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            notifications: true,
            message_previews: true,
            close_to_tray: true,
            sounds: BTreeMap::new(),
            start_with_computer_set_up: false,
            theme: Theme::System,
            taskbar_count: true,
            menu_bar_count: true,
            clipboard_sync: false,
            clipboard_send: true,
            clipboard_receive: true,
            clipboard_auto_copy: true,
            clipboard_media: true,
            clipboard_images: true,
            clipboard_files: true,
            clipboard_max_mb: MAX_CLIPBOARD_BLOB_MB,
            clipboard_download_dir: None,
            call_relay: true,
            link_previews: true,
        }
    }
}

impl DesktopSettings {
    /// Parses `desktop.json` while migrating legacy `clipboardMedia: false` into the split `clipboardImages` / `clipboardFiles` toggles.
    pub fn from_json_bytes(bytes: &[u8]) -> Option<Self> {
        let raw: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let mut settings: Self = serde_json::from_value(raw.clone()).ok()?;
        if let Some(obj) = raw.as_object() {
            if !obj.contains_key("clipboardImages") && obj.contains_key("clipboardMedia") {
                settings.clipboard_images = settings.clipboard_media;
            }
            if !obj.contains_key("clipboardFiles") && obj.contains_key("clipboardMedia") {
                settings.clipboard_files = settings.clipboard_media;
            }
        }
        settings.clipboard_max_mb = settings.clipboard_max_mb.clamp(MIN_CLIPBOARD_BLOB_MB, MAX_CLIPBOARD_BLOB_MB);
        settings.clipboard_media = settings.clipboard_images || settings.clipboard_files;
        Some(settings)
    }

    pub fn max_blob_bytes(&self) -> usize {
        clamp_blob_limit_bytes(self.clipboard_max_mb)
    }

    pub fn relay_settings(&self) -> RelaySettings {
        RelaySettings {
            clipboard_send: self.clipboard_sync && self.clipboard_send,
            clipboard_receive: self.clipboard_sync && self.clipboard_receive,
            clipboard_images: self.clipboard_images,
            clipboard_files: self.clipboard_files,
            clipboard_max_bytes: self.max_blob_bytes(),
            calls: self.call_relay,
        }
    }

    fn sound_for(&self, toast: &Toast) -> Sound {
        if !toast.noisy {
            return Sound::None;
        }
        let key = match toast.kind {
            ToastKind::Reminder => REMINDER_SOUND,
            _ => toast.network.unwrap_or(MATRIX_SOUND),
        };
        self.sounds.get(key).copied().unwrap_or_default()
    }

    /// The toast for `toast`, with `image` as its picture.
    fn toast_spec(&self, toast: &Toast, image: Option<PathBuf>) -> ToastSpec {
        let message = toast.kind == ToastKind::Message;
        let body = if message && !self.message_previews { "New message".to_owned() } else { toast.body.clone() };
        let copy_code = if message && self.message_previews { code_in(&toast.body) } else { None };
        ToastSpec {
            group: toast.room_id.clone(),
            tag: toast.event_id.clone().unwrap_or_else(|| format!("{:?}:{}", toast.kind, toast.room_id)),
            title: toast.title.clone(),
            body,
            attribution: toast.network.and_then(Network::from_bridge).map(|n| n.display_name().to_owned()),
            image,
            sound: self.sound_for(toast),
            reply: message,
            mark_read: message,
            // A verification code can be copied from its toast (not when the text is hidden: the button names it).
            payload: serde_json::to_string(&ToastPayload { code: copy_code.clone().unwrap_or_default(), ..ToastPayload::of(toast) })
                .unwrap_or_default(),
            copy_code,
            copy_text: false,
            save_file: false,
            open_chat: false,
            reminder: toast.kind == ToastKind::Reminder,
            // A reminder breaks through Focus (macOS's Time Sensitive), as a ringing call does.
            time_sensitive: toast.kind == ToastKind::Reminder,
        }
    }
}

/// How long a ringing call's toast may stay when nothing says the call was answered or missed (the phone's too).
const RINGING_TOAST_SECONDS: u64 = 90;
/// The chat group of the toast offering copied text: one at a time, each replacing the last.
const CLIPBOARD_GROUP: &str = "relay:clipboard";

/// The toast for a call on the user's other phone: its title says who is calling (or who called), its text which phone.
/// When the caller matched a known chat, offers an "Open chat" button and opens that chat on click.
fn call_spec(call: &CallToast) -> ToastSpec {
    let group = format!("relay:call:{}", call.call_id);
    let matched_room = call.room_id.as_deref().filter(|r| !r.is_empty());
    let payload = match matched_room {
        Some(room) => serde_json::to_string(&ToastPayload {
            room: room.to_owned(),
            title: call.title.clone(),
            ..ToastPayload::default()
        })
        .unwrap_or_default(),
        None => "{}".to_owned(),
    };
    ToastSpec {
        tag: group.clone(),
        group,
        title: call.title.clone(),
        body: call.detail.clone(),
        sound: if call.ringing { Sound::Default } else { Sound::None },
        time_sensitive: call.ringing,
        open_chat: matched_room.is_some(),
        payload,
        ..ToastSpec::default()
    }
}

/// The toast offering or confirming a clipboard item from another device.
fn clipboard_spec(offer: &ClipboardOffer, auto_copied: bool, clip_id: Option<u64>) -> ToastSpec {
    let (title, copy_text, save_file) = match &offer.content {
        ClipboardContent::Text { .. } => {
            if auto_copied {
                let title = match &offer.device_name {
                    Some(name) => format!("Copied from {name}"),
                    None => "Copied from another device".to_owned(),
                };
                (title, false, false)
            } else {
                (offer.title.clone(), true, false)
            }
        }
        ClipboardContent::Image { .. } => {
            if auto_copied {
                let title = match &offer.device_name {
                    Some(name) => format!("Image copied from {name}"),
                    None => "Image copied from another device".to_owned(),
                };
                (title, false, true)
            } else {
                // Non-auto-copied received images offer both Copy and Save directly on the toast.
                (offer.title.clone(), true, true)
            }
        }
        ClipboardContent::File { .. } => (offer.title.clone(), false, true),
    };
    ToastSpec {
        group: CLIPBOARD_GROUP.to_owned(),
        tag: CLIPBOARD_GROUP.to_owned(),
        title,
        body: offer.preview.clone(),
        sound: Sound::None,
        copy_text,
        save_file,
        payload: serde_json::to_string(&ToastPayload { clip: true, clip_id, ..ToastPayload::default() }).unwrap_or_default(),
        ..ToastSpec::default()
    }
}

/// Summary of the last sent or received clipboard item, shown in Settings → This Computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardActivity {
    pub label: String,
    pub at: u64,
    pub device_name: Option<String>,
}

/// Last Clipboard Sync error shown in Settings → This Computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardErrorInfo {
    pub message: String,
    pub at: u64,
}

#[derive(Clone, Debug, Default)]
struct ClipboardStatusState {
    last_sent: Option<ClipboardActivity>,
    last_received: Option<ClipboardActivity>,
    last_error: Option<ClipboardErrorInfo>,
}

/// Live Clipboard Sync health and recent received items exposed to Settings → This Computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardSyncStatus {
    /// `"off"`, `"paused"`, `"active"`, or `"error"`.
    pub state: &'static str,
    pub summary: String,
    pub last_sent: Option<ClipboardActivity>,
    pub last_received: Option<ClipboardActivity>,
    pub last_error: Option<ClipboardErrorInfo>,
    pub recent: Vec<RecentClipboardItem>,
}

fn now_epoch_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn compute_clipboard_status(
    settings: &DesktopSettings,
    state: &ClipboardStatusState,
    recent: Vec<RecentClipboardItem>,
) -> ClipboardSyncStatus {
    let last_ok_at = state
        .last_sent
        .as_ref()
        .map(|a| a.at)
        .unwrap_or(0)
        .max(state.last_received.as_ref().map(|a| a.at).unwrap_or(0));
    let active_error = state.last_error.as_ref().filter(|e| e.at >= last_ok_at);

    let (health_state, summary) = if !settings.clipboard_sync {
        ("off", "Clipboard Sync is off".to_owned())
    } else if !settings.clipboard_send && !settings.clipboard_receive {
        ("paused", "Send Clipboard and Receive Clipboard are both off".to_owned())
    } else if let Some(err) = active_error {
        ("error", err.message.clone())
    } else if settings.clipboard_send && settings.clipboard_receive {
        ("active", "Clipboard Sync active".to_owned())
    } else if settings.clipboard_send {
        ("active", "Clipboard Sync active (sending only)".to_owned())
    } else {
        ("active", "Clipboard Sync active (receiving only)".to_owned())
    };

    ClipboardSyncStatus {
        state: health_state,
        summary,
        last_sent: state.last_sent.clone(),
        last_received: state.last_received.clone(),
        last_error: active_error.cloned(),
        recent,
    }
}

/// The shell's desktop state.
pub struct Desktop {
    settings: Mutex<DesktopSettings>,
    path: PathBuf,
    tray: Mutex<Option<TrayIcon>>,
    /// The unread count the tray and taskbar show, `u64::MAX` before the first.
    unread: AtomicU64,
    /// Whether this run was started by the computer (in the tray), or by Windows for a toast (which shows the window
    /// itself if it needs to).
    pub started_hidden: bool,
    /// The chat a toast asked to open before the window was listening (a toast that started omnia).
    pending_chat: Mutex<Option<String>>,
    has_tray: AtomicBool,
    /// Set when the user asked to quit (Cmd+Q, the tray's Quit): closing the window and exiting then go through,
    /// where otherwise the window only hides (always on macOS, per `close_to_tray` elsewhere).
    quitting: AtomicBool,
    /// Whether the window has Windows 11's Mica backdrop (the page then lets it show behind the rail of views).
    mica: AtomicBool,
    /// Whether the window has macOS's sidebar vibrancy (the page then lets it show behind the rail of views).
    vibrancy: AtomicBool,
    /// Bounded ring buffer of recently received clipboard items (newest first).
    clipboard_history: Mutex<ClipboardHistory>,
    /// Live Clipboard Sync health/activity tracker for Settings → This Computer.
    clipboard_status: Mutex<ClipboardStatusState>,
    /// Calls whose ringing toast is up, so the timeout doesn't take down the missed toast that replaced it.
    ringing: Mutex<HashSet<String>>,
}

impl Desktop {
    pub fn load(app: &AppHandle) -> Self {
        let path = app.path().app_config_dir().unwrap_or_else(|_| PathBuf::from(".")).join("desktop.json");
        let settings = std::fs::read(&path).ok().and_then(|b| DesktopSettings::from_json_bytes(&b)).unwrap_or_default();
        Self {
            settings: Mutex::new(settings),
            path,
            tray: Mutex::new(None),
            unread: AtomicU64::new(u64::MAX),
            started_hidden: std::env::args().any(|a| a == START_HIDDEN || a == omnia_os::TOAST_ACTIVATED),
            pending_chat: Mutex::new(None),
            has_tray: AtomicBool::new(false),
            quitting: AtomicBool::new(false),
            mica: AtomicBool::new(false),
            vibrancy: AtomicBool::new(false),
            clipboard_history: Mutex::new(ClipboardHistory::default()),
            clipboard_status: Mutex::new(ClipboardStatusState::default()),
            ringing: Mutex::new(HashSet::new()),
        }
    }

    pub fn clipboard_status(&self) -> ClipboardSyncStatus {
        let settings = self.settings();
        let state = self.clipboard_status.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let recent = self.clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).items();
        compute_clipboard_status(&settings, &state, recent)
    }

    pub fn settings(&self) -> DesktopSettings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn change(&self, change: impl FnOnce(&mut DesktopSettings)) -> Result<(), String> {
        let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
        change(&mut settings);
        if let Some(dir) = self.path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let json = serde_json::to_vec_pretty(&*settings).map_err(|e| e.to_string())?;
        std::fs::write(&self.path, json).map_err(|e| format!("Couldn't save the setting: {e}"))
    }
}

/// The prefix of the macOS menu bar's own items, so their clicks are told from the tray menu's (Tauri hands every menu
/// event to every listener).
#[cfg(target_os = "macos")]
const MENU_PREFIX: &str = "menu:";

/// Installs omnia's macOS menu bar (omnia, File, Edit, View, Go, Window), so the standard shortcuts (Cmd+C/V/X/A/Z,
/// Cmd+H, Cmd+M) work in WKWebView, and omnia's own items send the page a `menu-action` event (`settings`,
/// `check-updates`, `new-chat`, `search-chats`, `search-messages`, `zoom-in`, `zoom-out`, `zoom-reset`, `prev-chat`,
/// `next-chat`, `go-view-1` to `go-view-9`, `archive`, `mute`, `mark-unread`). Quit (Cmd+Q) is omnia's own too: it
/// quits the app (see [`quit`]) where closing the window only hides it.
#[cfg(target_os = "macos")]
pub fn setup_macos_menu(app: &AppHandle) {
    let build = || -> tauri::Result<Menu<tauri::Wry>> {
        let item = |action: &str, text: &str, accelerator: Option<&str>| {
            MenuItem::with_id(app, format!("{MENU_PREFIX}{action}"), text, true, accelerator)
        };
        let app_menu = Submenu::with_items(
            app,
            "omnia",
            true,
            &[
                &PredefinedMenuItem::about(app, Some("About omnia"), None)?,
                &item("check-updates", "Check for Updates\u{2026}", None)?,
                &PredefinedMenuItem::separator(app)?,
                &item("settings", "Settings\u{2026}", Some("CmdOrCtrl+Comma"))?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::services(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::hide(app, Some("Hide omnia"))?,
                &PredefinedMenuItem::hide_others(app, None)?,
                &PredefinedMenuItem::show_all(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::quit(app, Some("Quit omnia"))?,
            ],
        )?;
        let file_menu = Submenu::with_items(
            app,
            "File",
            true,
            &[
                &item("new-chat", "New Chat", Some("CmdOrCtrl+N"))?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::close_window(app, None)?,
            ],
        )?;
        let edit_menu = Submenu::with_items(
            app,
            "Edit",
            true,
            &[
                &PredefinedMenuItem::undo(app, None)?,
                &PredefinedMenuItem::redo(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::cut(app, None)?,
                &PredefinedMenuItem::copy(app, None)?,
                &PredefinedMenuItem::paste(app, None)?,
                &PredefinedMenuItem::select_all(app, None)?,
                &PredefinedMenuItem::separator(app)?,
                &item("search-chats", "Search Chats", Some("CmdOrCtrl+K"))?,
                &item("search-messages", "Search All Messages", Some("CmdOrCtrl+Shift+F"))?,
            ],
        )?;
        let view_menu = Submenu::with_items(
            app,
            "View",
            true,
            &[
                &item("zoom-reset", "Actual Size", Some("CmdOrCtrl+Digit0"))?,
                &item("zoom-in", "Zoom In", Some("CmdOrCtrl+Equal"))?,
                &item("zoom-out", "Zoom Out", Some("CmdOrCtrl+Minus"))?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::fullscreen(app, None)?,
            ],
        )?;
        // The chat shortcuts of `chatShortcuts.ts`, so the menu bar shows them (a menu key equivalent also takes the
        // key before the page sees it, so the page handles the `menu-action` instead). The rail's views are numbered,
        // as the rail is the user's own order.
        let go_view = |n: u8| {
            let accelerator = format!("CmdOrCtrl+Digit{n}");
            item(&format!("go-view-{n}"), &format!("Rail View {n}"), Some(accelerator.as_str()))
        };
        let go_menu = Submenu::with_items(
            app,
            "Go",
            true,
            &[
                &item("prev-chat", "Previous Chat", Some("CmdOrCtrl+BracketLeft"))?,
                &item("next-chat", "Next Chat", Some("CmdOrCtrl+BracketRight"))?,
                &PredefinedMenuItem::separator(app)?,
                &go_view(1)?,
                &go_view(2)?,
                &go_view(3)?,
                &go_view(4)?,
                &go_view(5)?,
                &go_view(6)?,
                &go_view(7)?,
                &go_view(8)?,
                &go_view(9)?,
                &PredefinedMenuItem::separator(app)?,
                &item("archive", "Archive", Some("CmdOrCtrl+Shift+A"))?,
                &item("mute", "Mute", Some("CmdOrCtrl+Shift+M"))?,
                &item("mark-unread", "Mark as Unread", Some("CmdOrCtrl+U"))?,
            ],
        )?;
        let window_menu = Submenu::with_items(
            app,
            "Window",
            true,
            &[
                &PredefinedMenuItem::minimize(app, None)?,
                &PredefinedMenuItem::maximize(app, Some("Zoom"))?,
                &PredefinedMenuItem::separator(app)?,
                &PredefinedMenuItem::bring_all_to_front(app, None)?,
            ],
        )?;
        Menu::with_items(app, &[&app_menu, &file_menu, &edit_menu, &view_menu, &go_menu, &window_menu])
    };
    match build() {
        Ok(menu) => {
            if let Err(e) = app.set_menu(menu) {
                tracing::warn!("Couldn't install macOS menu bar: {e}");
            }
        }
        Err(e) => tracing::warn!("Couldn't build macOS menu bar: {e}"),
    }
    app.on_menu_event(|app, event| {
        let Some(action) = event.id.as_ref().strip_prefix(MENU_PREFIX) else { return };
        // Zooming and the Go menu work on the window as it is; the rest needs it in front (Settings, a new chat, searching).
        if matches!(action, "settings" | "check-updates" | "new-chat" | "search-chats" | "search-messages") {
            show_window(app);
        }
        if let Err(e) = app.emit("menu-action", action) {
            tracing::warn!("Couldn't send a menu action to the window: {e}");
        }
    });
}

/// Sets up the tray, closing to the tray and starting with the computer. Called from the app's `setup`.
pub fn setup(app: &AppHandle) {
    register_app_id(app);
    let desktop = Desktop::load(app);
    let started_hidden = desktop.started_hidden;
    app.manage(desktop);
    let activated_app = app.clone();
    omnia_os::set_on_activate(Arc::new(move |activation, payload| activated(&activated_app, activation, &payload)));
    omnia_os::listen_for_activations();

    match build_tray(app) {
        Ok(tray) => {
            let desktop = app.state::<Desktop>();
            *desktop.tray.lock().unwrap_or_else(|e| e.into_inner()) = Some(tray);
            desktop.has_tray.store(true, Ordering::Relaxed);
        }
        Err(e) => tracing::warn!("No tray icon: {e}"),
    }

    // On by default: turned on once, on the first run of an installed build.
    if !cfg!(debug_assertions) {
        let desktop = app.state::<Desktop>();
        if !desktop.settings().start_with_computer_set_up {
            match app.autolaunch().enable() {
                Ok(()) => {
                    let _ = desktop.change(|s| s.start_with_computer_set_up = true);
                }
                Err(e) => tracing::warn!("Couldn't start omnia with the computer: {e}"),
            }
        }
    }

    apply_theme(app, app.state::<Desktop>().settings().theme);
    apply_mica(app);
    apply_vibrancy(app);
    update_clipboard_polling(app);

    if let Some(window) = app.get_webview_window("main") {
        if started_hidden {
            // The window (and its page) still loads, hidden; the session starts here so it syncs from the start.
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(e) = crate::commands::restore_session(app.clone(), app.state::<AppState>()).await {
                    tracing::warn!("Couldn't restore the session: {e}");
                }
            });
        } else {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

/// Gives Windows omnia's name and picture for toasts (see `omnia_os::register`).
fn register_app_id(app: &AppHandle) {
    let icon = app.path().app_data_dir().ok().map(|dir| dir.join("omnia.png"));
    let icon = icon.filter(|path| {
        path.exists()
            || path.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
                && std::fs::write(path, include_bytes!("../icons/128x128.png")).is_ok()
    });
    omnia_os::register("omnia", icon.as_deref());
}

fn truncate_tray_label(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_owned()
    } else {
        let short: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{short}\u{2026}")
    }
}

fn build_tray_menu(app: &AppHandle) -> anyhow::Result<Menu<tauri::Wry>> {
    let desktop = app.state::<Desktop>();
    let settings = desktop.settings();
    let open = MenuItem::with_id(app, "open", "Open omnia", true, None::<&str>)?;
    let clip_label = if settings.clipboard_sync { "Pause Clipboard Sync" } else { "Resume Clipboard Sync" };
    let clip_toggle = MenuItem::with_id(app, "clipboard_toggle", clip_label, true, None::<&str>)?;
    let (recent_items, latest_savable) = {
        let history = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner());
        (history.items(), history.latest_savable())
    };
    let quit = MenuItem::with_id(app, "quit", "Quit omnia", true, None::<&str>)?;
    let sep1 = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::new(app)?;
    menu.append(&open)?;
    menu.append(&sep1)?;
    menu.append(&clip_toggle)?;
    if let Some(savable) = latest_savable {
        let name = savable.file_name.as_deref().unwrap_or("file");
        let save_label = format!("Save received ({})", truncate_tray_label(name, 36));
        let clip_save = MenuItem::with_id(app, format!("clipboard_recent_save:{}", savable.id), save_label, true, None::<&str>)?;
        menu.append(&clip_save)?;
    }
    if !recent_items.is_empty() {
        let submenu = Submenu::with_id(app, "clipboard_recent", "Recent Clipboard", true)?;
        for item in &recent_items {
            match item.kind {
                RecentClipboardKind::Text => {
                    let label = format!("Copy: {}", truncate_tray_label(&item.preview, 44));
                    let entry = MenuItem::with_id(app, format!("clipboard_recent_copy:{}", item.id), label, true, None::<&str>)?;
                    submenu.append(&entry)?;
                }
                RecentClipboardKind::Image | RecentClipboardKind::File => {
                    let name = item.file_name.as_deref().unwrap_or(&item.preview);
                    let label = format!("Save: {}", truncate_tray_label(name, 44));
                    let entry = MenuItem::with_id(app, format!("clipboard_recent_save:{}", item.id), label, true, None::<&str>)?;
                    submenu.append(&entry)?;
                }
            }
        }
        let sub_sep = PredefinedMenuItem::separator(app)?;
        let clear = MenuItem::with_id(app, "clipboard_recent_clear", "Clear recent items", true, None::<&str>)?;
        submenu.append(&sub_sep)?;
        submenu.append(&clear)?;
        menu.append(&submenu)?;
    }
    menu.append(&sep2)?;
    menu.append(&quit)?;
    Ok(menu)
}

fn emit_clipboard_status(app: &AppHandle) {
    let status = app.state::<Desktop>().clipboard_status();
    let _ = app.emit("clipboard-sync-status", status);
}

fn refresh_tray_menu(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let desktop = app.state::<Desktop>();
        let tray = desktop.tray.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(tray) = tray
            && let Ok(menu) = build_tray_menu(&app)
        {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

fn build_tray(app: &AppHandle) -> anyhow::Result<TrayIcon> {
    let menu = build_tray_menu(app)?;
    // macOS: a black-and-clear template the menu bar tints for light and dark, with the menu on a click like every
    // other menu bar item. Elsewhere: the app's icon, a click opening the window and a right-click the menu.
    #[cfg(target_os = "macos")]
    let icon = Image::from_bytes(include_bytes!("../icons/tray-template.png"))?;
    #[cfg(not(target_os = "macos"))]
    let icon = app.default_window_icon().cloned().ok_or_else(|| anyhow::anyhow!("no app icon"))?;
    let build = move || {
        TrayIconBuilder::with_id("omnia")
            .icon(icon)
            .icon_as_template(cfg!(target_os = "macos"))
            .tooltip("omnia")
            .menu(&menu)
            .show_menu_on_left_click(cfg!(target_os = "macos"))
            .on_menu_event(|app, event| match event.id.as_ref() {
                "open" => show_window(app),
                "clipboard_toggle" => {
                    let desktop = app.state::<Desktop>();
                    let next = !desktop.settings().clipboard_sync;
                    if desktop.change(|s| s.clipboard_sync = next).is_ok() {
                        desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner()).last_error = None;
                        update_clipboard_polling(app);
                        tell_core_relay_settings(app);
                        refresh_tray_menu(app);
                        emit_clipboard_status(app);
                        let _ = app.emit("desktop-settings-changed", ());
                    }
                }
                "clipboard_recent_clear" => {
                    app.state::<Desktop>().clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).clear();
                    refresh_tray_menu(app);
                    emit_clipboard_status(app);
                }
                "quit" => quit(app),
                other => {
                    if let Some(id) = other.strip_prefix("clipboard_recent_copy:").and_then(|s| s.parse::<u64>().ok()) {
                        copy_clipboard_item(app, Some(id));
                    } else if let Some(id) = other.strip_prefix("clipboard_recent_save:").and_then(|s| s.parse::<u64>().ok()) {
                        save_clipboard_item(app, Some(id));
                    }
                }
            })
            .on_tray_icon_event(|tray, event| {
                if !cfg!(target_os = "macos")
                    && let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event
                {
                    show_window(tray.app_handle());
                }
            })
            .build(app)
    };
    // Linux loads the tray library (libayatana-appindicator) when it's first used, and panics without it.
    let tray = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build))
        .map_err(|_| anyhow::anyhow!("the tray library is missing"))??;
    Ok(tray)
}

/// Quits omnia for real (not just closing the window to the tray or the Dock).
pub fn quit(app: &AppHandle) {
    app.state::<Desktop>().quitting.store(true, Ordering::SeqCst);
    app.exit(0);
}

/// Whether [`quit`] was called, so the window closing and the app exiting are let through.
pub fn is_quitting(app: &AppHandle) -> bool {
    app.state::<Desktop>().quitting.load(Ordering::SeqCst)
}

/// Brings the window back (from the tray, minimised or behind others).
pub fn show_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    // A window shown from the tray, the Dock or a toast comes in front of the active app too.
    omnia_os::activate_app();
}

/// The main window's events: closing to the tray, and whether it's in front (the open chat doesn't notify then).
pub fn on_window_event(window: &tauri::Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    let app = window.app_handle();
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            let desktop = app.state::<Desktop>();
            // macOS: Cmd+W and the red button always hide the window (the Dock icon brings it back); only Quit quits.
            let hides = cfg!(target_os = "macos") || desktop.settings().close_to_tray;
            if hides && !is_quitting(app) {
                api.prevent_close();
                if cfg!(target_os = "macos") || desktop.has_tray.load(Ordering::Relaxed) {
                    let _ = window.hide();
                } else {
                    // Without a tray icon a hidden window couldn't be found again.
                    let _ = window.minimize();
                }
                set_in_front(app, false);
            }
        }
        WindowEvent::Focused(focused) => set_in_front(app, *focused),
        _ => {}
    }
}

fn set_in_front(app: &AppHandle, in_front: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(omnia) = app.state::<AppState>().omnia.read().await.clone() {
            omnia.set_window_in_front(in_front);
        }
    });
}

/// Tells a new session whether the window is in front now.
pub fn session_started(app: &AppHandle, omnia: &Omnia) {
    apply_relay_settings(app, omnia);
    crate::relay::start(app);
    let in_front = app
        .get_webview_window("main")
        .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
    omnia.set_window_in_front(in_front);
}

/// Tells the core this computer's relay settings (what it shares and shows of the user's other devices).
fn apply_relay_settings(app: &AppHandle, omnia: &Omnia) {
    let settings = app.state::<Desktop>().settings();
    omnia.set_relay(settings.relay_settings());
}

/// Handles the core's events that are for the desktop, not the window. Returns whether `event` was one of them.
pub fn handle_event(app: &AppHandle, event: &CoreEvent) -> bool {
    match event {
        CoreEvent::Notify { toast } => {
            let settings = app.state::<Desktop>().settings();
            if settings.notifications {
                let (app, toast) = (app.clone(), toast.clone());
                tauri::async_runtime::spawn(async move { show_toast(app, toast, settings).await });
            }
            true
        }
        CoreEvent::RelayCall { call } => {
            relay_call(app, call);
            true
        }
        CoreEvent::RelayClipboard { offer } => {
            // Writing up to the size limit (20 MiB) to the cache and onto the clipboard blocks: never on the core's
            // async workers, which also run the Matrix sync.
            let (app, offer) = (app.clone(), offer.clone());
            tauri::async_runtime::spawn_blocking(move || handle_relay_clipboard(&app, &offer));
            true
        }
        CoreEvent::ClearNotifications { room_id } => {
            let room = room_id.clone();
            tauri::async_runtime::spawn_blocking(move || omnia_os::clear_group(&room));
            true
        }
        CoreEvent::ChatList { unread_total, .. } => {
            show_unread(app, *unread_total);
            false
        }
        CoreEvent::SignedOut => {
            show_unread(app, 0);
            false
        }
        _ => false,
    }
}

/// Shows or takes down the toast of a call on the user's other phone: ringing (taken down after
/// [`RINGING_TOAST_SECONDS`] if nothing else comes), then missed in its place, or gone once answered.
fn relay_call(app: &AppHandle, call: &CallToast) {
    let desktop = app.state::<Desktop>();
    let group = call_spec(call).group;
    match call.action {
        CallAction::Show if desktop.settings().notifications => {
            if call.ringing {
                desktop.ringing.lock().unwrap_or_else(|e| e.into_inner()).insert(call.call_id.clone());
                let (app, id, group) = (app.clone(), call.call_id.clone(), group.clone());
                tauri::async_runtime::spawn(async move {
                    tokio::time::sleep(std::time::Duration::from_secs(RINGING_TOAST_SECONDS)).await;
                    if app.state::<Desktop>().ringing.lock().unwrap_or_else(|e| e.into_inner()).remove(&id) {
                        let _ = tauri::async_runtime::spawn_blocking(move || omnia_os::clear_group(&group)).await;
                    }
                });
            } else {
                desktop.ringing.lock().unwrap_or_else(|e| e.into_inner()).remove(&call.call_id);
            }
            let spec = call_spec(call);
            tauri::async_runtime::spawn_blocking(move || show_spec(spec));
            // Bounces the Dock icon until omnia is active (macOS; nothing while it already is).
            if call.ringing {
                omnia_os::request_user_attention(true);
            }
        }
        CallAction::Show => {}
        CallAction::Remove => {
            desktop.ringing.lock().unwrap_or_else(|e| e.into_inner()).remove(&call.call_id);
            tauri::async_runtime::spawn_blocking(move || omnia_os::clear_group(&group));
        }
    }
}

fn show_spec(spec: ToastSpec) {
    if let Err(e) = omnia_os::show(spec) {
        tracing::warn!("Couldn't show a toast: {e:#}");
    }
}

async fn show_toast(app: AppHandle, toast: Toast, settings: DesktopSettings) {
    let image = toast_picture(&app, toast.avatar.as_deref(), toast.network.and_then(Network::from_bridge)).await;
    let spec = settings.toast_spec(&toast, image);
    let noisy = spec.sound != Sound::None;
    let shown = tauri::async_runtime::spawn_blocking(move || omnia_os::show(spec)).await;
    match shown {
        Ok(Err(e)) => tracing::warn!("Couldn't show a toast: {e:#}"),
        Err(e) => tracing::warn!("Couldn't show a toast: {e}"),
        // macOS: a noisy toast bounces the Dock icon (once; a reminder until omnia is active).
        Ok(Ok(())) if noisy => omnia_os::request_user_attention(toast.kind == ToastKind::Reminder),
        Ok(Ok(())) => {}
    }
}

/// What a toast carries back when it's used (its `payload`, JSON): enough to act on it even after omnia restarted.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
struct ToastPayload {
    /// The chat to open and mark read; empty for a toast with no chat (Settings' "Try").
    #[serde(default)]
    room: String,
    /// Where a quick reply goes.
    #[serde(default)]
    reply: String,
    /// The chat's name, for the toast that says a reply wasn't sent.
    #[serde(default)]
    title: String,
    /// The verification code the "Copy" button copies; empty for a toast with no such button.
    #[serde(default)]
    code: String,
    /// The toast offers an item copied on another device.
    #[serde(default)]
    clip: bool,
    /// Optional ID of the received clipboard item in `Desktop::clipboard_history`.
    #[serde(default)]
    clip_id: Option<u64>,
}

impl ToastPayload {
    fn of(toast: &Toast) -> Self {
        Self {
            room: toast.room_id.clone(),
            reply: toast.reply_room_id.clone(),
            title: toast.title.clone(),
            code: String::new(),
            clip: false,
            clip_id: None,
        }
    }
}

/// Records a successful outgoing clipboard sync item so Settings → This Computer reflects live activity.
pub fn record_clipboard_sent(app: &AppHandle, label: String) {
    let at = now_epoch_ms();
    {
        let desktop = app.state::<Desktop>();
        let mut status = desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner());
        status.last_sent = Some(ClipboardActivity { label, at, device_name: None });
        status.last_error = None;
    }
    emit_clipboard_status(app);
}

/// Writes received clipboard text/images/files straight to the OS clipboard when auto-copy is enabled, caches received
/// media/files for saving to Downloads, keeps a bounded ring buffer of recent items, and shows a silent toast when
/// notifications are enabled. Blocks (disk writes): call it on a blocking thread.
fn handle_relay_clipboard(app: &AppHandle, offer: &ClipboardOffer) {
    crate::relay::newer_item_received();
    let settings = app.state::<Desktop>().settings();
    let auto_copy = settings.clipboard_auto_copy;
    let desktop = app.state::<Desktop>();
    let received_at = now_epoch_ms();

    let clip_id = match &offer.content {
        ClipboardContent::Text { text } => {
            if auto_copy {
                let app_copy = app.clone();
                let text_copy = text.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(omnia) = app_copy.state::<AppState>().omnia.read().await.clone() {
                        omnia.clipboard_received(&text_copy);
                    }
                    copy_to_clipboard(&app_copy, text_copy);
                });
            }
            let id = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).push(RecentClipboardItem {
                id: 0,
                kind: RecentClipboardKind::Text,
                preview: offer.preview.clone(),
                device_name: offer.device_name.clone(),
                received_at,
                mime: None,
                file_name: None,
                size: Some(text.len()),
                sha256: None,
                auto_copied: auto_copy,
                text: Some(text.clone()),
                cache_path: None,
            });
            Some(id)
        }
        ClipboardContent::Image { bytes, mime, name, sha256 } => {
            let cached = write_clipboard_cache(app, name, bytes);
            if auto_copy {
                let app_copy = app.clone();
                let bytes_copy = bytes.clone();
                let mime_copy = mime.clone();
                let hash_copy = sha256.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(omnia) = app_copy.state::<AppState>().omnia.read().await.clone() {
                        omnia.clipboard_received_hash(&hash_copy);
                    }
                    copy_image_to_clipboard(&app_copy, bytes_copy, mime_copy);
                });
            }
            let id = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).push(RecentClipboardItem {
                id: 0,
                kind: RecentClipboardKind::Image,
                preview: offer.preview.clone(),
                device_name: offer.device_name.clone(),
                received_at,
                mime: Some(mime.clone()),
                file_name: Some(name.clone()),
                size: Some(bytes.len()),
                sha256: Some(sha256.clone()),
                auto_copied: auto_copy,
                text: None,
                cache_path: cached,
            });
            Some(id)
        }
        ClipboardContent::File { bytes, mime, name, sha256 } => {
            let Some(path) = write_clipboard_cache(app, name, bytes) else {
                return;
            };
            if auto_copy {
                let app_copy = app.clone();
                let path_copy = path.clone();
                let hash_copy = sha256.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(omnia) = app_copy.state::<AppState>().omnia.read().await.clone() {
                        omnia.clipboard_received_hash(&hash_copy);
                    }
                    copy_file_to_clipboard(&app_copy, path_copy);
                });
            }
            let id = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).push(RecentClipboardItem {
                id: 0,
                kind: RecentClipboardKind::File,
                preview: offer.preview.clone(),
                device_name: offer.device_name.clone(),
                received_at,
                mime: Some(mime.clone()),
                file_name: Some(name.clone()),
                size: Some(bytes.len()),
                sha256: Some(sha256.clone()),
                auto_copied: auto_copy,
                text: None,
                cache_path: Some(path),
            });
            Some(id)
        }
    };

    {
        let mut status = desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner());
        status.last_received = Some(ClipboardActivity {
            label: offer.preview.clone(),
            at: received_at,
            device_name: offer.device_name.clone(),
        });
        status.last_error = None;
    }
    refresh_tray_menu(app);
    emit_clipboard_status(app);
    if settings.notifications {
        let spec = clipboard_spec(offer, auto_copy, clip_id);
        tauri::async_runtime::spawn_blocking(move || show_spec(spec));
    }
}

fn write_clipboard_cache(app: &AppHandle, name: &str, bytes: &[u8]) -> Option<PathBuf> {
    let dir = app.path().app_cache_dir().ok()?.join("clipboard-sync");
    let _ = std::fs::create_dir_all(&dir);
    prune_clipboard_cache(&dir, 8);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let subdir = dir.join(format!("{stamp}"));
    std::fs::create_dir_all(&subdir).ok()?;
    let path = subdir.join(name);
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

fn prune_clipboard_cache(dir: &std::path::Path, keep: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut items: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .map(|e| {
            let mtime = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
            (mtime, e.path())
        })
        .collect();
    items.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, old) in items.into_iter().skip(keep) {
        let _ = if old.is_dir() { std::fs::remove_dir_all(&old) } else { std::fs::remove_file(&old) };
    }
}

/// Writes bytes to the native Wayland clipboard via `wl-copy` when running under Wayland. Returns `true` on success.
#[cfg(target_os = "linux")]
fn try_wl_copy(mime: &str, data: &[u8]) -> bool {
    use std::io::Write;
    use std::process::{Command, Stdio};

    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return false;
    }
    let Ok(mut child) = Command::new("wl-copy")
        .args(["--type", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take()
        && stdin.write_all(data).is_err()
    {
        return false;
    }
    child.wait().is_ok_and(|s| s.success())
}

/// Puts `bytes` (encoded PNG/JPEG/WebP/GIF), received from another device, onto the OS clipboard as an image, without
/// waiting. The clipboard watcher doesn't send it back.
fn copy_image_to_clipboard(app: &AppHandle, bytes: Vec<u8>, mime: String) {
    crate::relay::suppress_echo_briefly();
    let app = app.clone();
    std::thread::spawn(move || {
        let written = write_image_to_clipboard_now(&app, bytes, &mime);
        // Again once it's there: decoding a big image can outlast the first.
        crate::relay::suppress_echo_briefly();
        if let Err(e) = written {
            tracing::warn!("{e}");
        }
    });
}

/// Puts `bytes` (encoded PNG/JPEG/WebP/GIF) onto the OS clipboard as an image and waits until it's there. macOS keeps
/// a GIF, PNG or JPEG exactly as it is; elsewhere (and for other formats) it's decoded to pixels first. Blocks: call it
/// off the async runtime and, on Linux, off the main thread (it waits for GTK there).
pub fn write_image_to_clipboard_now(app: &AppHandle, bytes: Vec<u8>, mime: &str) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let safe_mime = if mime.starts_with("image/") { mime } else { "image/png" };
        if try_wl_copy(safe_mime, &bytes) {
            return Ok(());
        }
        let (tx, rx) = std::sync::mpsc::channel();
        app.run_on_main_thread(move || {
            let cursor = std::io::Cursor::new(bytes);
            let result = match gdk_pixbuf::Pixbuf::from_read(cursor) {
                Ok(pixbuf) => {
                    let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
                    clipboard.set_image(&pixbuf);
                    clipboard.store();
                    Ok(())
                }
                Err(e) => Err(format!("Couldn't read the image: {e}")),
            };
            let _ = tx.send(result);
        })
        .map_err(|e| format!("Couldn't copy the image: {e}"))?;
        rx.recv().map_err(|_| "Couldn't copy the image".to_owned())?
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = app;
        #[cfg(target_os = "macos")]
        match omnia_os::clipboard::write_image(&bytes, mime) {
            Ok(true) => return Ok(()),
            Ok(false) => {}
            Err(e) => tracing::debug!("Couldn't copy the image as it is, copying its pixels: {e:#}"),
        }
        #[cfg(windows)]
        let _ = mime;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("Couldn't read the image: {e}"))?;
        let rgba = img.to_rgba8();
        let (width, height) = (rgba.width() as usize, rgba.height() as usize);
        let data = arboard::ImageData { width, height, bytes: std::borrow::Cow::Owned(rgba.into_raw()) };
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set_image(data))
            .map_err(|e| format!("Couldn't copy the image: {e}"))
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        let _ = (app, bytes, mime);
        Err("Copying images isn't supported here".to_owned())
    }
}

/// Puts a local file path onto the OS clipboard (`CF_HDROP` on Windows, `NSURL` on macOS, `text/uri-list` on Linux).
fn copy_file_to_clipboard(app: &AppHandle, path: PathBuf) {
    crate::relay::suppress_echo_briefly();
    #[cfg(target_os = "linux")]
    {
        let Ok(file_url) = url::Url::from_file_path(&path) else { return };
        let uri_list = format!("{file_url}\r\n");
        let app = app.clone();
        std::thread::spawn(move || {
            if try_wl_copy("text/uri-list", uri_list.as_bytes()) {
                return;
            }
            if let Err(e) = app.run_on_main_thread(move || {
                let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
                let targets = [gtk::TargetEntry::new("text/uri-list", gtk::TargetFlags::empty(), 0)];
                clipboard.set_with_data(&targets, move |_, selection, _| {
                    selection.set(&gtk::gdk::Atom::intern("text/uri-list"), 8, uri_list.as_bytes());
                });
                clipboard.store();
            }) {
                tracing::warn!("Couldn't copy the file URI: {e}");
            }
        });
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = app;
        std::thread::spawn(move || {
            crate::relay::suppress_echo_briefly();
            if let Err(e) = omnia_os::clipboard::write_files(&[path]) {
                tracing::warn!("Couldn't copy the file to clipboard: {e:#}");
            }
        });
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    let _ = (app, path);
}

fn save_to_downloads(custom_dir: Option<&str>, source: &std::path::Path, name: &str) -> anyhow::Result<PathBuf> {
    let dir = custom_dir
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(dirs::download_dir)
        .or_else(dirs::home_dir)
        .ok_or_else(|| anyhow::anyhow!("no Downloads folder"))?;
    std::fs::create_dir_all(&dir)?;
    let mut dest = dir.join(name);
    if dest.exists() {
        let stem = dest.file_stem().and_then(|s| s.to_str()).unwrap_or("clipboard").to_owned();
        let ext = dest.extension().and_then(|s| s.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
        for idx in 1..1_000 {
            let candidate = dir.join(format!("{stem} ({idx}){ext}"));
            if !candidate.exists() {
                dest = candidate;
                break;
            }
        }
    }
    std::fs::copy(source, &dest)?;
    Ok(dest)
}

/// Puts `text` on the clipboard as plain text (a verification code or text from another device: no marking as
/// sensitive on the desktop).
fn copy_to_clipboard(app: &AppHandle, text: String) {
    crate::relay::suppress_echo_briefly();
    #[cfg(target_os = "linux")]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            if try_wl_copy("text/plain;charset=utf-8", text.as_bytes()) {
                return;
            }
            // GTK keeps the text on offer for as long as omnia runs and hands it to a clipboard manager if there is one.
            if let Err(e) = app.run_on_main_thread(move || {
                let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
                clipboard.set_text(&text);
                clipboard.store();
            }) {
                tracing::warn!("Couldn't copy the text: {e}");
            }
        });
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let _ = app;
        // arboard waits on the system's clipboard (Windows retries while another program holds it): off the async
        // workers.
        tauri::async_runtime::spawn_blocking(move || {
            if let Err(e) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(text)) {
                tracing::warn!("Couldn't copy the text: {e}");
            }
        });
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    let _ = (app, text);
}

/// The session, waiting a while for it: a toast that started omnia comes before the session is restored.
async fn session_soon(app: &AppHandle) -> Option<Arc<Omnia>> {
    for _ in 0..120 {
        if let Ok(omnia) = app.state::<AppState>().session().await {
            return Some(omnia);
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    None
}

/// What a toast's click or button does.
fn activated(app: &AppHandle, activation: Activation, payload: &str) {
    let payload: ToastPayload = serde_json::from_str(payload).unwrap_or_default();
    // Clipboard sync toast actions: Save saves images/files directly; Copy copies to clipboard; Open saves files or
    // auto-copied images and copies non-auto-copied text/images.
    if payload.clip {
        match activation {
            Activation::SaveFile => {
                save_clipboard_item(app, payload.clip_id);
                return;
            }
            Activation::CopyCode => {
                copy_clipboard_item(app, payload.clip_id);
                return;
            }
            Activation::Open => {
                open_clipboard_toast(app, payload.clip_id);
                return;
            }
            _ => {}
        }
    }
    match activation {
        Activation::Open => {
            show_window(app);
            if !payload.room.is_empty() {
                *app.state::<Desktop>().pending_chat.lock().unwrap_or_else(|e| e.into_inner()) = Some(payload.room.clone());
                let _ = app.emit("open-chat", &payload.room);
            }
        }
        Activation::Reply(text) if !payload.reply.is_empty() => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let Some(omnia) = session_soon(&app).await else { return };
                if let Err(e) = omnia.quick_reply(&payload.reply, &text).await {
                    tracing::warn!("Couldn't send the quick reply: {e:#}");
                    // Says so in a toast that opens the chat, so the reply can be written again there.
                    let failed = Toast {
                        kind: ToastKind::Invite,
                        room_id: payload.room.clone(),
                        reply_room_id: payload.reply.clone(),
                        event_id: None,
                        title: format!("Your reply to {} wasn't sent", payload.title),
                        body: e.to_string(),
                        avatar: None,
                        network: None,
                        noisy: false,
                    };
                    let settings = app.state::<Desktop>().settings();
                    show_toast(app.clone(), failed, settings).await;
                }
            });
        }
        Activation::CopyCode if !payload.code.is_empty() => {
            // A code isn't something the user copied to share: the watcher mustn't send it to the other devices.
            let (app, code) = (app.clone(), payload.code);
            tauri::async_runtime::spawn(async move {
                if let Some(omnia) = app.state::<AppState>().omnia.read().await.clone() {
                    omnia.clipboard_received(&code);
                }
                copy_to_clipboard(&app, code);
            });
        }
        Activation::MarkRead if !payload.room.is_empty() => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                let Some(omnia) = session_soon(&app).await else { return };
                if let Err(e) = omnia.mark_chat_read(&payload.room).await {
                    tracing::warn!("Couldn't mark the chat read: {e:#}");
                }
            });
        }
        _ => {}
    }
}

/// Records a Clipboard Sync error and shows a quiet error toast when notifications are enabled.
pub fn notify_clipboard_error(app: &AppHandle, detail: &str) {
    let at = now_epoch_ms();
    {
        let desktop = app.state::<Desktop>();
        let mut status = desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner());
        status.last_error = Some(ClipboardErrorInfo { message: detail.to_owned(), at });
    }
    emit_clipboard_status(app);
    let settings = app.state::<Desktop>().settings();
    if !settings.notifications {
        return;
    }
    let spec = ToastSpec {
        group: CLIPBOARD_GROUP.to_owned(),
        tag: format!("{CLIPBOARD_GROUP}-error"),
        title: "Clipboard Sync failed".to_owned(),
        body: detail.to_owned(),
        sound: Sound::None,
        ..ToastSpec::default()
    };
    tauri::async_runtime::spawn_blocking(move || show_spec(spec));
}

fn lookup_clipboard_item(app: &AppHandle, id: Option<u64>) -> Option<RecentClipboardItem> {
    let desktop = app.state::<Desktop>();
    let history = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner());
    id.and_then(|i| history.get(i)).or_else(|| history.latest())
}

fn lookup_savable_clipboard_item(app: &AppHandle, id: Option<u64>) -> Option<RecentClipboardItem> {
    let desktop = app.state::<Desktop>();
    let history = desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner());
    id.and_then(|i| history.get(i))
        .filter(|item| matches!(item.kind, RecentClipboardKind::Image | RecentClipboardKind::File))
        .or_else(|| history.latest_savable())
}

/// Handles clicking the body of a relayed clipboard toast.
fn open_clipboard_toast(app: &AppHandle, id: Option<u64>) {
    let Some(item) = lookup_clipboard_item(app, id) else { return };
    match item.kind {
        RecentClipboardKind::File => save_clipboard_item(app, Some(item.id)),
        RecentClipboardKind::Image if item.auto_copied => save_clipboard_item(app, Some(item.id)),
        _ => copy_clipboard_item(app, Some(item.id)),
    }
}

/// Copies a received clipboard item (by ID, or latest) onto the OS clipboard with echo suppression.
fn copy_clipboard_item(app: &AppHandle, id: Option<u64>) {
    let Some(item) = lookup_clipboard_item(app, id) else { return };
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = copy_item_now(&app, &item).await {
            tracing::warn!("Couldn't copy clipboard item: {e}");
        }
        let _ = tauri::async_runtime::spawn_blocking(|| omnia_os::clear_group(CLIPBOARD_GROUP)).await;
    });
}

async fn copy_item_now(app: &AppHandle, item: &RecentClipboardItem) -> Result<(), String> {
    match item.kind {
        RecentClipboardKind::Text => {
            let text = item.text.clone().ok_or_else(|| "This clipboard item is no longer available.".to_owned())?;
            if let Some(omnia) = app.state::<AppState>().omnia.read().await.clone() {
                omnia.clipboard_received(&text);
            }
            copy_to_clipboard(app, text);
            Ok(())
        }
        RecentClipboardKind::Image => {
            let path = item.cache_path.clone().ok_or_else(|| "This image is no longer cached.".to_owned())?;
            let bytes = tokio::fs::read(&path)
                .await
                .map_err(|e| format!("Couldn't read cached clipboard image: {e}"))?;
            if let Some(hash) = &item.sha256
                && let Some(omnia) = app.state::<AppState>().omnia.read().await.clone()
            {
                omnia.clipboard_received_hash(hash);
            }
            let mime = item.mime.clone().unwrap_or_else(|| "image/png".to_owned());
            copy_image_to_clipboard(app, bytes, mime);
            Ok(())
        }
        RecentClipboardKind::File => {
            let path = item.cache_path.clone().ok_or_else(|| "This file is no longer cached.".to_owned())?;
            if !path.exists() {
                return Err("This file is no longer cached.".to_owned());
            }
            if let Some(hash) = &item.sha256
                && let Some(omnia) = app.state::<AppState>().omnia.read().await.clone()
            {
                omnia.clipboard_received_hash(hash);
            }
            copy_file_to_clipboard(app, path);
            Ok(())
        }
    }
}

/// Saves a received clipboard image or file (by ID, or latest savable) into the configured download folder.
fn save_clipboard_item(app: &AppHandle, id: Option<u64>) {
    let Some(item) = lookup_savable_clipboard_item(app, id) else { return };
    let custom_dir = app.state::<Desktop>().settings().clipboard_download_dir;
    let Some(path) = item.cache_path else { return };
    let name = item.file_name.unwrap_or_else(|| "clipboard.bin".to_owned());
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(e) = save_to_downloads(custom_dir.as_deref(), &path, &name) {
            tracing::warn!("Couldn't save clipboard item: {e:#}");
        }
        omnia_os::clear_group(CLIPBOARD_GROUP);
    });
}

/// Live Clipboard Sync health, recent activity, and bounded ring buffer of received items.
#[tauri::command]
pub fn clipboard_sync_status(desktop: State<'_, Desktop>) -> ClipboardSyncStatus {
    desktop.clipboard_status()
}

/// Copies a recent received clipboard item from the ring buffer onto this computer's clipboard.
#[tauri::command]
pub async fn copy_recent_clipboard(app: AppHandle, desktop: State<'_, Desktop>, id: u64) -> Result<(), String> {
    let item = desktop
        .clipboard_history
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .ok_or_else(|| "That clipboard item is no longer in recent history.".to_owned())?;
    copy_item_now(&app, &item).await
}

/// Saves a recent received clipboard image or file to the configured download folder; returns the saved filename.
#[tauri::command]
pub async fn save_recent_clipboard(desktop: State<'_, Desktop>, id: u64) -> Result<String, String> {
    let item = desktop
        .clipboard_history
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id)
        .ok_or_else(|| "That clipboard item is no longer in recent history.".to_owned())?;
    let path = item.cache_path.ok_or_else(|| "Only images and files can be saved.".to_owned())?;
    let name = item.file_name.unwrap_or_else(|| "clipboard.bin".to_owned());
    let custom_dir = desktop.settings().clipboard_download_dir;
    let saved = tauri::async_runtime::spawn_blocking(move || save_to_downloads(custom_dir.as_deref(), &path, &name))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Couldn't save file: {e}"))?;
    Ok(saved.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_owned())
}

/// Clears the recent received clipboard ring buffer.
#[tauri::command]
pub fn clear_recent_clipboard(app: AppHandle, desktop: State<'_, Desktop>) {
    desktop.clipboard_history.lock().unwrap_or_else(|e| e.into_inner()).clear();
    refresh_tray_menu(&app);
    emit_clipboard_status(&app);
}

/// The chat a toast asked to open, once: the window asks when it's ready, in case the toast came before it listened.
#[tauri::command]
pub fn take_pending_chat(desktop: State<'_, Desktop>) -> Option<String> {
    desktop.pending_chat.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// A toast's picture as a file (toasts can only show files): the chat's photo, round, with its network's badge
/// (`omnia_os::picture`), drawn once and kept in the cache folder.
async fn toast_picture(app: &AppHandle, mxc: Option<&str>, network: Option<Network>) -> Option<PathBuf> {
    if mxc.is_none() && network.is_none() {
        return None;
    }
    let dir = app.path().app_cache_dir().ok()?.join("toast-pictures");
    let key = format!("{}|{}", mxc.unwrap_or_default(), network.map(|n| n.info().bridge).unwrap_or_default());
    let path = dir.join(format!("{:016x}.png", fnv(&key)));
    if path.exists() {
        return Some(path);
    }
    let mxc_missing = mxc.is_none();
    let photo = match mxc {
        Some(mxc) => {
            let omnia = app.state::<AppState>().session().await.ok()?;
            omnia.thumbnail(mxc, omnia_os::picture::SIZE).await.ok().map(|(bytes, _)| bytes)
        }
        None => None,
    };
    let badge = network.map(|n| {
        let info = n.info();
        let colors = info.gradient.map(|g| g.to_vec()).unwrap_or_else(|| vec![info.color]);
        omnia_os::picture::Badge { colors: colors.into_iter().map(str::to_owned).collect(), icon: info.icon.to_owned() }
    });
    // A photo that can't be fetched or read still gets the badge, but that picture isn't kept: the photo may come
    // next time.
    let (png, whole) = tauri::async_runtime::spawn_blocking(move || {
        match omnia_os::picture::toast_picture(photo.as_deref(), badge.as_ref()) {
            Some(png) => Some((png, photo.is_some() || mxc_missing)),
            None => omnia_os::picture::toast_picture(None, badge.as_ref()).map(|png| (png, false)),
        }
    })
    .await
    .ok()??;
    let path = if whole { path } else { dir.join(format!("{:016x}-once.png", fnv(&key))) };
    tokio::fs::create_dir_all(&dir).await.ok()?;
    tokio::fs::write(&path, png).await.ok()?;
    Some(path)
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100000001b3))
}

/// Shows `count` unread on the tray icon (a dot) and the taskbar button (Windows: a number on the button; Linux:
/// the launcher's count, where the desktop has one).
fn show_unread(app: &AppHandle, count: u64) {
    let desktop = app.state::<Desktop>();
    if desktop.unread.swap(count, Ordering::Relaxed) == count {
        return;
    }
    let app = app.clone();
    // Tray and window calls belong on the main thread.
    let _ = app.clone().run_on_main_thread(move || {
        let desktop = app.state::<Desktop>();
        if let Some(tray) = desktop.tray.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            // macOS: the template icon stays as it is, with the count beside it in the menu bar.
            #[cfg(target_os = "macos")]
            show_menu_bar_count(tray, if desktop.settings().menu_bar_count { count } else { 0 });
            #[cfg(not(target_os = "macos"))]
            if let Some(icon) = app.default_window_icon() {
                let image = if count > 0 {
                    let dotted = omnia_os::badge::with_dot(icon.rgba(), icon.width(), icon.height(), omnia_os::badge::RED);
                    Image::new_owned(dotted, icon.width(), icon.height())
                } else {
                    icon.clone().to_owned()
                };
                let _ = tray.set_icon(Some(image));
            }
            let tooltip = match count {
                0 => "omnia".to_owned(),
                1 => "omnia: 1 unread".to_owned(),
                n => format!("omnia: {} unread", omnia_os::badge::count_label(n)),
            };
            let _ = tray.set_tooltip(Some(tooltip));
        }
        if let Some(window) = app.get_webview_window("main") {
            show_taskbar_count(&window, if desktop.settings().taskbar_count { count } else { 0 });
        }
    });
}

/// Shows or takes off the taskbar's count after its setting changed.
fn refresh_taskbar_count(app: &AppHandle) {
    let app = app.clone();
    let _ = app.clone().run_on_main_thread(move || {
        let desktop = app.state::<Desktop>();
        let count = if desktop.settings().taskbar_count { desktop.unread.load(Ordering::Relaxed) } else { 0 };
        if let Some(window) = app.get_webview_window("main") {
            show_taskbar_count(&window, count);
        }
    });
}

/// Shows or takes off the menu bar's count after its setting changed (macOS).
fn refresh_menu_bar_count(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let app = app.clone();
        let _ = app.clone().run_on_main_thread(move || {
            let desktop = app.state::<Desktop>();
            let count = if desktop.settings().menu_bar_count { desktop.unread.load(Ordering::Relaxed) } else { 0 };
            if let Some(tray) = desktop.tray.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
                show_menu_bar_count(tray, count);
            }
        });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

/// The count beside the menu bar's template icon, none for 0.
#[cfg(target_os = "macos")]
fn show_menu_bar_count(tray: &tauri::tray::TrayIcon, count: u64) {
    let _ = tray.set_title(if count > 0 { Some(omnia_os::badge::count_label(count)) } else { None });
}

#[cfg(windows)]
fn show_taskbar_count(window: &WebviewWindow, count: u64) {
    let size = omnia_os::badge::BADGE_SIZE;
    let overlay = omnia_os::badge::count_badge(count).map(|rgba| Image::new_owned(rgba, size, size));
    if let Err(e) = window.set_overlay_icon(overlay) {
        tracing::debug!("Couldn't set the taskbar badge: {e}");
    }
}

#[cfg(not(windows))]
fn show_taskbar_count(window: &WebviewWindow, count: u64) {
    let count = (count > 0).then(|| i64::try_from(count).unwrap_or(i64::MAX));
    if let Err(e) = window.set_badge_count(count) {
        tracing::debug!("Couldn't set the launcher's count: {e}");
    }
}

// The settings screen's commands.

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopSettingsView {
    notifications: bool,
    message_previews: bool,
    close_to_tray: bool,
    taskbar_count: bool,
    menu_bar_count: bool,
    clipboard_sync: bool,
    clipboard_send: bool,
    clipboard_receive: bool,
    clipboard_auto_copy: bool,
    clipboard_media: bool,
    clipboard_images: bool,
    clipboard_files: bool,
    clipboard_max_mb: u32,
    clipboard_download_dir: Option<String>,
    call_relay: bool,
    link_previews: bool,
    start_with_computer: bool,
    /// Whether this build can start with the computer (installed builds; not development runs).
    can_start_with_computer: bool,
    sounds: BTreeMap<String, Sound>,
    has_tray: bool,
    theme: Theme,
    mica: bool,
    vibrancy: bool,
}

#[tauri::command]
pub fn desktop_settings(app: AppHandle, desktop: State<'_, Desktop>) -> DesktopSettingsView {
    let settings = desktop.settings();
    DesktopSettingsView {
        notifications: settings.notifications,
        message_previews: settings.message_previews,
        close_to_tray: settings.close_to_tray,
        taskbar_count: settings.taskbar_count,
        menu_bar_count: settings.menu_bar_count,
        clipboard_sync: settings.clipboard_sync,
        clipboard_send: settings.clipboard_send,
        clipboard_receive: settings.clipboard_receive,
        clipboard_auto_copy: settings.clipboard_auto_copy,
        clipboard_media: settings.clipboard_images || settings.clipboard_files,
        clipboard_images: settings.clipboard_images,
        clipboard_files: settings.clipboard_files,
        clipboard_max_mb: settings.clipboard_max_mb,
        clipboard_download_dir: settings.clipboard_download_dir,
        call_relay: settings.call_relay,
        link_previews: settings.link_previews,
        start_with_computer: app.autolaunch().is_enabled().unwrap_or(false),
        can_start_with_computer: !cfg!(debug_assertions),
        sounds: settings.sounds,
        has_tray: desktop.has_tray.load(Ordering::Relaxed),
        theme: settings.theme,
        mica: desktop.mica.load(Ordering::Relaxed),
        vibrancy: desktop.vibrancy.load(Ordering::Relaxed),
    }
}

/// A change from the settings screen.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum DesktopChange {
    Notifications { on: bool },
    MessagePreviews { on: bool },
    CloseToTray { on: bool },
    TaskbarCount { on: bool },
    /// macOS: the count beside the menu bar icon.
    MenuBarCount { on: bool },
    /// Clipboard sync master toggle.
    ClipboardSync { on: bool },
    /// Send clipboard changes from this computer.
    ClipboardSend { on: bool },
    /// Receive clipboard changes from other devices.
    ClipboardReceive { on: bool },
    /// Automatically write received clipboard items onto this computer's clipboard.
    ClipboardAutoCopy { on: bool },
    /// Legacy combined toggle (sets both images and files).
    ClipboardMedia { on: bool },
    /// Sync copied images.
    ClipboardImages { on: bool },
    /// Sync copied files and folders.
    ClipboardFiles { on: bool },
    /// Maximum binary clipboard size in MiB (1..=20).
    ClipboardMaxMb { mb: u32 },
    /// Custom folder for saving received clipboard files/images (`None` resets to Downloads).
    ClipboardDownloadDir { path: Option<String> },
    /// Calls on the user's other phone.
    CallRelay { on: bool },
    /// Preview cards under messages with a link.
    LinkPreviews { on: bool },
    StartWithComputer { on: bool },
    /// `key` is a bridge name, `matrix` or `reminders`.
    Sound { key: String, sound: Sound },
    Theme { theme: Theme },
}

#[tauri::command]
pub fn set_desktop_setting(app: AppHandle, desktop: State<'_, Desktop>, change: DesktopChange) -> Result<(), String> {
    match change {
        DesktopChange::Notifications { on } => desktop.change(|s| s.notifications = on),
        DesktopChange::MessagePreviews { on } => desktop.change(|s| s.message_previews = on),
        DesktopChange::CloseToTray { on } => desktop.change(|s| s.close_to_tray = on),
        DesktopChange::LinkPreviews { on } => desktop.change(|s| s.link_previews = on),
        DesktopChange::TaskbarCount { on } => {
            let changed = desktop.change(|s| s.taskbar_count = on);
            refresh_taskbar_count(&app);
            changed
        }
        DesktopChange::MenuBarCount { on } => {
            let changed = desktop.change(|s| s.menu_bar_count = on);
            refresh_menu_bar_count(&app);
            changed
        }
        DesktopChange::ClipboardSync { on } => {
            let changed = desktop.change(|s| s.clipboard_sync = on);
            desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner()).last_error = None;
            update_clipboard_polling(&app);
            tell_core_relay_settings(&app);
            refresh_tray_menu(&app);
            emit_clipboard_status(&app);
            changed
        }
        DesktopChange::ClipboardSend { on } => {
            let changed = desktop.change(|s| s.clipboard_send = on);
            desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner()).last_error = None;
            update_clipboard_polling(&app);
            tell_core_relay_settings(&app);
            emit_clipboard_status(&app);
            changed
        }
        DesktopChange::ClipboardReceive { on } => {
            let changed = desktop.change(|s| s.clipboard_receive = on);
            desktop.clipboard_status.lock().unwrap_or_else(|e| e.into_inner()).last_error = None;
            tell_core_relay_settings(&app);
            emit_clipboard_status(&app);
            changed
        }
        DesktopChange::ClipboardAutoCopy { on } => desktop.change(|s| s.clipboard_auto_copy = on),
        DesktopChange::ClipboardMedia { on } => {
            let changed = desktop.change(|s| {
                s.clipboard_media = on;
                s.clipboard_images = on;
                s.clipboard_files = on;
            });
            tell_core_relay_settings(&app);
            changed
        }
        DesktopChange::ClipboardImages { on } => {
            let changed = desktop.change(|s| {
                s.clipboard_images = on;
                s.clipboard_media = s.clipboard_images || s.clipboard_files;
            });
            tell_core_relay_settings(&app);
            changed
        }
        DesktopChange::ClipboardFiles { on } => {
            let changed = desktop.change(|s| {
                s.clipboard_files = on;
                s.clipboard_media = s.clipboard_images || s.clipboard_files;
            });
            tell_core_relay_settings(&app);
            changed
        }
        DesktopChange::ClipboardMaxMb { mb } => {
            let clamped = mb.clamp(MIN_CLIPBOARD_BLOB_MB, MAX_CLIPBOARD_BLOB_MB);
            let changed = desktop.change(|s| s.clipboard_max_mb = clamped);
            tell_core_relay_settings(&app);
            changed
        }
        DesktopChange::ClipboardDownloadDir { path } => desktop.change(|s| {
            s.clipboard_download_dir = path.map(|p| p.trim().to_owned()).filter(|p| !p.is_empty());
        }),
        DesktopChange::CallRelay { on } => {
            let changed = desktop.change(|s| s.call_relay = on);
            tell_core_relay_settings(&app);
            changed
        }
        DesktopChange::StartWithComputer { on } => {
            let autolaunch = app.autolaunch();
            if on { autolaunch.enable() } else { autolaunch.disable() }
                .map_err(|e| format!("Couldn't change starting with the computer: {e}"))?;
            desktop.change(|s| s.start_with_computer_set_up = true)
        }
        DesktopChange::Theme { theme } => {
            apply_theme(&app, theme);
            desktop.change(|s| s.theme = theme)
        }
        DesktopChange::Sound { key, sound } => desktop.change(|s| {
            if sound == Sound::Default {
                s.sounds.remove(&key);
            } else {
                s.sounds.insert(key, sound);
            }
        }),
    }
}

/// Wakes the clipboard watcher while Clipboard Sync and Send are both on, and lets it sleep otherwise (Windows, macOS).
fn update_clipboard_polling(app: &AppHandle) {
    let settings = app.state::<Desktop>().settings();
    crate::relay::set_polling_active(settings.clipboard_sync && settings.clipboard_send);
}

/// Passes the relay settings to the running session, if there is one.
fn tell_core_relay_settings(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(omnia) = app.state::<AppState>().omnia.read().await.clone() {
            apply_relay_settings(&app, &omnia);
        }
    });
}

/// Shows a toast as a message from `network` would, so its sound and look can be tried.
#[tauri::command]
pub async fn test_notification(app: AppHandle, network: Option<String>) -> Result<(), String> {
    let network = network.as_deref().and_then(Network::from_bridge);
    let toast = Toast {
        kind: ToastKind::Message,
        room_id: "!omnia-test".to_owned(),
        reply_room_id: "!omnia-test".to_owned(),
        event_id: Some(format!("$test-{}", fnv(&format!("{:?}", std::time::SystemTime::now())))),
        title: "omnia".to_owned(),
        body: match network {
            Some(n) => format!("This is how a {} message looks and sounds.", n.display_name()),
            None => "This is how a message looks and sounds.".to_owned(),
        },
        avatar: None,
        network: network.map(Network::bridge),
        noisy: true,
    };
    let settings = app.state::<Desktop>().settings();
    let image = toast_picture(&app, None, network).await;
    // No chat: using it just brings the window back.
    let spec = ToastSpec { reply: false, mark_read: false, copy_code: None, copy_text: false, payload: "{}".to_owned(), ..settings.toast_spec(&toast, image) };
    tauri::async_runtime::spawn_blocking(move || omnia_os::show(spec))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Couldn't show a notification: {e:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toast(kind: ToastKind, network: Option<&'static str>, noisy: bool) -> Toast {
        Toast {
            kind,
            room_id: "!a:x".into(),
            reply_room_id: "!b:x".into(),
            event_id: Some("$e".into()),
            title: "Mum".into(),
            body: "Dinner?".into(),
            avatar: None,
            network,
            noisy,
        }
    }

    #[test]
    fn each_network_has_its_own_sound_and_quiet_messages_have_none() {
        let mut settings = DesktopSettings::default();
        settings.sounds.insert("whatsapp".into(), Sound::Im);
        settings.sounds.insert("matrix".into(), Sound::Mail);
        settings.sounds.insert("reminders".into(), Sound::Reminder);
        assert_eq!(settings.sound_for(&toast(ToastKind::Message, Some("whatsapp"), true)), Sound::Im);
        assert_eq!(settings.sound_for(&toast(ToastKind::Message, Some("signal"), true)), Sound::Default);
        assert_eq!(settings.sound_for(&toast(ToastKind::Message, None, true)), Sound::Mail);
        assert_eq!(settings.sound_for(&toast(ToastKind::Reminder, None, true)), Sound::Reminder);
        assert_eq!(settings.sound_for(&toast(ToastKind::Message, Some("whatsapp"), false)), Sound::None);
    }

    #[test]
    fn a_message_toast_offers_reply_and_mark_as_read_and_hides_its_text_if_asked() {
        let mut settings = DesktopSettings::default();
        let spec = settings.toast_spec(&toast(ToastKind::Message, Some("whatsapp"), true), None);
        assert!(spec.reply && spec.mark_read && !spec.reminder);
        assert_eq!((spec.group.as_str(), spec.body.as_str()), ("!a:x", "Dinner?"));
        assert_eq!(spec.attribution.as_deref(), Some("WhatsApp"));
        let payload: ToastPayload = serde_json::from_str(&spec.payload).unwrap();
        assert_eq!((payload.room.as_str(), payload.title.is_empty()), ("!a:x", false));
        settings.message_previews = false;
        assert_eq!(settings.toast_spec(&toast(ToastKind::Message, None, true), None).body, "New message");
        let reminder = settings.toast_spec(&toast(ToastKind::Reminder, None, true), None);
        assert!(reminder.reminder && !reminder.reply);
        assert_eq!(reminder.body, "Dinner?");
    }

    #[test]
    fn a_verification_code_toast_offers_to_copy_the_code() {
        let mut settings = DesktopSettings::default();
        let mut code = toast(ToastKind::Message, None, true);
        code.body = "Your Google verification code is 482913".into();
        let spec = settings.toast_spec(&code, None);
        assert_eq!(spec.copy_code.as_deref(), Some("482913"));
        let payload: ToastPayload = serde_json::from_str(&spec.payload).unwrap();
        assert_eq!(payload.code, "482913");
        // An ordinary message has none, and neither has a toast whose text is hidden or one that isn't a message.
        assert_eq!(settings.toast_spec(&toast(ToastKind::Message, None, true), None).copy_code, None);
        code.kind = ToastKind::Reminder;
        assert_eq!(settings.toast_spec(&code, None).copy_code, None);
        code.kind = ToastKind::Message;
        settings.message_previews = false;
        assert_eq!(settings.toast_spec(&code, None).copy_code, None);
    }

    #[test]
    fn a_ringing_call_makes_a_noisy_toast_that_the_missed_one_replaces() {
        let ringing = CallToast {
            call_id: "c1".into(),
            action: CallAction::Show,
            ringing: true,
            title: "Jane is calling".into(),
            detail: "On My Phone".into(),
            room_id: None,
        };
        let missed = CallToast { ringing: false, title: "Missed call from Jane".into(), ..ringing.clone() };
        let (first, second) = (call_spec(&ringing), call_spec(&missed));
        assert_eq!((first.title.as_str(), first.body.as_str()), ("Jane is calling", "On My Phone"));
        assert_ne!(first.sound, Sound::None);
        assert_eq!(second.sound, Sound::None);
        // The same group and tag: Windows and the notification service replace the toast in place.
        assert_eq!((first.group.clone(), first.tag.clone()), (second.group, second.tag));
        assert!(
            !first.reply
                && !first.mark_read
                && !first.reminder
                && first.copy_code.is_none()
                && !first.copy_text
                && !first.open_chat
        );

        // When matched to a known chat, both incoming and missed toasts offer "Open chat" with the room payload.
        let matched_ringing = CallToast { room_id: Some("!jane:x".into()), ..ringing };
        let matched_missed = CallToast { room_id: Some("!jane:x".into()), ..missed };
        for spec in [call_spec(&matched_ringing), call_spec(&matched_missed)] {
            assert!(spec.open_chat);
            let payload: ToastPayload = serde_json::from_str(&spec.payload).unwrap();
            assert_eq!(payload.room, "!jane:x");
            assert!(omnia_os::toast_xml(&spec).contains(r#"<action content="Open chat""#));
        }
    }

    #[test]
    fn copied_text_is_offered_with_a_copy_button_and_a_payload_that_says_so() {
        let offer = ClipboardOffer {
            text: "a long text".into(),
            title: "Clipboard from My Phone".into(),
            preview: "a long".into(),
            device_name: Some("My Phone".into()),
            content: ClipboardContent::Text { text: "a long text".into() },
        };
        let manual = clipboard_spec(&offer, false, Some(7));
        assert_eq!((manual.title.as_str(), manual.body.as_str()), ("Clipboard from My Phone", "a long"));
        assert!(manual.copy_text && !manual.save_file && !manual.reply && !manual.mark_read);
        // The text itself isn't in the toast.
        assert!(!manual.payload.contains("a long text"));
        let payload: ToastPayload = serde_json::from_str(&manual.payload).unwrap();
        assert!(payload.clip && payload.clip_id == Some(7) && payload.room.is_empty());

        let auto = clipboard_spec(&offer, true, Some(8));
        assert_eq!(auto.title.as_str(), "Copied from My Phone");
        assert!(!auto.copy_text && !auto.save_file);

        let image_offer = ClipboardOffer {
            text: String::new(),
            title: "Image from My Phone".into(),
            preview: "shot.png · 4.0 KB".into(),
            device_name: Some("My Phone".into()),
            content: ClipboardContent::Image {
                bytes: vec![1, 2, 3],
                mime: "image/png".into(),
                name: "shot.png".into(),
                sha256: "img".into(),
            },
        };
        let manual_image = clipboard_spec(&image_offer, false, Some(9));
        assert!(manual_image.copy_text && manual_image.save_file);
        let auto_image = clipboard_spec(&image_offer, true, Some(10));
        assert!(!auto_image.copy_text && auto_image.save_file);

        let file_offer = ClipboardOffer {
            text: String::new(),
            title: "File from My Phone".into(),
            preview: "report.pdf · 2.0 KB".into(),
            device_name: Some("My Phone".into()),
            content: ClipboardContent::File {
                bytes: vec![1, 2, 3],
                mime: "application/pdf".into(),
                name: "report.pdf".into(),
                sha256: "abc".into(),
            },
        };
        let file_toast = clipboard_spec(&file_offer, true, Some(11));
        assert!(file_toast.save_file && !file_toast.copy_text);
    }

    #[test]
    fn clipboard_status_reports_off_paused_active_and_error_states() {
        let mut settings = DesktopSettings::default();
        let mut state = ClipboardStatusState::default();
        assert_eq!(compute_clipboard_status(&settings, &state, Vec::new()).state, "off");

        settings.clipboard_sync = true;
        settings.clipboard_send = false;
        settings.clipboard_receive = false;
        assert_eq!(compute_clipboard_status(&settings, &state, Vec::new()).state, "paused");

        settings.clipboard_send = true;
        settings.clipboard_receive = true;
        let active = compute_clipboard_status(&settings, &state, Vec::new());
        assert_eq!(active.state, "active");
        assert_eq!(active.summary, "Clipboard Sync active");

        state.last_error = Some(ClipboardErrorInfo { message: "Network offline".into(), at: 500 });
        let errored = compute_clipboard_status(&settings, &state, Vec::new());
        assert_eq!(errored.state, "error");
        assert_eq!(errored.summary, "Network offline");

        state.last_sent = Some(ClipboardActivity { label: "hello".into(), at: 600, device_name: None });
        let recovered = compute_clipboard_status(&settings, &state, Vec::new());
        assert_eq!(recovered.state, "active");
        assert!(recovered.last_error.is_none());
    }

    #[test]
    fn clipboard_sync_is_off_by_default_and_calls_are_on() {
        let settings = DesktopSettings::default();
        assert!(
            !settings.clipboard_sync
                && settings.clipboard_send
                && settings.clipboard_receive
                && settings.clipboard_auto_copy
                && settings.clipboard_images
                && settings.clipboard_files
                && settings.clipboard_max_mb == 20
                && settings.clipboard_download_dir.is_none()
                && settings.call_relay
        );
        let older = DesktopSettings::from_json_bytes(br#"{"closeToTray": false, "clipboardMedia": false}"#).unwrap();
        assert!(!older.clipboard_sync && !older.clipboard_images && !older.clipboard_files && older.clipboard_send && older.clipboard_receive);
        let clamped = DesktopSettings::from_json_bytes(br#"{"clipboardMaxMb": 99}"#).unwrap();
        assert_eq!(clamped.clipboard_max_mb, 20);
        assert_eq!(clamped.max_blob_bytes(), 20 * 1024 * 1024);
    }

    #[test]
    fn custom_download_folder_is_used_when_set() {
        let dir = std::env::temp_dir().join(format!("omnia-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = std::env::temp_dir().join(format!("omnia-dl-src-{}.txt", std::process::id()));
        std::fs::write(&src, b"test file").unwrap();
        let saved = save_to_downloads(Some(dir.to_str().unwrap()), &src, "note.txt").unwrap();
        assert_eq!(saved, dir.join("note.txt"));
        assert_eq!(std::fs::read(&saved).unwrap(), b"test file");
        let _ = std::fs::remove_file(&src);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_files_from_older_builds_get_the_defaults() {
        let settings: DesktopSettings = serde_json::from_str(r#"{"closeToTray": false}"#).unwrap();
        assert!(!settings.close_to_tray);
        assert!(settings.notifications && settings.message_previews && settings.taskbar_count && settings.menu_bar_count);
    }
}
