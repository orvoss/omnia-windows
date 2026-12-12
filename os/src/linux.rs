//! Notifications through the freedesktop notification service (D-Bus). Each chat keeps one notification, replaced
//! by its next message, and reading the chat closes it ([`clear_group`]).
//!
//! Everything goes over one session bus connection, and one thread listens on it for every notification's clicks
//! and closings (`ActionInvoked`, `NotificationClosed`). Some servers (GNOME Shell's) send those signals only to the
//! connection that showed the notification, so the same connection shows them all. (A thread per notification, each
//! waiting for its own signals, piled up whenever a server never said a notification closed.)

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use anyhow::{Context, Result};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::Value;

use super::bounded::Bounded;
use super::{ToastSpec, dispatch};

/// The installed desktop entry's and icon's name (Tauri names both after the binary).
const DESKTOP_NAME: &str = "omnia";
const BUS_NAME: &str = "org.freedesktop.Notifications";
const OBJECT_PATH: &str = "/org/freedesktop/Notifications";
const INTERFACE: &str = "org.freedesktop.Notifications";
/// The chats whose notifications are remembered (for replacing, closing, and acting on clicks). Past this the oldest
/// are forgotten: still on screen maybe, but a click on one does nothing.
const MAX_SHOWN: usize = 200;
/// Signals queued for the listener before the oldest are dropped.
const MAX_QUEUED_SIGNALS: usize = 64;

/// A chat's notification on screen: the server's id for it and what a click hands back.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shown {
    id: u32,
    payload: String,
}

/// Each chat's notification by group, so its next one replaces it and reading the chat can close it.
static SHOWN: LazyLock<Mutex<Bounded<String, Shown>>> = LazyLock::new(|| Mutex::new(Bounded::new(MAX_SHOWN)));

/// The session bus connection notifications go over, made with its listener when the first one is shown, and made
/// again (with a new listener) if the bus goes away.
static BUS: Mutex<Option<Connection>> = Mutex::new(None);

pub fn show(spec: ToastSpec) -> Result<()> {
    let replaces = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).get(&spec.group).map_or(0, |s| s.id);
    let body = html_escape(&spec.body);
    let mut actions = vec![("default", "Open".to_owned())];
    if spec.open_chat {
        actions.push(("open", "Open chat".to_owned()));
    }
    if let Some(label) = super::copy_label(&spec) {
        actions.push(("copy", label));
    }
    if spec.save_file {
        actions.push(("save", "Save".to_owned()));
    }
    if spec.mark_read {
        actions.push(("read", "Mark as read".to_owned()));
    }
    let actions: Vec<&str> = actions.iter().flat_map(|(key, label)| [*key, label.as_str()]).collect();
    let image = spec.image.as_ref().map(|path| path.display().to_string());
    let mut hints: HashMap<&str, Value<'_>> = HashMap::new();
    hints.insert("category", Value::from(if spec.reminder { "x-omnia.reminder" } else { "im.received" }));
    hints.insert("desktop-entry", Value::from(DESKTOP_NAME));
    if let Some(image) = &image {
        hints.insert("image-path", Value::from(image.as_str()));
    }
    match spec.sound.freedesktop_name() {
        Some(sound) => hints.insert("sound-name", Value::from(sound)),
        None => hints.insert("suppress-sound", Value::from(true)),
    };
    // The server's default expiry.
    let expire_timeout = -1i32;
    let notify = |bus: &Connection| -> Result<u32> {
        let reply = bus.call_method(
            Some(BUS_NAME),
            OBJECT_PATH,
            Some(INTERFACE),
            "Notify",
            &("omnia", replaces, DESKTOP_NAME, &spec.title, &body, &actions, &hints, expire_timeout),
        )?;
        Ok(reply.body().deserialize::<u32>()?)
    };
    // A bus that has gone away (the session's bus restarted) is made again once.
    let bus = bus()?;
    let id = match notify(&bus) {
        Ok(id) => id,
        Err(e) => {
            tracing::debug!("Showing a notification failed ({e:#}); connecting to the bus again");
            forget_bus(&bus);
            notify(&self::bus()?).context("showing the notification")?
        }
    };
    let forgotten = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(spec.group, Shown { id, payload: spec.payload });
    drop(forgotten);
    Ok(())
}

/// Closes the chat's notification, if it's still up (closing one already gone is harmless).
pub fn clear_group(group: &str) {
    let Some(shown) = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).remove(&group.to_owned()) else { return };
    // Shown over this connection, if it's still there; a new one would only be made to close it.
    let Some(bus) = BUS.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
    if let Err(e) = bus.call_method(Some(BUS_NAME), OBJECT_PATH, Some(INTERFACE), "CloseNotification", &(shown.id,)) {
        tracing::debug!("Couldn't close a notification: {e}");
    }
}

/// The bus connection, connecting (and starting its listener) if there's none.
fn bus() -> Result<Connection> {
    let mut slot = BUS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(bus) = slot.as_ref() {
        return Ok(bus.clone());
    }
    let bus = Connection::session().context("connecting to the session bus")?;
    // Subscribed before any notification is shown over it, so no click is missed.
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(INTERFACE)?
        .path(OBJECT_PATH)?
        .build();
    let signals = MessageIterator::for_match_rule(rule, &bus, Some(MAX_QUEUED_SIGNALS)).context("listening for notification clicks")?;
    let listening = bus.clone();
    std::thread::Builder::new()
        .name("omnia-notifications".into())
        .spawn(move || listen(signals, listening))
        .context("starting the notification listener")?;
    *slot = Some(bus.clone());
    Ok(bus)
}

/// Lets go of `bus` (if it's still the one in use), so the next notification connects again.
fn forget_bus(bus: &Connection) {
    let mut slot = BUS.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_some_and(|current| current.unique_name() == bus.unique_name()) {
        *slot = None;
    }
}

/// Acts on every notification's clicks and closings until the connection ends.
fn listen(signals: MessageIterator, bus: Connection) {
    for message in signals {
        let Ok(message) = message else { break };
        let header = message.header();
        let Some(member) = header.member() else { continue };
        let signal = match member.as_str() {
            "ActionInvoked" => message.body().deserialize::<(u32, String)>().ok().map(|(id, key)| Signal::Action { id, key }),
            "NotificationClosed" => message.body().deserialize::<(u32, u32)>().ok().map(|(id, _reason)| Signal::Closed { id }),
            _ => None,
        };
        if let Some(signal) = signal {
            let arguments = handle(&mut SHOWN.lock().unwrap_or_else(|e| e.into_inner()), signal);
            // Outside the lock: the app's handler may clear the chat's notification.
            if let Some(arguments) = arguments {
                dispatch(&arguments, None);
            }
        }
    }
    tracing::debug!("The notification listener's bus connection ended");
    forget_bus(&bus);
}

#[derive(Debug)]
enum Signal {
    Action { id: u32, key: String },
    Closed { id: u32 },
}

/// What the app is handed for a signal about one of omnia's notifications (`dispatch`'s arguments); a closed one is
/// forgotten. Signals about other apps' notifications are ignored.
fn handle(shown: &mut Bounded<String, Shown>, signal: Signal) -> Option<String> {
    match signal {
        Signal::Action { id, key } => {
            let payload = shown.values().find(|s| s.id == id)?.payload.clone();
            let verb = match key.as_str() {
                "default" | "open" => "open",
                "read" => "read",
                "copy" => "copy",
                "save" => "save",
                _ => return None,
            };
            Some(format!("{verb}:{payload}"))
        }
        Signal::Closed { id } => {
            shown.remove_where(|_, s| s.id == id);
            None
        }
    }
}

/// Notification bodies may hold simple markup; a message's text shouldn't become any.
fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(entries: &[(&str, u32, &str)]) -> Bounded<String, Shown> {
        let mut shown = Bounded::new(MAX_SHOWN);
        for (group, id, payload) in entries {
            shown.insert(group.to_string(), Shown { id: *id, payload: payload.to_string() });
        }
        shown
    }

    #[test]
    fn clicks_reach_their_chat() {
        let mut map = shown(&[("!a", 7, "chat-a"), ("!b", 8, "chat-b")]);
        let action = |id, key: &str| Signal::Action { id, key: key.to_owned() };
        assert_eq!(handle(&mut map, action(7, "default")).as_deref(), Some("open:chat-a"));
        assert_eq!(handle(&mut map, action(8, "open")).as_deref(), Some("open:chat-b"));
        assert_eq!(handle(&mut map, action(8, "read")).as_deref(), Some("read:chat-b"));
        assert_eq!(handle(&mut map, action(7, "copy")).as_deref(), Some("copy:chat-a"));
        assert_eq!(handle(&mut map, action(7, "save")).as_deref(), Some("save:chat-a"));
        // Another app's notification, and a button omnia never adds.
        assert_eq!(handle(&mut map, action(99, "default")), None);
        assert_eq!(handle(&mut map, action(7, "inline-reply")), None);
        assert_eq!(map.len(), 2);
    }

    #[test]
    fn a_closed_notification_is_forgotten() {
        let mut map = shown(&[("!a", 7, "chat-a"), ("!b", 8, "chat-b")]);
        assert_eq!(handle(&mut map, Signal::Closed { id: 7 }), None);
        assert!(map.get(&"!a".to_owned()).is_none());
        assert_eq!(handle(&mut map, Signal::Action { id: 7, key: "default".into() }), None);
        // Another app's closing changes nothing.
        handle(&mut map, Signal::Closed { id: 42 });
        assert_eq!(map.get(&"!b".to_owned()).map(|s| s.id), Some(8));
    }

    #[test]
    fn markup_is_escaped() {
        assert_eq!(html_escape("<b>a & b</b>"), "&lt;b&gt;a &amp; b&lt;/b&gt;");
    }
}
