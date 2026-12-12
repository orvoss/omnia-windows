//! Port of omnia-android's `OmniaNoteToSelf`: "Note to self", like Beeper's.
//!
//! A room with only the user in it (unencrypted, like every new omnia room), for moving messages, files and links
//! between devices. Made once, by the first omnia client to start; its room is kept in account data
//! (`{"room": "<room id>"}`) so every client uses the same one. Once the room has synced, it is pinned and given a
//! bookmark picture, once (`"set_up": true`), so unpinning or changing the picture sticks.
//!
//! This is only the reading, writing and deciding. Creating the room, pinning it and drawing its picture are the
//! Matrix side's job.

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, boolean, is_room_id, object, overlay, text};

/// What the room is called.
pub const NAME: &str = "Note to self";

/// The room's topic.
pub const TOPIC: &str = "Only you are in this chat. Send yourself messages, files and links to move them between devices.";

/// The note-to-self room, and whether it has been pinned and given its picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NoteToSelf {
    pub room: Option<String>,
    pub set_up: bool,
}

/// What a client does next about the note-to-self room.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextStep {
    /// Nothing: the room exists and is set up.
    Done,
    /// Pin the room and give it its picture, then write [`NoteToSelf::set_up_now`] (retry later if the room hasn't synced).
    SetUp(String),
    /// Create the room, then write [`NoteToSelf::with_room`]. Only after account data was read successfully, to avoid
    /// doubles.
    Create,
}

impl NoteToSelf {
    /// This, naming `room`, not yet set up.
    pub fn with_room(room: &str) -> Self {
        NoteToSelf { room: Some(room.to_owned()), set_up: false }
    }

    /// This, with its room recorded as pinned and given its picture.
    pub fn set_up_now(&self) -> Self {
        NoteToSelf { set_up: true, ..self.clone() }
    }

    /// What to do about the room, given the account data that was read.
    pub fn next_step(&self) -> NextStep {
        match &self.room {
            None => NextStep::Create,
            Some(_) if self.set_up => NextStep::Done,
            Some(room) => NextStep::SetUp(room.clone()),
        }
    }
}

impl AccountDataType for NoteToSelf {
    const EVENT_SUFFIX: &'static str = "note_to_self";

    fn parse(content: &Value) -> Self {
        NoteToSelf {
            room: text(content.get("room")).filter(|room| is_room_id(room)),
            set_up: boolean(content.get("set_up")) == Some(true),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        overlay(
            object(previous),
            [("room", self.room.as_ref().map(|room| json!(room))), ("set_up", self.set_up.then_some(json!(true)))],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: &str = "!notes:example.com";

    #[test]
    fn makes_the_room_once_and_stores_it() {
        // Nothing stored: create. Once stored (not yet synced), the next call sets it up rather than creating again.
        assert_eq!(NoteToSelf::parse(&Value::Null).next_step(), NextStep::Create);
        let stored = NoteToSelf::with_room(ROOM).write(&Value::Null);
        assert_eq!(NoteToSelf::parse(&stored).room.as_deref(), Some(ROOM));
        assert_eq!(NoteToSelf::parse(&stored).next_step(), NextStep::SetUp(ROOM.to_owned()));
    }

    #[test]
    fn nothing_is_made_when_the_stored_one_exists() {
        let stored = NoteToSelf::with_room(ROOM).write(&Value::Null);
        assert_ne!(NoteToSelf::parse(&stored).next_step(), NextStep::Create);
    }

    #[test]
    fn a_synced_room_is_pinned_once() {
        let mut stored = NoteToSelf::with_room(ROOM).write(&Value::Null);
        assert_eq!(NoteToSelf::parse(&stored).next_step(), NextStep::SetUp(ROOM.to_owned()));
        stored = NoteToSelf::parse(&stored).set_up_now().write(&stored);
        assert!(NoteToSelf::parse(&stored).set_up);
        assert_eq!(NoteToSelf::parse(&stored).next_step(), NextStep::Done);
        assert_eq!(NoteToSelf::parse(&stored).room.as_deref(), Some(ROOM));
    }

    #[test]
    fn bad_stored_data_reads_as_none() {
        assert_eq!(NoteToSelf::parse(&Value::Null).room, None);
        assert_eq!(NoteToSelf::parse(&json!("not json")).room, None);
        assert_eq!(NoteToSelf::parse(&json!({"room": "not a room"})).room, None);
        assert_eq!(NoteToSelf::parse(&json!({"room": 5, "set_up": "x"})), NoteToSelf::default());
    }

    #[test]
    fn set_up_is_written_only_when_true() {
        assert_eq!(NoteToSelf::with_room(ROOM).write(&Value::Null), json!({"room": ROOM}));
        assert_eq!(NoteToSelf::with_room(ROOM).set_up_now().write(&Value::Null), json!({"room": ROOM, "set_up": true}));
        let previous = json!({"room": ROOM, "set_up": true});
        assert_eq!(NoteToSelf::with_room(ROOM).write(&previous), json!({"room": ROOM}));
    }

    #[test]
    fn set_up_reads_as_a_boolean_or_its_text() {
        assert!(NoteToSelf::parse(&json!({"room": ROOM, "set_up": "true"})).set_up);
        assert!(!NoteToSelf::parse(&json!({"room": ROOM, "set_up": 1})).set_up);
    }

    #[test]
    fn parse_of_write_is_the_same_value() {
        for note in [NoteToSelf::default(), NoteToSelf::with_room(ROOM), NoteToSelf::with_room(ROOM).set_up_now()] {
            assert_eq!(NoteToSelf::parse(&note.write(&Value::Null)), note);
        }
    }

    #[test]
    fn writing_keeps_unknown_keys() {
        let previous = json!({"room": "!old:x.y", "future": [1, 2]});
        assert_eq!(NoteToSelf::with_room(ROOM).write(&previous), json!({"room": ROOM, "future": [1, 2]}));
    }

    #[test]
    fn a_set_up_marker_without_a_valid_room_means_create() {
        assert_eq!(NoteToSelf::parse(&json!({"room": "x", "set_up": true})).next_step(), NextStep::Create);
    }

    #[test]
    fn a_room_version_12_id_without_a_server_is_accepted() {
        assert_eq!(NoteToSelf::parse(&json!({"room": "!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"})).room.as_deref(), Some("!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"));
    }
}
