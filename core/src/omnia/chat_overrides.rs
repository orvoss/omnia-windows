//! Port of omnia-android's `OmniaChatOverrides` and the pure part of `OmniaOverriddenRoom`: chat names and photos
//! that only omnia shows (nothing is sent to the network).
//!
//! Stored in account data `chat_overrides` as `{"rooms": {"<room id>": {"name": "...", "avatar": "mxc://..."}}}`
//! (either field may be missing). A merged chat's override is keyed by its main room.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, object, object_at, overlay, text};

/// A chat's own name and/or photo, shown instead of the real ones in omnia only.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatOverride {
    pub name: Option<String>,
    /// An `mxc://` URL on omnia's homeserver.
    pub avatar: Option<String>,
}

impl ChatOverride {
    /// The name and photo to show for a room whose real ones are `name` and `avatar`.
    pub fn applied_to(&self, name: Option<String>, avatar: Option<String>) -> (Option<String>, Option<String>) {
        (self.name.clone().or(name), self.avatar.clone().or(avatar))
    }
}

/// The overrides, by room.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatOverrides {
    pub rooms: BTreeMap<String, ChatOverride>,
}

impl ChatOverrides {
    /// Sets the chat's name (trimmed), or goes back to the real one when `name` is `None` or blank.
    pub fn set_name(&mut self, room: &str, name: Option<&str>) {
        let name = name.map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned);
        self.with_override(room, |current| ChatOverride { name, ..current });
    }

    /// Sets the chat's photo (an `mxc://` URL), or goes back to the real one when `mxc_url` is `None` or blank.
    pub fn set_avatar(&mut self, room: &str, mxc_url: Option<&str>) {
        let avatar = mxc_url.filter(|u| !u.trim().is_empty()).map(str::to_owned);
        self.with_override(room, |current| ChatOverride { avatar, ..current });
    }

    /// Goes back to the real name and photo.
    pub fn reset(&mut self, room: &str) {
        self.rooms.remove(room);
    }

    /// The chat's own name, if the owner gave it one.
    pub fn name_for(&self, room: &str) -> Option<&str> {
        self.rooms.get(room)?.name.as_deref()
    }

    /// The chat's own photo (an `mxc://` URL), if the owner gave it one.
    pub fn avatar_for(&self, room: &str) -> Option<&str> {
        self.rooms.get(room)?.avatar.as_deref()
    }

    /// `room`'s entry changed by `change`; the entry is removed when it ends up with neither name nor photo.
    pub fn with_override(&mut self, room: &str, change: impl FnOnce(ChatOverride) -> ChatOverride) {
        let changed = change(self.rooms.get(room).cloned().unwrap_or_default());
        if changed.name.is_none() && changed.avatar.is_none() {
            self.rooms.remove(room);
        } else {
            self.rooms.insert(room.to_owned(), changed);
        }
    }
}

impl AccountDataType for ChatOverrides {
    const EVENT_SUFFIX: &'static str = "chat_overrides";

    fn parse(content: &Value) -> Self {
        let rooms = object_at(content, "rooms")
            .into_iter()
            .filter_map(|(room, entry)| {
                let fields = entry.as_object()?;
                // A blank value counts as missing.
                let field = |key| text(fields.get(key)).filter(|v| !v.trim().is_empty());
                let over = ChatOverride { name: field("name"), avatar: field("avatar") };
                (is_room_id(&room) && (over.name.is_some() || over.avatar.is_some())).then_some((room, over))
            })
            .collect();
        ChatOverrides { rooms }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of an entry are kept from the previous entry of the same room.
        let before = object_at(previous, "rooms");
        let rooms = self
            .rooms
            .iter()
            .map(|(room, over)| {
                let base = before.get(room).map(object).unwrap_or_default();
                let entry = overlay(
                    base,
                    [("name", over.name.as_ref().map(|n| json!(n))), ("avatar", over.avatar.as_ref().map(|a| json!(a)))],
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

    fn over(name: Option<&str>, avatar: Option<&str>) -> ChatOverride {
        ChatOverride { name: name.map(str::to_owned), avatar: avatar.map(str::to_owned) }
    }

    fn overrides(entries: &[(&str, ChatOverride)]) -> ChatOverrides {
        ChatOverrides { rooms: entries.iter().map(|(r, o)| (r.to_string(), o.clone())).collect() }
    }

    #[test]
    fn overrides_survive_being_stored() {
        let all = overrides(&[(A, over(Some("Mum"), Some("mxc://example.com/abc"))), (B, over(Some("Work"), None))]);
        assert_eq!(ChatOverrides::parse(&all.write(&Value::Null)), all);
    }

    #[test]
    fn a_photo_alone_survives_being_stored() {
        let all = overrides(&[(A, over(None, Some("mxc://example.com/abc")))]);
        assert_eq!(ChatOverrides::parse(&all.write(&Value::Null)), all);
    }

    #[test]
    fn bad_stored_data_is_ignored() {
        assert!(ChatOverrides::parse(&json!("not json")).rooms.is_empty());
        assert!(ChatOverrides::parse(&json!({"rooms": 3})).rooms.is_empty());
        let content = json!({"rooms": {
            "not a room": {"name": "x"},
            A: {"name": "Mum", "avatar": 5},
            B: {},
            "!c:x.y": "no",
        }});
        assert_eq!(ChatOverrides::parse(&content), overrides(&[(A, over(Some("Mum"), Some("5")))]));
    }

    #[test]
    fn an_entry_is_removed_when_both_name_and_photo_are_cleared() {
        let mut all = overrides(&[(A, over(Some("Mum"), Some("mxc://x/y")))]);
        all.with_override(A, |o| ChatOverride { name: None, ..o });
        assert_eq!(all, overrides(&[(A, over(None, Some("mxc://x/y")))]));
        all.with_override(A, |o| ChatOverride { avatar: None, ..o });
        assert!(all.rooms.is_empty());
    }

    #[test]
    fn a_name_can_be_set_on_a_chat_with_no_entry() {
        let mut all = ChatOverrides::default();
        all.with_override(B, |o| ChatOverride { name: Some("Work".into()), ..o });
        assert_eq!(all, overrides(&[(B, over(Some("Work"), None))]));
    }

    #[test]
    fn setting_a_blank_name_or_photo_goes_back_to_the_real_one() {
        let mut all = ChatOverrides::default();
        all.set_name(A, Some("  Mum "));
        all.set_avatar(A, Some("mxc://x/y"));
        assert_eq!((all.name_for(A), all.avatar_for(A)), (Some("Mum"), Some("mxc://x/y")));
        all.set_name(A, Some("   "));
        all.set_avatar(A, None);
        assert!(all.rooms.is_empty());
        all.set_name(B, Some("x"));
        all.reset(B);
        assert!(all.rooms.is_empty());
    }

    #[test]
    fn an_override_replaces_only_what_it_has() {
        let (name, avatar) = over(Some("Mum"), None).applied_to(Some("Real".into()), Some("mxc://real".into()));
        assert_eq!((name.as_deref(), avatar.as_deref()), (Some("Mum"), Some("mxc://real")));
    }

    #[test]
    fn a_malformed_event_reads_as_empty() {
        for content in [json!(null), json!([1]), json!({"rooms": [A]})] {
            assert_eq!(ChatOverrides::parse(&content), ChatOverrides::default());
        }
    }

    #[test]
    fn writing_keeps_unknown_keys_on_the_top_level_and_on_room_entries() {
        let previous = json!({"future": 1, "rooms": {
            A: {"name": "Mum", "avatar": "mxc://x/y", "colour": "red"},
            B: {"name": "Gone", "colour": "blue"},
        }});
        let mut all = ChatOverrides::parse(&previous);
        all.set_name(A, Some("Mom"));
        all.set_avatar(A, None);
        all.reset(B);
        assert_eq!(all.write(&previous), json!({"future": 1, "rooms": {A: {"name": "Mom", "colour": "red"}}}));
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let parsed = ChatOverrides::parse(&json!({"rooms": {"!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940": {"name": "Mum"}}}));
        assert_eq!(parsed, overrides(&[("!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", over(Some("Mum"), None))]));
    }
}
