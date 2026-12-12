//! Port of omnia-android's `OmniaChatFeatures`: what a bridged chat's network supports.
//!
//! The features come from account data `app.omnia.room_features`, written by the server's status
//! service (omnia-server `scripts/omnia-status.py`) as copies of the bridges' `com.beeper.room_features` state, which
//! Element's sync doesn't fetch:
//! `{"features": {"<id>": <room_features content>}, "rooms": {"<room>": "<id>"}}`.
//!
//! Support levels are mautrix's: -2 rejected, -1 dropped, 0 unsupported (may fall back, e.g. a reply sent as a
//! quote), 1 partial, 2 full; a feature the bridge doesn't list is 0.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::account_data::{self, AccountDataType};

const REJECTED: i32 = -2;
const UNSUPPORTED_WITH_FALLBACK: i32 = 0;
const PARTIAL: i32 = 1;

/// What a bridged chat's network supports.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatFeatures {
    pub edit: i32,
    /// **Seconds** after sending that a message can still be edited, if limited.
    pub edit_max_age: Option<i64>,
    pub delete: i32,
    /// **Seconds** after sending that a message can still be deleted, if limited.
    pub delete_max_age: Option<i64>,
    pub reaction: i32,
    /// The only reactions the network takes, if it limits them.
    pub allowed_reactions: Option<Vec<String>>,
    pub reply: i32,
    pub thread: i32,
    pub poll: i32,
    /// `location_message`.
    pub location: i32,
    pub max_text_length: Option<i32>,
    /// What the network takes per file message type (`m.image`, `m.video`, `m.audio`, `m.file`); `None` if the
    /// bridge doesn't say, which means no file limits.
    pub files: Option<HashMap<String, FileFeatures>>,
    /// For a Google Messages chat, whether it goes over RCS or SMS/MMS (from the feature set's id); else `None`.
    pub texting_protocol: Option<TextingProtocol>,
}

/// How a Google Messages chat's messages go: RCS (chat features) or SMS/MMS (plain texts).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TextingProtocol {
    Rcs,
    Sms,
}

/// The Google Messages bridge's feature set ids, e.g. `fi.mau.gmessages.capabilities.2026_10_01.rcs+dm`.
const GMESSAGES_FEATURES_PREFIX: &str = "fi.mau.gmessages.capabilities.";

/// omnia-android's `OmniaChatFeatures.textingProtocol`: the id's last dotted part, up to its first `+`.
fn texting_protocol(id: Option<&str>) -> Option<TextingProtocol> {
    let id = id?.strip_prefix(GMESSAGES_FEATURES_PREFIX)?;
    let last = id.rsplit('.').next()?;
    match last.split('+').next()? {
        "rcs" => Some(TextingProtocol::Rcs),
        "sms" => Some(TextingProtocol::Sms),
        _ => None,
    }
}

/// What a network takes for one file message type: mautrix's `FileFeatures`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileFeatures {
    /// Support level per MIME type; keys can also be a whole kind (`image/*`) or any type (`*/*`).
    pub mime_types: HashMap<String, i32>,
    /// A type listed without `caption` doesn't support captions but may fall back (level 0).
    pub caption: i32,
    /// Bytes.
    pub max_size: Option<i64>,
}

/// Why a network won't take a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "problem", rename_all = "camelCase")]
pub enum FileProblem {
    UnsupportedType,
    #[serde(rename_all = "camelCase")]
    TooLarge { max_size: i64 },
}

impl ChatFeatures {
    /// Whether a caption on a `msg_type` file would be lost (e.g. Instagram), so it has to go as its own message.
    pub fn drops_caption(&self, msg_type: &str) -> bool {
        self.files.as_ref().and_then(|f| f.get(msg_type)).map_or(0, |f| f.caption) < 0
    }

    /// Why the bridge would refuse a `msg_type` file of `mime_type` and `size` bytes, or `None` if it would go
    /// through. Like mautrix's bridgev2 check: a message type the bridge doesn't list is refused, as is a MIME type
    /// it rejects.
    pub fn file_problem(&self, msg_type: &str, mime_type: Option<&str>, size: Option<i64>) -> Option<FileProblem> {
        let files = self.files.as_ref()?;
        let Some(feature) = files.get(msg_type) else { return Some(FileProblem::UnsupportedType) };
        if let (Some(max), Some(size)) = (feature.max_size, size)
            && size > max
        {
            return Some(FileProblem::TooLarge { max_size: max });
        }
        if let Some(mime) = mime_type.filter(|m| !m.is_empty())
            && feature.mime_support(mime) <= REJECTED
        {
            return Some(FileProblem::UnsupportedType);
        }
        None
    }

    /// `now` and `sent_at` are Unix ms.
    pub fn can_edit(&self, sent_at: i64, now: i64) -> bool {
        self.edit >= PARTIAL && within_age(self.edit_max_age, sent_at, now)
    }

    pub fn can_delete(&self, sent_at: i64, now: i64) -> bool {
        self.delete >= PARTIAL && within_age(self.delete_max_age, sent_at, now)
    }

    pub fn can_react(&self) -> bool {
        self.reaction >= PARTIAL
    }

    /// Replying works as long as the bridge doesn't drop it: unsupported networks get the reply as a quote.
    pub fn can_reply(&self) -> bool {
        self.reply >= UNSUPPORTED_WITH_FALLBACK
    }

    pub fn can_thread(&self) -> bool {
        self.thread >= PARTIAL
    }

    pub fn can_poll(&self) -> bool {
        self.poll >= PARTIAL
    }

    pub fn can_share_location(&self) -> bool {
        self.location >= PARTIAL
    }

    /// Reads one feature set (mautrix's room features). Every field is optional.
    pub fn parse(content: &serde_json::Map<String, Value>) -> Self {
        let int = |key: &str| int(content.get(key));
        let long = |key: &str| account_data::long(content.get(key));
        ChatFeatures {
            edit: int("edit").unwrap_or(0),
            edit_max_age: long("edit_max_age"),
            delete: int("delete").unwrap_or(0),
            delete_max_age: long("delete_max_age"),
            reaction: int("reaction").unwrap_or(0),
            allowed_reactions: allowed_reactions(content.get("allowed_reactions")),
            reply: int("reply").unwrap_or(0),
            thread: int("thread").unwrap_or(0),
            poll: int("poll").unwrap_or(0),
            location: int("location_message").unwrap_or(0),
            max_text_length: int("max_text_length").filter(|n| *n > 0),
            files: content.get("file").and_then(Value::as_object).map(|files| {
                files
                    .iter()
                    .filter_map(|(kind, value)| Some((kind.clone(), FileFeatures::parse(value.as_object()?))))
                    .collect()
            }),
            texting_protocol: texting_protocol(content.get("id").and_then(Value::as_str)),
        }
    }
}

impl FileFeatures {
    /// mautrix's `GetMimeSupport`: the exact type, then without parameters, then its whole kind, then any type; else
    /// rejected.
    pub fn mime_support(&self, mime_type: &str) -> i32 {
        let plain = mime_type.split(';').next().unwrap_or(mime_type).trim().to_lowercase();
        self.mime_types
            .get(mime_type)
            .or_else(|| self.mime_types.get(&plain))
            .or_else(|| {
                // Kotlin: `substringBefore('/', "")`, so no "/" gives no kind.
                let kind = plain.split_once('/').map_or("", |(kind, _)| kind);
                (!kind.is_empty()).then(|| self.mime_types.get(&format!("{kind}/*"))).flatten()
            })
            .or_else(|| self.mime_types.get("*/*"))
            .copied()
            .unwrap_or(REJECTED)
    }

    pub fn parse(content: &serde_json::Map<String, Value>) -> Self {
        FileFeatures {
            mime_types: content
                .get("mime_types")
                .and_then(Value::as_object)
                .map(|types| types.iter().filter_map(|(t, level)| Some((t.clone(), int(Some(level))?))).collect())
                .unwrap_or_default(),
            caption: int(content.get("caption")).unwrap_or(0),
            max_size: account_data::long(content.get("max_size")).filter(|n| *n > 0),
        }
    }
}

fn within_age(max_age_seconds: Option<i64>, sent_at: i64, now: i64) -> bool {
    max_age_seconds.is_none_or(|seconds| now - sent_at <= seconds.saturating_mul(1000))
}

/// Kotlin's `intOrNull`: a whole number that fits an `Int`, or a string holding one.
fn int(value: Option<&Value>) -> Option<i32> {
    i32::try_from(account_data::long(value)?).ok()
}

/// Kotlin: the primitives of the array as text, nulls skipped; an element that is an array or object makes the whole
/// list unreadable. An empty list means any reaction is allowed.
fn allowed_reactions(value: Option<&Value>) -> Option<Vec<String>> {
    let mut out = Vec::new();
    for item in value?.as_array()? {
        match item {
            Value::Null => {}
            Value::String(s) => out.push(s.clone()),
            Value::Number(_) | Value::Bool(_) => out.push(item.to_string()),
            Value::Array(_) | Value::Object(_) => return None,
        }
    }
    (!out.is_empty()).then_some(out)
}

/// What each chat supports, by room ID. A room that isn't in it has no known limits.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomFeatures(pub HashMap<String, ChatFeatures>);

impl RoomFeatures {
    pub fn get(&self, room_id: &str) -> Option<&ChatFeatures> {
        self.0.get(room_id)
    }
}

impl AccountDataType for RoomFeatures {
    const EVENT_SUFFIX: &'static str = "room_features";

    /// A malformed event is empty; a feature set that isn't an object, or a room with a bad ID or an unknown set, is
    /// skipped. The keys of `features` are only labels that can change on every rewrite.
    fn parse(content: &Value) -> Self {
        let features: HashMap<&str, ChatFeatures> = content
            .get("features")
            .and_then(Value::as_object)
            .map(|f| f.iter().filter_map(|(id, v)| Some((id.as_str(), ChatFeatures::parse(v.as_object()?)))).collect())
            .unwrap_or_default();
        let Some(rooms) = content.get("rooms").and_then(Value::as_object) else { return Self::default() };
        RoomFeatures(
            rooms
                .iter()
                .filter(|(room_id, _)| account_data::is_room_id(room_id))
                .filter_map(|(room_id, id)| {
                    // Kotlin's `contentOrNull` reads a number as its text too.
                    let id = match id {
                        Value::String(s) => s.clone(),
                        Value::Number(n) => n.to_string(),
                        Value::Bool(b) => b.to_string(),
                        _ => return None,
                    };
                    Some((room_id.clone(), features.get(id.as_str())?.clone()))
                })
                .collect(),
        )
    }

    /// Clients never write the room features: the server does. Whatever was there stays.
    fn write(&self, previous: &Value) -> Value {
        previous.clone()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const INSTAGRAM: &str = "!ig:example.com";
    const SMS: &str = "!sms:example.com";

    fn content() -> Value {
        json!({"features": {
            "0": {"id": "instagram", "edit": 2, "edit_max_age": 900, "delete": 2, "reaction": 1, "allowed_reactions": ["❤️"],
                  "reply": 2, "poll": -2, "location_message": -1, "max_text_length": 1000,
                  "file": {"m.image": {"mime_types": {"image/jpeg": 2}, "caption": -1}, "m.video": {"mime_types": {}},
                           "m.file": {"mime_types": {"*/*": 1, "application/x-msdownload": -2}, "max_size": 1000},
                           "m.audio": {"mime_types": {"audio/*": 2}}}},
            "1": {"id": "gmessages-sms", "reply": 0, "delete": -1}
         },
         "rooms": {"!ig:example.com": "0", "!sms:example.com": "1", "!other:example.com": "9", "bad": "0"}})
    }

    fn rooms() -> RoomFeatures {
        RoomFeatures::parse(&content())
    }

    #[test]
    fn each_room_gets_its_feature_set() {
        let rooms = rooms();
        let mut keys: Vec<&str> = rooms.0.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, [INSTAGRAM, SMS]);
        let instagram = rooms.get(INSTAGRAM).unwrap();
        assert_eq!(instagram.allowed_reactions, Some(vec!["❤️".to_owned()]));
        assert_eq!(instagram.max_text_length, Some(1000));
        assert!(!instagram.can_poll());
        assert!(!instagram.can_share_location());
        assert!(instagram.can_react());
    }

    #[test]
    fn edits_and_unsend_respect_the_networks_support_and_time_limit() {
        let rooms = rooms();
        let instagram = rooms.get(INSTAGRAM).unwrap();
        assert!(instagram.can_edit(0, 899_000));
        assert!(!instagram.can_edit(0, 901_000));
        assert!(instagram.can_delete(0, 10_000_000));
        let sms = rooms.get(SMS).unwrap();
        assert!(!sms.can_edit(0, 0));
        assert!(!sms.can_delete(0, 0));
        assert!(!sms.can_react());
        assert!(sms.can_reply());
        assert!(!sms.can_thread());
    }

    #[test]
    fn a_caption_the_network_drops_is_known_per_file_type() {
        let rooms = rooms();
        let instagram = rooms.get(INSTAGRAM).unwrap();
        assert!(instagram.drops_caption("m.image"));
        assert!(!instagram.drops_caption("m.video"));
        assert!(!instagram.drops_caption("m.file"));
    }

    #[test]
    fn files_the_network_refuses_are_known_before_sending() {
        let rooms = rooms();
        let instagram = rooms.get(INSTAGRAM).unwrap();
        assert_eq!(instagram.file_problem("m.image", Some("image/jpeg"), Some(5000)), None);
        assert_eq!(instagram.file_problem("m.image", Some("image/png"), Some(5000)), Some(FileProblem::UnsupportedType));
        assert_eq!(instagram.file_problem("m.video", Some("video/mp4"), Some(5000)), Some(FileProblem::UnsupportedType));
        assert_eq!(instagram.file_problem("m.audio", Some("audio/ogg; codecs=opus"), None), None);
        assert_eq!(instagram.file_problem("m.file", Some("application/pdf"), Some(999)), None);
        assert_eq!(instagram.file_problem("m.file", Some("application/pdf"), Some(1001)), Some(FileProblem::TooLarge { max_size: 1000 }));
        assert_eq!(instagram.file_problem("m.file", Some("application/x-msdownload"), Some(10)), Some(FileProblem::UnsupportedType));
        assert_eq!(instagram.file_problem("m.file", None, None), None);
        // A network that doesn't list files has no file limits.
        assert_eq!(rooms.get(SMS).unwrap().file_problem("m.video", Some("video/mp4"), Some(i64::MAX)), None);
    }

    #[test]
    fn bad_data_gives_no_limits() {
        assert!(RoomFeatures::parse(&json!("not json")).0.is_empty());
        for bad in [json!(null), json!([1]), json!({}), json!({"features": [], "rooms": 5}), json!({"features": {"0": {}}})] {
            assert!(RoomFeatures::parse(&bad).0.is_empty(), "{bad}");
        }
    }

    #[test]
    fn malformed_entries_are_skipped_and_bad_fields_read_as_missing() {
        let rooms = RoomFeatures::parse(&json!({
            "features": {"a": "x", "b": {"edit": "2", "delete": 2.5, "reaction": 99999999999_i64, "max_text_length": 0,
                                         "allowed_reactions": [], "file": {"m.image": 5, "m.file": {"max_size": -1, "mime_types": {"a/b": null, "c/d": 1}}}},
                         "c": {"allowed_reactions": [["x"]], "file": "nope"}},
            "rooms": {"!a:s": "a", "!b:s": "b", "!c:s": "c", "!d:s": null}}));
        assert_eq!(rooms.0.len(), 2);
        let b = rooms.get("!b:s").unwrap();
        assert_eq!((b.edit, b.delete, b.reaction, b.max_text_length), (2, 0, 0, None));
        assert_eq!(b.allowed_reactions, None);
        let files = b.files.as_ref().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files["m.file"].max_size, None);
        assert_eq!(files["m.file"].mime_types, HashMap::from([("c/d".to_owned(), 1)]));
        let c = rooms.get("!c:s").unwrap();
        assert_eq!((c.allowed_reactions.clone(), c.files.clone()), (None, None));
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_kept() {
        let rooms = RoomFeatures::parse(&json!({"features": {"0": {"edit": 2}}, "rooms": {"!9HckExl6TB-EudkH": "0"}}));
        assert!(rooms.get("!9HckExl6TB-EudkH").is_some());
    }

    #[test]
    fn mime_support_falls_back_from_exact_to_kind_to_any() {
        let files = FileFeatures { mime_types: HashMap::from([("image/*".to_owned(), 1), ("video/mp4".to_owned(), 2)]), ..Default::default() };
        assert_eq!(files.mime_support("video/mp4; codecs=avc1"), 2);
        assert_eq!(files.mime_support("Image/PNG"), 1);
        assert_eq!(files.mime_support("audio/ogg"), REJECTED);
        assert_eq!(files.mime_support("weird"), REJECTED);
    }

    #[test]
    fn the_room_features_are_never_written_by_clients() {
        let previous = content();
        assert_eq!(RoomFeatures::default().write(&previous), previous);
    }

    #[test]
    fn a_google_messages_chat_says_whether_it_is_rcs_or_sms() {
        let protocol_of = |id: &str| ChatFeatures::parse(json!({"id": id}).as_object().unwrap()).texting_protocol;
        assert_eq!(protocol_of("fi.mau.gmessages.capabilities.2026_10_01.rcs+ffmpeg+dm"), Some(TextingProtocol::Rcs));
        assert_eq!(protocol_of("fi.mau.gmessages.capabilities.2026_10_01.rcs"), Some(TextingProtocol::Rcs));
        assert_eq!(protocol_of("fi.mau.gmessages.capabilities.2026_10_01.sms+dm"), Some(TextingProtocol::Sms));
        assert_eq!(protocol_of("fi.mau.whatsapp.capabilities.2026_10_01.dm"), None);
        assert_eq!(ChatFeatures::default().texting_protocol, None);
    }
}
