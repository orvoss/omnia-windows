//! What omnia does differently on each system: toast notifications (Windows' own toasts with a quick reply box, macOS's
//! UserNotifications with inline reply, the freedesktop notification service on Linux), the process's app id on
//! Windows, and the badge pictures for the tray and the taskbar (plain RGBA, drawn here so they're the same everywhere
//! and tested on Linux).

pub mod badge;
pub mod clipboard;
pub mod files;
pub mod picture;
#[cfg(any(windows, target_os = "linux", test))]
mod bounded;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_ui;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The app's id on Windows (AppUserModelID): the installer gives the Start menu shortcut this id (Tauri's bundle
/// identifier), and toasts are shown under it.
pub const APP_ID: &str = "com.orvos.omnia";

/// A toast's sound. Windows only lets a desktop app use its own toast sounds; Linux maps them to freedesktop sound
/// names; macOS plays omnia's own tones, bundled in the app's `Resources` (`app/sounds`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sound {
    #[default]
    Default,
    Im,
    Mail,
    Reminder,
    Sms,
    /// Silent.
    None,
}

impl Sound {
    pub const ALL: [Sound; 6] = [Sound::Default, Sound::Im, Sound::Mail, Sound::Reminder, Sound::Sms, Sound::None];

    /// Windows' `ms-winsoundevent` name, or `None` for silent.
    pub fn windows_name(self) -> Option<&'static str> {
        match self {
            Sound::Default => Some("ms-winsoundevent:Notification.Default"),
            Sound::Im => Some("ms-winsoundevent:Notification.IM"),
            Sound::Mail => Some("ms-winsoundevent:Notification.Mail"),
            Sound::Reminder => Some("ms-winsoundevent:Notification.Reminder"),
            Sound::Sms => Some("ms-winsoundevent:Notification.SMS"),
            Sound::None => None,
        }
    }

    /// The freedesktop sound theme name, or `None` for silent.
    pub fn freedesktop_name(self) -> Option<&'static str> {
        match self {
            Sound::Default | Sound::Im => Some("message-new-instant"),
            Sound::Mail => Some("message-new-email"),
            Sound::Reminder => Some("alarm-clock-elapsed"),
            Sound::Sms => Some("message"),
            Sound::None => None,
        }
    }

    /// The macOS sound file in the app bundle's `Resources` (`UNNotificationSound.soundNamed` only looks there and in
    /// `~/Library/Sounds`, never in `/System/Library/Sounds`); `"default"` uses `UNNotificationSound.defaultSound`.
    /// `None` for silent.
    pub fn macos_name(self) -> Option<&'static str> {
        match self {
            Sound::Default => Some("default"),
            Sound::Im => Some("omnia-im.aiff"),
            Sound::Mail => Some("omnia-mail.aiff"),
            Sound::Reminder => Some("omnia-reminder.aiff"),
            Sound::Sms => Some("omnia-sms.aiff"),
            Sound::None => None,
        }
    }
}

/// What a toast shows and offers.
#[derive(Clone, Debug, Default)]
pub struct ToastSpec {
    /// The chat it belongs to: [`clear_group`] takes down all of a chat's toasts.
    pub group: String,
    /// Unique per toast (an event id); a toast with the same group and tag replaces the old one.
    pub tag: String,
    pub title: String,
    pub body: String,
    /// The small grey line under the text: the network's name.
    pub attribution: Option<String>,
    /// A picture file shown next to the text, already round (see [`picture`]).
    pub image: Option<PathBuf>,
    pub sound: Sound,
    /// A reply box with a Send button.
    pub reply: bool,
    /// A "Mark as read" button.
    pub mark_read: bool,
    /// A "Copy 123456" button, for a message that is a verification code.
    pub copy_code: Option<String>,
    /// A plain "Copy" button, for text/images copied on another device (the item stays in the app).
    pub copy_text: bool,
    /// A "Save" button, for received files or auto-copied images saved to Downloads on click.
    pub save_file: bool,
    /// An "Open chat" button, for relayed phone calls matched to a known chat.
    pub open_chat: bool,
    /// A reminder: stays on screen until dismissed (Windows' reminder scenario). On macOS it is also time sensitive.
    pub reminder: bool,
    /// Breaks through Focus on macOS (interruption level `timeSensitive`; needs the time-sensitive notifications
    /// entitlement, else macOS shows it as an ordinary notification). Ignored elsewhere.
    pub time_sensitive: bool,
    /// What the app needs to act on the toast (its chat), handed back with each activation. It travels inside the
    /// toast itself, so a toast clicked after omnia restarted still says which chat it's for.
    pub payload: String,
}

/// What the user did with a toast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Activation {
    /// Clicked the toast: open its chat.
    Open,
    /// Sent this text from the reply box.
    Reply(String),
    MarkRead,
    /// Pressed "Copy 123456" ([`ToastSpec::copy_code`]) or "Copy" ([`ToastSpec::copy_text`]).
    CopyCode,
    /// Pressed "Save" ([`ToastSpec::save_file`]) on a received clipboard image or file.
    SaveFile,
}

/// Called with what the user did and the toast's [`ToastSpec::payload`].
pub type OnActivate = Arc<dyn Fn(Activation, String) + Send + Sync>;

/// The app's handler, and activations that came before it was set (a toast that started omnia).
type HandlerSlot = (Option<OnActivate>, Vec<(Activation, String)>);
static ON_ACTIVATE: Mutex<HandlerSlot> = Mutex::new((None, Vec::new()));

/// Activations handled lately, so one heard twice (Windows can report a click both to the running toast's event and
/// to the COM activator) is acted on once.
static RECENT: Mutex<Vec<(Instant, String)>> = Mutex::new(Vec::new());

/// Sets what toasts' clicks and buttons do. Activations that came before are handed to it at once.
pub fn set_on_activate(handler: OnActivate) {
    let waiting = {
        let mut slot = ON_ACTIVATE.lock().unwrap_or_else(|e| e.into_inner());
        slot.0 = Some(handler.clone());
        std::mem::take(&mut slot.1)
    };
    for (activation, payload) in waiting {
        handler(activation, payload);
    }
}

/// Acts on a toast's activation `arguments` (see [`toast_xml`]) and reply text, once.
pub(crate) fn dispatch(arguments: &str, reply: Option<String>) {
    let Some((activation, payload)) = activation_for(arguments, reply) else { return };
    let key = format!("{arguments}\u{0}{activation:?}");
    {
        let mut recent = RECENT.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        recent.retain(|(at, _)| now.duration_since(*at) < Duration::from_secs(10));
        if recent.iter().any(|(_, k)| *k == key) {
            return;
        }
        recent.push((now, key));
    }
    let handler = {
        let mut slot = ON_ACTIVATE.lock().unwrap_or_else(|e| e.into_inner());
        match &slot.0 {
            Some(handler) => handler.clone(),
            None => {
                slot.1.push((activation, payload));
                return;
            }
        }
    };
    handler(activation, payload);
}

/// Sets up the process for toasts and the taskbar (Windows: the app id, so they're grouped under the installed
/// app's shortcut). Call once, before any window is made.
pub fn init() {
    #[cfg(windows)]
    windows::init();
}

/// The argument Windows starts omnia with when a toast is used while omnia isn't running (see
/// [`listen_for_activations`]).
pub const TOAST_ACTIVATED: &str = "-ToastActivated";

/// Windows: takes toast activations through COM (omnia's activator class, registered by [`register`]), so a toast
/// used after omnia quit or restarted starts it with [`TOAST_ACTIVATED`] and still reaches [`set_on_activate`]'s
/// handler. macOS: installs the `UNUserNotificationCenter` delegate, registers action categories, and asks for
/// notification permission. Call once on the main thread, after the event loop exists.
pub fn listen_for_activations() {
    #[cfg(windows)]
    windows::listen_for_activations();
    #[cfg(target_os = "macos")]
    macos::listen_for_activations();
}

/// Registers omnia's app id with Windows (its name and picture on toasts and in notification settings), for this
/// user, and omnia as the COM activator of its toasts (this executable, started with [`TOAST_ACTIVATED`]). Needed
/// besides the installer's shortcut: the MSI's shortcut has no app id, and development runs have no shortcut at all.
/// `icon` is a PNG file.
pub fn register(display_name: &str, icon: Option<&std::path::Path>) {
    #[cfg(windows)]
    windows::register(display_name, icon);
    let _ = (display_name, icon);
}

/// Whether the window can have macOS's vibrancy (translucent) backdrop: always on macOS, never elsewhere.
pub fn supports_vibrancy() -> bool {
    cfg!(target_os = "macos")
}

/// Brings omnia in front of other apps (macOS; nothing elsewhere, where showing the window is enough). Safe from any
/// thread: off the main thread it happens shortly after, on the main thread.
pub fn activate_app() {
    #[cfg(target_os = "macos")]
    macos_ui::activate_app();
}

/// Bounces omnia's Dock icon while another app is active (macOS): until omnia is activated when `critical`, once
/// otherwise. Nothing elsewhere. Safe from any thread.
pub fn request_user_attention(critical: bool) {
    #[cfg(target_os = "macos")]
    macos_ui::request_user_attention(critical);
    let _ = critical;
}

/// Calls `on_crash` when the web view's content process dies (macOS: `webViewWebContentProcessDidTerminate:`), so
/// the app can reload it. `wk_webview_ptr` is the `WKWebView*` from Tauri's `PlatformWebview::inner()`; its own
/// navigation delegate keeps getting every call. Main thread only. Does nothing elsewhere.
pub fn install_wkwebview_crash_handler(
    wk_webview_ptr: *mut std::ffi::c_void,
    on_crash: Arc<dyn Fn() + Send + Sync>,
) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return macos_ui::install_wkwebview_crash_handler(wk_webview_ptr, on_crash);
    #[allow(unreachable_code)]
    {
        let _ = (wk_webview_ptr, on_crash);
        Ok(())
    }
}

/// Shows macOS's share sheet (`NSSharingServicePicker`) for the file at `path`, pointing at (`x`, `y`) in `ns_view_ptr`
/// (an `NSView*`, Tauri's `ns_view()`), measured from its top-left like CSS. Main thread only.
pub fn show_share_sheet(ns_view_ptr: *mut std::ffi::c_void, path: &std::path::Path, x: f64, y: f64) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return macos_ui::show_share_sheet(ns_view_ptr, path, x, y);
    #[allow(unreachable_code)]
    {
        let _ = (ns_view_ptr, path, x, y);
        Err(anyhow::anyhow!("Share sheet is only available on macOS"))
    }
}

/// Previews the file at `path` in macOS's Quick Look panel (images, PDFs, audio, video, documents).
pub fn quick_look_file(path: &std::path::Path) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return macos_ui::quick_look_file(path);
    #[allow(unreachable_code)]
    {
        let _ = path;
        Err(anyhow::anyhow!("Quick Look is only available on macOS"))
    }
}

/// Whether the window can have Windows 11's Mica backdrop (Windows 11, build 22000 and up; never elsewhere).
pub fn supports_mica() -> bool {
    #[cfg(windows)]
    return windows::build_number().is_some_and(|b| b >= 22000);
    #[allow(unreachable_code)]
    false
}

/// Shows a toast. Its clicks and buttons go to [`set_on_activate`]'s handler (on a system thread). Blocks briefly (it
/// talks to the system's notification service): call it off the async runtime.
pub fn show(spec: ToastSpec) -> anyhow::Result<()> {
    #[cfg(windows)]
    return windows::show(spec);
    #[cfg(target_os = "linux")]
    return linux::show(spec);
    #[cfg(target_os = "macos")]
    return macos::show(spec);
    #[allow(unreachable_code)]
    {
        let _ = spec;
        Ok(())
    }
}

/// Takes down every toast of `group` (the chat was opened or read, here or on another device). Linux closes the
/// chat's one notification, which each new message replaces.
pub fn clear_group(group: &str) {
    #[cfg(windows)]
    windows::clear_group(group);
    #[cfg(target_os = "linux")]
    linux::clear_group(group);
    #[cfg(target_os = "macos")]
    macos::clear_group(group);
    let _ = group;
}

/// The copy button's label: "Copy 123456" for a code, "Copy" for an offered clip.
pub fn copy_label(spec: &ToastSpec) -> Option<String> {
    match &spec.copy_code {
        Some(code) => Some(format!("Copy {code}")),
        None if spec.copy_text => Some("Copy".to_owned()),
        None => None,
    }
}

/// Escapes text for toast XML.
pub fn xml_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 can't hold most control characters at all.
            c if (c as u32) < 0x20 && !matches!(c, '\n' | '\r' | '\t') => {}
            c => out.push(c),
        }
    }
    out
}

/// The toast's XML for Windows (`ToastGeneric`), built from `spec`. Kept here, not in the Windows module, so it's
/// tested on Linux.
pub fn toast_xml(spec: &ToastSpec) -> String {
    let mut xml = String::new();
    let scenario = if spec.reminder { r#" scenario="reminder""# } else { "" };
    let args = |action: &str| xml_escape(&format!("{action}:{}", spec.payload));
    xml.push_str(&format!(
        r#"<toast launch="{}" activationType="foreground"{scenario}><visual><binding template="ToastGeneric">"#,
        args("open")
    ));
    xml.push_str(&format!(r#"<text hint-maxLines="1">{}</text>"#, xml_escape(&spec.title)));
    xml.push_str(&format!("<text>{}</text>", xml_escape(&spec.body)));
    if let Some(attribution) = &spec.attribution {
        xml.push_str(&format!(r#"<text placement="attribution">{}</text>"#, xml_escape(attribution)));
    }
    if let Some(image) = &spec.image {
        let uri = format!("file:///{}", image.display().to_string().replace('\\', "/").trim_start_matches('/'));
        xml.push_str(&format!(r#"<image placement="appLogoOverride" src="{}"/>"#, xml_escape(&uri)));
    }
    xml.push_str("</binding></visual>");
    let mut actions = String::new();
    if spec.reply {
        actions.push_str(r#"<input id="reply" type="text" placeHolderContent="Reply"/>"#);
        actions.push_str(&format!(
            r#"<action content="Send" arguments="{}" hint-inputId="reply" activationType="foreground"/>"#,
            args("reply")
        ));
    }
    if let Some(label) = copy_label(spec) {
        actions.push_str(&format!(
            r#"<action content="{}" arguments="{}" activationType="foreground"/>"#,
            xml_escape(&label),
            args("copy")
        ));
    }
    if spec.save_file {
        actions.push_str(&format!(
            r#"<action content="Save" arguments="{}" activationType="foreground"/>"#,
            args("save")
        ));
    }
    if spec.open_chat {
        actions.push_str(&format!(
            r#"<action content="Open chat" arguments="{}" activationType="foreground"/>"#,
            args("open")
        ));
    }
    if spec.mark_read {
        actions.push_str(&format!(r#"<action content="Mark as read" arguments="{}" activationType="foreground"/>"#, args("read")));
    }
    if spec.reminder {
        // A reminder toast needs a button to stay on screen.
        actions.push_str(&format!(r#"<action content="Open" arguments="{}" activationType="foreground"/>"#, args("open")));
        actions.push_str(r#"<action content="Dismiss" arguments="dismiss" activationType="system"/>"#);
    }
    if !actions.is_empty() {
        xml.push_str(&format!("<actions>{actions}</actions>"));
    }
    match spec.sound.windows_name() {
        Some(sound) => xml.push_str(&format!(r#"<audio src="{sound}"/>"#)),
        None => xml.push_str(r#"<audio silent="true"/>"#),
    }
    xml.push_str("</toast>");
    xml
}

/// What a toast's activation arguments (`<action>:<payload>`) and reply text mean, with the payload.
pub fn activation_for(arguments: &str, reply: Option<String>) -> Option<(Activation, String)> {
    let (action, payload) = arguments.split_once(':').unwrap_or((arguments, ""));
    let activation = match action {
        "reply" => Activation::Reply(reply.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty())?),
        "read" => Activation::MarkRead,
        "copy" => Activation::CopyCode,
        "save" => Activation::SaveFile,
        "dismiss" => return None,
        _ => Activation::Open,
    };
    Some((activation, payload.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_text_is_escaped() {
        let spec = ToastSpec { title: "Tom & <Jerry>".into(), body: "\"hi\"\u{1}".into(), ..ToastSpec::default() };
        let xml = toast_xml(&spec);
        assert!(xml.contains("<text hint-maxLines=\"1\">Tom &amp; &lt;Jerry&gt;</text>"));
        assert!(xml.contains("<text>&quot;hi&quot;</text>"));
    }

    #[test]
    fn a_message_toast_has_a_reply_box_mark_as_read_and_its_sound() {
        let spec = ToastSpec {
            title: "Mum".into(),
            body: "Dinner?".into(),
            attribution: Some("WhatsApp".into()),
            image: Some(PathBuf::from(r"C:\Users\d\AppData\Local\omnia\a.png")),
            sound: Sound::Im,
            reply: true,
            mark_read: true,
            payload: r#"{"room":"!a:b"}"#.into(),
            ..ToastSpec::default()
        };
        let xml = toast_xml(&spec);
        assert!(xml.contains(r#"<input id="reply" type="text""#));
        assert!(xml.contains(r#"<toast launch="open:{&quot;room&quot;:&quot;!a:b&quot;}""#));
        assert!(xml.contains(r#"arguments="reply:{&quot;room&quot;:&quot;!a:b&quot;}" hint-inputId="reply""#));
        assert!(xml.contains(r#"arguments="read:{"#));
        assert!(xml.contains(r#"<text placement="attribution">WhatsApp</text>"#));
        assert!(xml.contains(r#"src="file:///C:/Users/d/AppData/Local/omnia/a.png""#));
        assert!(xml.contains("Notification.IM"));
        assert!(!xml.contains("scenario"));
    }

    #[test]
    fn a_code_toast_offers_copy_with_the_code_first() {
        let spec = ToastSpec {
            copy_code: Some("482913".into()),
            mark_read: true,
            payload: r#"{"room":"!a:b"}"#.into(),
            ..ToastSpec::default()
        };
        let xml = toast_xml(&spec);
        assert!(xml.contains(r#"<action content="Copy 482913" arguments="copy:{&quot;room&quot;:&quot;!a:b&quot;}""#));
        assert!(xml.find("Copy 482913") < xml.find("Mark as read"));
        assert!(!toast_xml(&ToastSpec::default()).contains("Copy"));
        assert_eq!(activation_for("copy:{}", None), Some((Activation::CopyCode, "{}".to_owned())));
    }

    #[test]
    fn copied_text_from_another_device_offers_a_plain_copy_button() {
        let spec = ToastSpec { copy_text: true, payload: "{}".into(), ..ToastSpec::default() };
        assert_eq!(copy_label(&spec).as_deref(), Some("Copy"));
        assert!(toast_xml(&spec).contains(r#"<action content="Copy" arguments="copy:{}""#));
        assert_eq!(copy_label(&ToastSpec::default()), None);

        let image = ToastSpec { copy_text: true, save_file: true, payload: "{}".into(), ..ToastSpec::default() };
        let xml = toast_xml(&image);
        assert!(xml.contains(r#"<action content="Copy" arguments="copy:{}""#));
        assert!(xml.contains(r#"<action content="Save" arguments="save:{}""#));
        assert_eq!(activation_for("save:{}", None), Some((Activation::SaveFile, "{}".to_owned())));
    }

    #[test]
    fn a_call_toast_with_matched_chat_offers_open_chat_action() {
        let spec = ToastSpec {
            title: "Jane is calling".into(),
            body: "On My Phone".into(),
            open_chat: true,
            payload: r#"{"room":"!jane:x"}"#.into(),
            ..ToastSpec::default()
        };
        let xml = toast_xml(&spec);
        assert!(xml.contains(r#"<toast launch="open:{&quot;room&quot;:&quot;!jane:x&quot;}""#));
        assert!(xml.contains(r#"<action content="Open chat" arguments="open:{&quot;room&quot;:&quot;!jane:x&quot;}" activationType="foreground"/>"#));
        assert_eq!(
            activation_for(r#"open:{"room":"!jane:x"}"#, None),
            Some((Activation::Open, r#"{"room":"!jane:x"}"#.to_owned()))
        );
        assert!(!toast_xml(&ToastSpec::default()).contains("Open chat"));
    }

    #[test]
    fn a_silent_reminder_stays_up_with_open_and_dismiss() {
        let spec = ToastSpec { reminder: true, sound: Sound::None, ..ToastSpec::default() };
        let xml = toast_xml(&spec);
        assert!(xml.contains(r#"scenario="reminder""#));
        assert!(xml.contains(r#"arguments="dismiss" activationType="system""#));
        assert!(xml.contains(r#"<audio silent="true"/>"#));
    }

    #[test]
    fn macos_sounds_are_the_bundled_files() {
        assert_eq!(Sound::Default.macos_name(), Some("default"));
        assert_eq!(Sound::None.macos_name(), None);
        for sound in [Sound::Im, Sound::Mail, Sound::Reminder, Sound::Sms] {
            let name = sound.macos_name().unwrap();
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/sounds").join(name);
            assert!(name.ends_with(".aiff") && path.is_file(), "{name} isn't in app/sounds");
        }
    }

    #[test]
    fn non_macos_fallbacks() {
        #[cfg(not(target_os = "macos"))]
        {
            assert!(!supports_vibrancy());
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
            assert!(show_share_sheet(std::ptr::null_mut(), &path, 0.0, 0.0).is_err());
            assert!(quick_look_file(&path).is_err());
            assert!(install_wkwebview_crash_handler(std::ptr::null_mut(), Arc::new(|| {})).is_ok());
            activate_app();
            request_user_attention(true);
        }
    }

    #[test]
    fn activations() {
        let p = |a: Activation, payload: &str| Some((a, payload.to_owned()));
        assert_eq!(activation_for("open:x", None), p(Activation::Open, "x"));
        assert_eq!(activation_for("", None), p(Activation::Open, ""));
        assert_eq!(activation_for("reply:{\"a\":\"b:c\"}", Some("  hi ".into())), p(Activation::Reply("hi".into()), "{\"a\":\"b:c\"}"));
        assert_eq!(activation_for("reply:x", Some("  ".into())), None);
        assert_eq!(activation_for("read:x", None), p(Activation::MarkRead, "x"));
        assert_eq!(activation_for("dismiss", None), None);
    }

    #[test]
    fn an_activation_heard_twice_is_handled_once_and_early_ones_wait_for_the_handler() {
        dispatch("open:early", None);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        set_on_activate(Arc::new(move |a, payload| log.lock().unwrap_or_else(|e| e.into_inner()).push((a, payload))));
        dispatch("read:twice", None);
        dispatch("read:twice", None);
        dispatch("open:twice", None);
        assert_eq!(
            *seen.lock().unwrap_or_else(|e| e.into_inner()),
            vec![
                (Activation::Open, "early".to_owned()),
                (Activation::MarkRead, "twice".to_owned()),
                (Activation::Open, "twice".to_owned()),
            ]
        );
    }
}
