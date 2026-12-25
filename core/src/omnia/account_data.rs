//! omnia's synced settings: global account data `<namespace>.*`, specified in omnia-server's
//! `docs/ACCOUNT_DATA.md`.
//!
//! Each type is a plain value implementing [`AccountDataType`]: lenient parsing (a malformed event reads as empty, a
//! malformed entry is skipped) and writing over the last content read, so **keys this version doesn't know are
//! kept**. The Matrix side (`matrix::account_data`) does the reading, writing, settle time and live sync.

use serde_json::{Map, Value};

/// The active account-data prefix (`<namespace>.`).
pub fn prefix() -> String {
    format!("{}.", crate::config::namespace())
}

/// Full Matrix event type for an omnia account-data suffix (e.g. `"hidden"` -> `"<namespace>.hidden"`).
pub fn event_type(suffix: &str) -> String {
    format!("{}.{suffix}", crate::config::namespace())
}

/// For this long after writing a type, incoming copies of it are ignored, so a stale sync can't undo the write.
pub const WRITE_SETTLE_MS: i64 = 60_000;

/// One `<namespace>.*` account-data type.
pub trait AccountDataType: Clone + Default + PartialEq + serde::Serialize + Send + Sync + 'static {
    /// The event type suffix (`<name>` in `<namespace>.<name>`).
    const EVENT_SUFFIX: &'static str;
    /// Whether the UI is sent the value when it changes.
    const SENT_TO_UI: bool = true;

    /// The full event type, `<namespace>.<name>`.
    fn event_type() -> String {
        event_type(Self::EVENT_SUFFIX)
    }

    /// Reads the event's content. Never fails: anything malformed reads as empty or is skipped.
    fn parse(content: &Value) -> Self;

    /// The content to write: `self` over `previous` (the content last read, or `Value::Null`), keeping every key of
    /// `previous` that this type doesn't know, at the top level and inside entries that are objects.
    fn write(&self, previous: &Value) -> Value;
}

/// `previous` as an object, or an empty one.
pub fn object(previous: &Value) -> Map<String, Value> {
    previous.as_object().cloned().unwrap_or_default()
}

/// `previous[key]` as an object, or an empty one.
pub fn object_at(previous: &Value, key: &str) -> Map<String, Value> {
    previous.get(key).map(object).unwrap_or_default()
}

/// Writes `known` over `base`: each key of `known` replaces `base`'s, and `None` removes it. The other keys of
/// `base` are kept.
pub fn overlay(mut base: Map<String, Value>, known: impl IntoIterator<Item = (&'static str, Option<Value>)>) -> Value {
    for (key, value) in known {
        match value {
            Some(value) => base.insert(key.to_owned(), value),
            None => base.remove(key),
        };
    }
    Value::Object(base)
}

/// A string, or `None` for anything else.
pub fn string(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str)
}

/// A string that isn't blank, or `None`.
pub fn non_blank(value: Option<&Value>) -> Option<&str> {
    string(value).filter(|s| !s.trim().is_empty())
}

/// A whole number (milliseconds, counts), read like Kotlin's `jsonPrimitive.longOrNull`: an integer, or a string
/// holding one. `5.0` is not a whole number there either.
pub fn long(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// A string, number or boolean as its text, like Kotlin's `jsonPrimitive.contentOrNull`; `None` for null, arrays and
/// objects (which Kotlin throws on, and the callers treat as missing).
pub fn text(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// A boolean, like Kotlin's `jsonPrimitive.booleanOrNull`: a boolean, or the string `"true"` or `"false"`.
pub fn boolean(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

/// The strings of an array, skipping anything else; empty if it isn't an array.
pub fn strings(value: Option<&Value>) -> Vec<&str> {
    value.and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default()
}

/// Whether `id` looks like a Matrix room ID: `!opaque:server`, or just `!opaque` (room version 12 and later drop
/// the server). Entries that fail it are skipped as malformed.
pub fn is_room_id(id: &str) -> bool {
    let opaque = id.strip_prefix('!').map(|rest| rest.split_once(':').map_or(rest, |(local, server)| {
        if server.is_empty() { "" } else { local }
    }));
    opaque.is_some_and(|o| !o.is_empty()) && !id.contains(char::is_whitespace)
}

/// The `<name>` of an omnia event type, if it is one.
pub fn short_name(event_type: &str) -> Option<&str> {
    let ns = crate::config::namespace();
    event_type
        .strip_prefix(ns.as_str())
        .and_then(|rest| rest.strip_prefix('.'))
        .filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn overlay_keeps_unknown_keys_and_removes_none() {
        let previous = json!({"rooms": [1], "future": {"x": 1}, "pinned": true});
        let written = overlay(object(&previous), [("rooms", Some(json!([2]))), ("pinned", None)]);
        assert_eq!(written, json!({"rooms": [2], "future": {"x": 1}}));
    }

    #[test]
    fn overlay_over_nothing_is_just_the_known_keys() {
        assert_eq!(overlay(object(&Value::Null), [("a", Some(json!(1)))]), json!({"a": 1}));
        assert_eq!(overlay(object(&json!("garbage")), [("a", Some(json!(1)))]), json!({"a": 1}));
    }

    #[test]
    fn lenient_readers() {
        assert_eq!(long(Some(&json!(5))), Some(5));
        assert_eq!(long(Some(&json!(5.0))), None);
        assert_eq!(long(Some(&json!("5"))), Some(5));
        assert_eq!(long(Some(&json!(true))), None);
        assert_eq!(strings(Some(&json!(["a", 1, "b", null]))), vec!["a", "b"]);
        assert!(strings(Some(&json!({"a": 1}))).is_empty());
        assert_eq!(non_blank(Some(&json!("  "))), None);
    }

    #[test]
    fn room_ids() {
        assert!(is_room_id("!abc:example.com"));
        assert!(is_room_id("!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"), "room version 12");
        assert!(!is_room_id("abc:example.com"));
        assert!(!is_room_id("!"));
        assert!(!is_room_id("!abc:"));
        assert!(!is_room_id("!a b:x"));
    }

    #[test]
    fn short_names() {
        let p = prefix();
        assert_eq!(short_name(&format!("{p}hidden")), Some("hidden"));
        assert_eq!(short_name("m.direct"), None);
        assert_eq!(short_name(&p), None);
    }
}
