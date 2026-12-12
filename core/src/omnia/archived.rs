//! Port of omnia-android's `OmniaArchive`: archived chats, like Beeper's.
//!
//! Matrix has no archive, so omnia keeps one in account data `archived` as `{"rooms": {"<room id>": <archived at,
//! ms>}}`. A chat stays out of the inbox until a message newer than when it was archived arrives.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::account_data::{AccountDataType, is_room_id, long, object, object_at, overlay};

/// When each archived chat was archived (ms), by room.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Archived {
    pub rooms: BTreeMap<String, i64>,
}

impl Archived {
    /// Archives the chat `room` as of `now`, or brings it back.
    pub fn set_archived(&mut self, room: &str, archived: bool, now: i64) {
        if archived {
            self.rooms.insert(room.to_owned(), now);
        } else {
            self.rooms.remove(room);
        }
    }

    /// Whether the chat `room`, whose latest message is from `latest_event_timestamp`, is kept out of the inbox.
    pub fn hides(&self, room: &str, latest_event_timestamp: Option<i64>) -> bool {
        is_hidden(self.rooms.get(room).copied(), latest_event_timestamp)
    }
}

/// Whether a chat archived at `archived_at` is still hidden, given its latest message's time: it is until a newer
/// message arrives, and while the latest message is unknown.
pub fn is_hidden(archived_at: Option<i64>, latest_event_timestamp: Option<i64>) -> bool {
    archived_at.is_some_and(|at| latest_event_timestamp.is_none_or(|latest| latest <= at))
}

impl AccountDataType for Archived {
    const EVENT_SUFFIX: &'static str = "archived";

    fn parse(content: &Value) -> Self {
        let rooms = object_at(content, "rooms")
            .into_iter()
            .filter_map(|(room, at)| if is_room_id(&room) { long(Some(&at)).map(|at| (room, at)) } else { None })
            .collect();
        Archived { rooms }
    }

    fn write(&self, previous: &Value) -> Value {
        let rooms: Map<String, Value> = self.rooms.iter().map(|(room, at)| (room.clone(), json!(at))).collect();
        overlay(object(previous), [("rooms", Some(Value::Object(rooms)))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "!a:b.c";

    #[test]
    fn archived_chats_stay_hidden_until_a_newer_message_arrives() {
        assert!(!is_hidden(None, Some(5)));
        assert!(is_hidden(Some(10), Some(5)));
        assert!(is_hidden(Some(10), None));
        assert!(!is_hidden(Some(10), Some(11)));
    }

    #[test]
    fn account_data_round_trips_and_bad_entries_are_skipped() {
        let archived = Archived { rooms: [(A.to_owned(), 42)].into() };
        assert_eq!(Archived::parse(&archived.write(&Value::Null)), archived);
        let parsed = Archived::parse(&json!({"rooms": {"not a room id": 1, "!a:b.c": "x", "!d:e.f": 7}}));
        assert_eq!(parsed.rooms, BTreeMap::from([("!d:e.f".to_owned(), 7)]));
        assert_eq!(Archived::parse(&json!("not json")), Archived::default());
    }

    #[test]
    fn archiving_updates_the_map() {
        let mut archived = Archived::parse(&json!({"rooms": {"!old:e.f": 1}}));
        assert_eq!(archived.rooms, BTreeMap::from([("!old:e.f".to_owned(), 1)]));
        archived.set_archived(A, true, 99);
        assert_eq!(archived.rooms.get(A), Some(&99));
        archived.set_archived("!old:e.f", false, 100);
        assert_eq!(archived.rooms.keys().collect::<Vec<_>>(), vec![A]);
    }

    #[test]
    fn a_chat_is_hidden_by_its_entry_and_its_latest_message() {
        let archived = Archived { rooms: [(A.to_owned(), 10)].into() };
        assert!(archived.hides(A, Some(10)));
        assert!(!archived.hides(A, Some(11)));
        assert!(!archived.hides("!other:b.c", None));
    }

    #[test]
    fn a_malformed_event_reads_as_empty() {
        for content in [json!(null), json!(3), json!([1]), json!({"rooms": 3}), json!({"rooms": [1]})] {
            assert_eq!(Archived::parse(&content), Archived::default());
        }
    }

    #[test]
    fn writing_keeps_unknown_keys_and_drops_removed_rooms() {
        let previous = json!({"rooms": {A: 1, "!gone:b.c": 2}, "future": {"x": 1}});
        let mut archived = Archived::parse(&previous);
        archived.set_archived("!gone:b.c", false, 3);
        assert_eq!(archived.write(&previous), json!({"rooms": {A: 1}, "future": {"x": 1}}));
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let content = json!({"rooms": {"!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940": 5}});
        assert_eq!(Archived::parse(&content).rooms.get("!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"), Some(&5));
    }
}
