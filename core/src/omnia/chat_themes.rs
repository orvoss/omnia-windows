//! Port of omnia-android's `OmniaChatThemes`: chat themes, like Google Messages': a colour a chat's bubbles, background
//! and buttons are made from, and optionally a photo behind the messages (whose own colour the theme's then is).
//!
//! Stored in account data `chat_themes` as
//! `{"rooms": {"<room id>": {"color": "#RRGGBB", "wallpaper": "mxc://...", "dim": 0.3}}}` (`wallpaper` and `dim` may
//! be missing; `dim` is how much the photo is darkened, 0.0 to 0.6, and only means something with a `wallpaper`). A merged chat's theme is keyed by its main room. The colours themselves are made from
//! `color` by the UI (Material You's `SchemeContent`, `ui/src/lib/chatTheme.ts`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, object, object_at, overlay, non_blank};

/// A chat's theme.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatTheme {
    /// `#RRGGBB`, uppercase.
    pub color: String,
    /// An `mxc://` URL on omnia's homeserver.
    pub wallpaper: Option<String>,
    /// How much the photo is darkened behind the messages, `0.0 < dim <= 0.6`; only with a `wallpaper`.
    #[serde(skip_serializing_if = "Option::is_none", serialize_with = "dim_as_f64")]
    pub dim: Option<f32>,
}

/// `dim` as the number its shortest text is (0.3, not 0.30000001192092896 as `f32` widened to `f64`).
fn dim_as_f64<S: serde::Serializer>(dim: &Option<f32>, serializer: S) -> Result<S::Ok, S::Error> {
    match dim.and_then(|d| d.to_string().parse::<f64>().ok()) {
        Some(d) => serializer.serialize_f64(d),
        None => serializer.serialize_none(),
    }
}

/// The most the photo can be dimmed.
pub const MAX_DIM: f32 = 0.6;

/// A photo's dim as stored: `None` unless it's a finite number above 0, else clamped to at most 0.6 and rounded to
/// two decimals.
pub fn normalize_dim(val: Option<f32>) -> Option<f32> {
    let v = val?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    let dim = (v.clamp(0.0, MAX_DIM) * 100.0).round() / 100.0;
    (dim > 0.0).then_some(dim)
}

/// `#RRGGBB` (the `#` is optional) as `#RRGGBB` in uppercase, or `None` if it isn't six hex digits.
pub fn parse_color(text: &str) -> Option<String> {
    let hex = text.trim().strip_prefix('#').unwrap_or(text.trim());
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", hex.to_ascii_uppercase()))
}

/// The chats' themes, by room.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatThemes {
    pub rooms: BTreeMap<String, ChatTheme>,
}

impl ChatThemes {
    /// Gives the chat a theme of `color` (without a photo, unless `wallpaper` is an `mxc://` URL), or takes its theme
    /// away when `color` is `None` or isn't a colour. `dim` darkens the photo, so it's dropped without one.
    pub fn set(&mut self, room: &str, color: Option<&str>, wallpaper: Option<&str>, dim: Option<f32>) {
        match color.and_then(parse_color) {
            Some(color) => {
                let wallpaper = wallpaper.filter(|w| w.starts_with("mxc://")).map(str::to_owned);
                let dim = wallpaper.as_ref().and_then(|_| normalize_dim(dim));
                self.rooms.insert(room.to_owned(), ChatTheme { color, wallpaper, dim });
            }
            None => {
                self.rooms.remove(room);
            }
        }
    }
}

impl AccountDataType for ChatThemes {
    const EVENT_SUFFIX: &'static str = "chat_themes";

    fn parse(content: &Value) -> Self {
        let rooms = object_at(content, "rooms")
            .into_iter()
            .filter_map(|(room, entry)| {
                let fields = entry.as_object()?;
                let color = non_blank(fields.get("color")).and_then(parse_color)?;
                let wallpaper = non_blank(fields.get("wallpaper")).filter(|w| w.starts_with("mxc://")).map(str::to_owned);
                let dim = wallpaper.as_ref().and_then(|_| normalize_dim(fields.get("dim").and_then(Value::as_f64).map(|d| d as f32)));
                is_room_id(&room).then_some((room, ChatTheme { color, wallpaper, dim }))
            })
            .collect();
        ChatThemes { rooms }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of an entry are kept from the previous entry of the same room.
        let before = object_at(previous, "rooms");
        let rooms = self
            .rooms
            .iter()
            .map(|(room, theme)| {
                let base = before.get(room).map(object).unwrap_or_default();
                // Through the shortest text of the number, so 0.3 stays 0.3 and doesn't become 0.30000001192092896.
                let dim = theme.dim.and_then(|d| d.to_string().parse::<f64>().ok()).map(|d| json!(d));
                let entry = overlay(
                    base,
                    [("color", Some(json!(theme.color))), ("wallpaper", theme.wallpaper.as_ref().map(|w| json!(w))), ("dim", dim)],
                );
                (room.clone(), entry)
            })
            .collect();
        overlay(object(previous), [("rooms", Some(Value::Object(rooms)))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";

    fn themes(entries: &[(&str, &str, Option<&str>)]) -> ChatThemes {
        ChatThemes {
            rooms: entries
                .iter()
                .map(|(r, c, w)| (r.to_string(), ChatTheme { color: c.to_string(), wallpaper: w.map(str::to_owned), dim: None }))
                .collect(),
        }
    }

    #[test]
    fn themes_survive_being_stored() {
        let all = themes(&[(A, "#1A73E8", None), (B, "#123456", Some("mxc://example.com/abc"))]);
        let stored = all.write(&Value::Null);
        assert_eq!(stored["rooms"][A]["color"], "#1A73E8");
        assert!(stored["rooms"][A].get("wallpaper").is_none());
        assert_eq!(ChatThemes::parse(&stored), all);
    }

    #[test]
    fn bad_stored_data_is_ignored() {
        assert!(ChatThemes::parse(&json!("not json")).rooms.is_empty());
        assert!(ChatThemes::parse(&json!({"rooms": 3})).rooms.is_empty());
        let content = json!({"rooms": {
            "not a room": {"color": "#112233"},
            A: {"color": "#112233", "wallpaper": "https://x/y"},
            B: {"color": "blue"},
            "!c:x.y": "no",
        }});
        assert_eq!(ChatThemes::parse(&content), themes(&[(A, "#112233", None)]));
    }

    #[test]
    fn colours_are_six_hex_digits() {
        assert_eq!(parse_color("#1a73e8").as_deref(), Some("#1A73E8"));
        assert_eq!(parse_color("1A73E8").as_deref(), Some("#1A73E8"));
        assert_eq!(parse_color("#1A73E8FF"), None);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("#GGGGGG"), None);
    }

    #[test]
    fn setting_and_resetting() {
        let mut all = ChatThemes::default();
        all.set(A, Some("#d93025"), Some("mxc://x/y"), None);
        assert_eq!(all, themes(&[(A, "#D93025", Some("mxc://x/y"))]));
        all.set(A, Some("#1A73E8"), None, None);
        assert_eq!(all, themes(&[(A, "#1A73E8", None)]));
        all.set(A, Some("nonsense"), None, None);
        assert!(all.rooms.is_empty());
        all.set(B, Some("#112233"), None, None);
        all.set(B, None, None, None);
        assert!(all.rooms.is_empty());
    }

    #[test]
    fn writing_keeps_unknown_keys() {
        let previous = json!({"future": 1, "rooms": {A: {"color": "#112233", "shade": "x"}, B: {"color": "#445566", "shade": "y"}}});
        let mut all = ChatThemes::parse(&previous);
        all.set(A, Some("#AABBCC"), None, None);
        all.rooms.remove(B);
        let written = all.write(&previous);
        assert_eq!(written, json!({"future": 1, "rooms": {A: {"color": "#AABBCC", "shade": "x"}}}));
    }

    const PHOTO: &str = "mxc://example.com/abc";

    #[test]
    fn dim_survives_being_stored() {
        let mut all = ChatThemes::default();
        all.set(A, Some("#1A73E8"), Some(PHOTO), Some(0.3));
        assert_eq!(all.rooms[A].dim, Some(0.3));
        let stored = all.write(&Value::Null);
        assert_eq!(stored["rooms"][A]["dim"], json!(0.3));
        assert_eq!(ChatThemes::parse(&stored), all);
        assert_eq!(serde_json::to_value(&all).unwrap()["rooms"][A]["dim"], json!(0.3));
    }

    #[test]
    fn dim_is_clamped_and_rounded() {
        assert_eq!(normalize_dim(None), None);
        assert_eq!(normalize_dim(Some(0.0)), None);
        assert_eq!(normalize_dim(Some(-0.2)), None);
        assert_eq!(normalize_dim(Some(f32::NAN)), None);
        assert_eq!(normalize_dim(Some(f32::INFINITY)), None);
        assert_eq!(normalize_dim(Some(0.004)), None);
        assert_eq!(normalize_dim(Some(0.9)), Some(0.6));
        assert_eq!(normalize_dim(Some(0.6)), Some(0.6));
        assert_eq!(normalize_dim(Some(0.333)), Some(0.33));
        let mut all = ChatThemes::default();
        all.set(A, Some("#1A73E8"), Some(PHOTO), Some(2.0));
        assert_eq!(all.rooms[A].dim, Some(0.6));
        all.set(A, Some("#1A73E8"), Some(PHOTO), Some(0.0));
        assert_eq!(all.rooms[A].dim, None);
        let parsed = ChatThemes::parse(&json!({"rooms": {A: {"color": "#112233", "wallpaper": PHOTO, "dim": 5}}}));
        assert_eq!(parsed.rooms[A].dim, Some(0.6));
    }

    #[test]
    fn dim_needs_a_photo() {
        let mut all = ChatThemes::default();
        all.set(A, Some("#1A73E8"), None, Some(0.4));
        assert_eq!(all.rooms[A].dim, None);
        assert!(all.write(&Value::Null)["rooms"][A].get("dim").is_none());
        let parsed = ChatThemes::parse(&json!({"rooms": {A: {"color": "#112233", "dim": 0.4}}}));
        assert_eq!(parsed.rooms[A].dim, None);
    }

    #[test]
    fn entries_without_dim_still_parse() {
        let parsed = ChatThemes::parse(&json!({"rooms": {A: {"color": "#112233", "wallpaper": PHOTO}}}));
        assert_eq!(parsed, themes(&[(A, "#112233", Some(PHOTO))]));
        let written = parsed.write(&Value::Null);
        assert!(written["rooms"][A].get("dim").is_none());
    }

    #[test]
    fn writing_keeps_unknown_keys_next_to_dim() {
        let previous = json!({"rooms": {A: {"color": "#112233", "wallpaper": PHOTO, "dim": 0.2, "shade": "x"}}});
        let mut all = ChatThemes::parse(&previous);
        assert_eq!(all.rooms[A].dim, Some(0.2));
        all.set(A, Some("#112233"), Some(PHOTO), Some(0.45));
        assert_eq!(all.write(&previous), json!({"rooms": {A: {"color": "#112233", "wallpaper": PHOTO, "dim": 0.45, "shade": "x"}}}));
        all.set(A, Some("#112233"), None, None);
        assert_eq!(all.write(&previous), json!({"rooms": {A: {"color": "#112233", "shade": "x"}}}));
    }
}
