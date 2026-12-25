//! Port of omnia-android's `OmniaRoomIndex` parsing: account data `app.omnia.rooms`.
//!
//! Written by omnia's server (omnia-server `scripts/omnia-status.py`) from the bridges' `m.bridge` state and every
//! message's type, sender and time, so the chat list needn't guess a chat's network from its members, or page back
//! through a timeline to find the latest message.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::account_data::{self, AccountDataType};
use super::network::Network;

/// What the server knows about a chat.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomFacts {
    /// The chat's bridge (`n`); `None` for a plain Matrix room, or a bridge this version doesn't know.
    pub network: Option<Network>,
    /// When its latest real message was sent (`t`, ms); `None` if it has none.
    pub last_message: Option<i64>,
}

/// Every chat the server knows, by room ID. Empty until read, or on a server without the room map.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct RoomMap(pub HashMap<String, RoomFacts>);

impl RoomMap {
    pub fn get(&self, room_id: &str) -> Option<&RoomFacts> {
        self.0.get(room_id)
    }
}

impl AccountDataType for RoomMap {
    const EVENT_SUFFIX: &'static str = "rooms";
    /// Every room's network and last message time, rewritten by the server every few minutes; only the core reads it.
    const SENT_TO_UI: bool = false;

    /// `{"version": 1, "rooms": {"<room>": {"n": "<bridge>", "t": <ms>}}}`. A malformed event is empty; an entry that
    /// isn't an object, or whose key isn't a room ID, is skipped.
    fn parse(content: &Value) -> Self {
        let Some(rooms) = content.get("rooms").and_then(Value::as_object) else { return Self::default() };
        RoomMap(
            rooms
                .iter()
                .filter(|(room_id, _)| account_data::is_room_id(room_id))
                .filter_map(|(room_id, value)| {
                    let facts = value.as_object()?;
                    let network = account_data::string(facts.get("n")).and_then(Network::from_bridge);
                    let last_message = account_data::long(facts.get("t"));
                    Some((room_id.clone(), RoomFacts { network, last_message }))
                })
                .collect(),
        )
    }

    /// Clients never write the room map: the server does. Whatever was there stays.
    fn write(&self, previous: &Value) -> Value {
        previous.clone()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_room_map_gives_each_room_its_network_and_last_message() {
        let rooms = RoomMap::parse(&json!({"version": 1, "rooms": {
            "!a:s": {"n": "whatsapp", "t": 123}, "!b:s": {"t": 5}, "!c:s": {"n": "nope"}, "bad": {"n": "meta"}}}));
        let expected: HashMap<String, RoomFacts> = HashMap::from([
            ("!a:s".to_owned(), RoomFacts { network: Some(Network::WhatsApp), last_message: Some(123) }),
            ("!b:s".to_owned(), RoomFacts { network: None, last_message: Some(5) }),
            ("!c:s".to_owned(), RoomFacts { network: None, last_message: None }),
        ]);
        assert_eq!(rooms.0, expected);
    }

    #[test]
    fn a_malformed_event_is_empty() {
        for content in [json!(null), json!("x"), json!([1]), json!({}), json!({"rooms": []}), json!({"rooms": "x"})] {
            assert_eq!(RoomMap::parse(&content), RoomMap::default(), "{content}");
        }
    }

    #[test]
    fn a_malformed_entry_is_skipped_and_bad_fields_read_as_missing() {
        let rooms = RoomMap::parse(&json!({"rooms": {
            "!a:s": "x", "!b:s": [1], "!c:s": null, "!d:s": {"n": 5, "t": "soon"}, "!e:s": {"n": "signal", "t": "42"}}}));
        assert_eq!(rooms.0.len(), 2);
        assert_eq!(rooms.get("!d:s"), Some(&RoomFacts::default()));
        assert_eq!(rooms.get("!e:s"), Some(&RoomFacts { network: Some(Network::Signal), last_message: Some(42) }));
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_kept() {
        let rooms = RoomMap::parse(&json!({"rooms": {"!9HckExl6TB-EudkH": {"n": "signal", "t": 1}}}));
        assert_eq!(rooms.get("!9HckExl6TB-EudkH").and_then(|f| f.last_message), Some(1));
    }

    #[test]
    fn writing_leaves_the_servers_content_alone() {
        let previous = json!({"version": 1, "rooms": {}});
        assert_eq!(RoomMap::default().write(&previous), previous);
    }
}
