//! Port of omnia-android's `OmniaKeptMessages` (the store and its codec) and `OmniaMatrixContent`: deleted messages
//! stay readable. Bridged chats can be end-to-end encrypted and the SDK wipes a message when its deletion arrives, so
//! the only copy is the one this device saw: each message from someone else is kept here when the open chat shows
//! it (or, in phase 4, when its notification arrives), and a deleted message is drawn from that copy.
//!
//! Where the phone keeps its own message types as JSON by hand, the copy here is the message's `msgtype` content as
//! ruma writes it (the latest edit, since that's what the chat shows), so every kind it can show round-trips.

use std::path::Path;

use anyhow::{Context, Result};
use matrix_sdk::ruma::events::room::message::MessageType;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::Value;

/// Kept messages are dropped once they're this old.
pub const KEPT_MESSAGES_FOR_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// A kept message.
#[derive(Clone, Debug)]
pub struct KeptMessage {
    pub event_id: String,
    pub room_id: String,
    pub sender: String,
    /// When it was sent (ms).
    pub sent_at: i64,
    pub message: MessageType,
}

/// Ruma's message types don't compare, so two copies are the same when they read the same as events.
impl PartialEq for KeptMessage {
    fn eq(&self, other: &Self) -> bool {
        self.as_event() == other.as_event()
    }
}

impl KeptMessage {
    /// The message as an `m.room.message` event, for View source.
    pub fn as_event(&self) -> Value {
        serde_json::json!({
            "type": "m.room.message",
            "event_id": self.event_id,
            "room_id": self.room_id,
            "sender": self.sender,
            "origin_server_ts": self.sent_at,
            "content": serde_json::to_value(&self.message).unwrap_or(Value::Null),
        })
    }
}

/// A [`MessageType`] as JSON and back. Kinds ruma doesn't know (custom `msgtype`s) aren't kept.
pub fn encode(message: &MessageType) -> Option<String> {
    match message {
        MessageType::Text(_)
        | MessageType::Notice(_)
        | MessageType::Emote(_)
        | MessageType::Image(_)
        | MessageType::Video(_)
        | MessageType::Audio(_)
        | MessageType::File(_)
        | MessageType::Location(_) => serde_json::to_string(message).ok(),
        _ => None,
    }
}

/// Reads a copy written by [`encode`]; `None` for a broken copy.
pub fn decode(content: &str) -> Option<MessageType> {
    serde_json::from_str(content).ok()
}

/// An `m.room.message` event's content as the server sends it (unencrypted), as a [`MessageType`]: for events the
/// SDK doesn't give us, like a deleted message's content read back from the server. `None` for anything that isn't
/// text, a notice, an emote, a photo, video, audio, file or location.
pub fn from_server_content(content: &Value) -> Option<MessageType> {
    content.get("body")?.as_str()?;
    let message = decode(&content.to_string())?;
    encode(&message).map(|_| message)
}

/// The kept messages, in an SQLite table in the app's data folder, so the copies never leave this computer.
pub struct KeptStore {
    db: Connection,
}

impl KeptStore {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context("making the folder for kept messages")?;
        }
        Self::with(Connection::open(path).context("opening the kept messages")?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::with(Connection::open_in_memory()?)
    }

    fn with(db: Connection) -> Result<Self> {
        // Writes are small and frequent (every message the chat shows): WAL keeps them cheap.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS kept (
                event_id TEXT PRIMARY KEY,
                room_id TEXT NOT NULL,
                sender TEXT NOT NULL,
                sent_at INTEGER NOT NULL,
                content TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS kept_sent_at ON kept (sent_at);",
        )?;
        Ok(KeptStore { db })
    }

    /// Keeps `message` (replacing an older version, e.g. before an edit), unless it's too old or can't be kept.
    /// Returns whether it was written.
    pub fn keep(&self, kept: &KeptMessage, now: i64) -> Result<bool> {
        if kept.sent_at < now - KEPT_MESSAGES_FOR_MS {
            return Ok(false);
        }
        let Some(content) = encode(&kept.message) else { return Ok(false) };
        self.db.execute(
            "INSERT OR REPLACE INTO kept (event_id, room_id, sender, sent_at, content) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kept.event_id, kept.room_id, kept.sender, kept.sent_at, content],
        )?;
        Ok(true)
    }

    /// The kept message for `event_id`, if any (and not broken).
    pub fn kept(&self, event_id: &str) -> Result<Option<KeptMessage>> {
        let row = self
            .db
            .query_row(
                "SELECT room_id, sender, sent_at, content FROM kept WHERE event_id = ?1",
                params![event_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)),
            )
            .optional()?;
        Ok(row.and_then(|(room_id, sender, sent_at, content)| {
            decode(&content).map(|message| KeptMessage { event_id: event_id.to_owned(), room_id, sender, sent_at, message })
        }))
    }

    /// Drops copies older than [`KEPT_MESSAGES_FOR_MS`].
    pub fn prune(&self, now: i64) -> Result<usize> {
        Ok(self.db.execute("DELETE FROM kept WHERE sent_at < ?1", params![now - KEPT_MESSAGES_FOR_MS])?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kinds() -> Vec<MessageType> {
        let m = |v: Value| serde_json::from_value::<MessageType>(v).unwrap();
        vec![
            m(json!({"msgtype": "m.text", "body": "Hello \"there\"\nfriend", "format": "org.matrix.custom.html", "formatted_body": "<b>Hello</b>"})),
            m(json!({"msgtype": "m.text", "body": "plain"})),
            m(json!({"msgtype": "m.notice", "body": "notice"})),
            m(json!({"msgtype": "m.emote", "body": "waves"})),
            m(json!({
                "msgtype": "m.image", "body": "Look", "filename": "photo.jpg",
                "file": {"url": "mxc://example.com/abc", "v": "v2", "key": {"kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "k": "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8", "ext": true}, "iv": "BwAAAAAAAAAAAAAAAAAAAA", "hashes": {"sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}},
                "info": {"h": 1920, "w": 1080, "mimetype": "image/jpeg", "size": 300000, "thumbnail_url": "mxc://example.com/thumb", "thumbnail_info": {"h": 90, "w": 160, "mimetype": "image/jpeg", "size": 1200}},
            })),
            m(json!({"msgtype": "m.video", "body": "clip.mp4", "url": "mxc://example.com/v", "info": {"duration": 12000, "h": 720, "w": 1280, "mimetype": "video/mp4", "size": 5000000}})),
            m(json!({
                "msgtype": "m.audio", "body": "voice.ogg", "url": "mxc://example.com/a",
                "info": {"duration": 3000, "size": 4000, "mimetype": "audio/ogg"},
                "org.matrix.msc1767.audio": {"duration": 3000, "waveform": [512, 1024]}, "org.matrix.msc3245.voice": {},
            })),
            m(json!({"msgtype": "m.file", "body": "The doc", "filename": "doc.pdf", "url": "mxc://example.com/f", "format": "org.matrix.custom.html", "formatted_body": "The <i>doc</i>", "info": {"mimetype": "application/pdf", "size": 10}})),
            m(json!({"msgtype": "m.location", "body": "Here", "geo_uri": "geo:1,2"})),
        ]
    }

    #[test]
    fn messages_come_back_as_they_were_kept() {
        for message in kinds() {
            let encoded = encode(&message).unwrap_or_else(|| panic!("{message:?} is kept"));
            let back = decode(&encoded).expect("a copy that reads back");
            assert_eq!(serde_json::to_value(&back).unwrap(), serde_json::to_value(&message).unwrap(), "{encoded}");
        }
    }

    #[test]
    fn unknown_kinds_and_broken_copies_arent_kept() {
        let custom = serde_json::from_value::<MessageType>(json!({"msgtype": "com.example.sparkle", "body": "x"})).unwrap();
        assert!(encode(&custom).is_none());
        assert!(decode("not json").is_none());
        assert!(decode(r#"{"msgtype":"m.image"}"#).is_none());
    }

    fn message(event_id: &str, sent_at: i64, body: &str) -> KeptMessage {
        KeptMessage {
            event_id: event_id.into(),
            room_id: "!r:s".into(),
            sender: "@alice:s".into(),
            sent_at,
            message: serde_json::from_value(json!({"msgtype": "m.text", "body": body})).unwrap(),
        }
    }

    #[test]
    fn a_kept_message_is_found_and_replaced_by_an_edit() {
        let store = KeptStore::in_memory().unwrap();
        let now = 1_000_000_000_000;
        assert!(store.keep(&message("$a", now - 1000, "first"), now).unwrap());
        assert!(store.keep(&message("$a", now - 1000, "edited"), now).unwrap());
        assert_eq!(store.kept("$a").unwrap().unwrap(), message("$a", now - 1000, "edited"));
        assert_eq!(store.kept("$other").unwrap(), None);
    }

    #[test]
    fn old_messages_arent_kept_and_are_pruned() {
        let store = KeptStore::in_memory().unwrap();
        let now = 1_000_000_000_000;
        assert!(!store.keep(&message("$old", now - KEPT_MESSAGES_FOR_MS - 1, "old"), now).unwrap());
        assert!(store.keep(&message("$new", now - 1000, "new"), now).unwrap());
        // It aged while the app ran.
        assert_eq!(store.prune(now + KEPT_MESSAGES_FOR_MS).unwrap(), 1);
        assert_eq!(store.kept("$new").unwrap(), None);
    }

    #[test]
    fn the_servers_content_is_read_as_a_message() {
        let text = from_server_content(&json!({"msgtype": "m.text", "body": "hi", "format": "org.matrix.custom.html", "formatted_body": "<b>hi</b>"}));
        assert!(matches!(text, Some(MessageType::Text(t)) if t.body == "hi" && t.formatted.is_some()));
        let photo = from_server_content(&json!({"msgtype": "m.image", "body": "p.jpg", "url": "mxc://s/p", "info": {"w": 3, "h": 2, "mimetype": "image/png"}}));
        assert!(matches!(photo, Some(MessageType::Image(_))));
        // A redacted event has no body; a photo without a file can't be shown; other kinds aren't kept.
        assert!(from_server_content(&json!({})).is_none());
        assert!(from_server_content(&json!({"msgtype": "m.image", "body": "p.jpg"})).is_none());
        assert!(from_server_content(&json!({"msgtype": "com.example.x", "body": "x"})).is_none());
    }

    #[test]
    fn view_source_shows_an_event() {
        let event = message("$a", 5, "hi").as_event();
        assert_eq!(event["type"], "m.room.message");
        assert_eq!(event["content"]["body"], "hi");
        assert_eq!(event["sender"], "@alice:s");
    }
}
