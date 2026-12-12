//! Port of omnia-android's `OmniaMutedUntil` and `OmniaMuteDuration`: timed mutes on chats ("mute for 8 hours").
//!
//! The mute itself is Matrix's per-room mute push rule (so the server sends no push), which has no end of its own:
//! the end time is kept in account data `muted_until` as `{"rooms": {"<room id>": <ends at, ms>}}`, and whoever sees
//! an entry in the past restores the room's default notification mode and takes it out of the list. A room muted
//! "always" is muted but not listed. A merged chat's rooms are each listed.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, long, object, object_at, overlay};

const HOUR_MS: i64 = 60 * 60 * 1000;

/// How long the chat menu's "Mute" lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MuteDuration {
    OneHour,
    EightHours,
    OneWeek,
    Always,
}

impl MuteDuration {
    pub const ALL: [MuteDuration; 4] = [MuteDuration::OneHour, MuteDuration::EightHours, MuteDuration::OneWeek, MuteDuration::Always];

    /// When the mute ends, from `now` (ms); `None` never ends.
    pub fn until(self, now: i64) -> Option<i64> {
        match self {
            MuteDuration::OneHour => Some(now + HOUR_MS),
            MuteDuration::EightHours => Some(now + 8 * HOUR_MS),
            MuteDuration::OneWeek => Some(now + 7 * 24 * HOUR_MS),
            MuteDuration::Always => None,
        }
    }
}

/// When each timed mute ends, by room.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutedUntil {
    pub rooms: BTreeMap<String, i64>,
}

impl MutedUntil {
    /// Mutes `rooms` until `until` (ms), or for good (`None`: not listed, and a timed mute's end is taken away).
    pub fn mute(&mut self, rooms: &[String], until: Option<i64>) {
        for room in rooms {
            match until {
                Some(until) => self.rooms.insert(room.clone(), until),
                None => self.rooms.remove(room),
            };
        }
    }

    /// Forgets the end of `rooms`' mutes (they follow the default again).
    pub fn unmute(&mut self, rooms: &[String]) {
        for room in rooms {
            self.rooms.remove(room);
        }
    }

    /// The rooms whose mute has ended by `now`.
    pub fn due(&self, now: i64) -> Vec<String> {
        self.rooms.iter().filter(|(_, until)| **until <= now).map(|(room, _)| room.clone()).collect()
    }

    /// The soonest end, if any.
    pub fn next_end(&self) -> Option<i64> {
        self.rooms.values().copied().min()
    }
}

impl AccountDataType for MutedUntil {
    const EVENT_SUFFIX: &'static str = "muted_until";

    fn parse(content: &Value) -> Self {
        let rooms = object_at(content, "rooms")
            .into_iter()
            .filter_map(|(room, until)| is_room_id(&room).then_some((room.clone(), long(Some(&until))?)))
            .collect();
        MutedUntil { rooms }
    }

    fn write(&self, previous: &Value) -> Value {
        let rooms = self.rooms.iter().map(|(room, until)| (room.clone(), json!(until))).collect();
        overlay(object(previous), [("rooms", Some(Value::Object(rooms)))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";
    const C: &str = "!c:example.com";

    fn s(rooms: &[&str]) -> Vec<String> {
        rooms.iter().map(|r| r.to_string()).collect()
    }

    #[test]
    fn mutes_survive_being_stored() {
        let mut mutes = MutedUntil::default();
        mutes.mute(&s(&[A, B]), Some(1_000));
        mutes.mute(&s(&[B]), Some(2_000));
        assert_eq!(MutedUntil::parse(&mutes.write(&Value::Null)), mutes);
        assert_eq!(MutedUntil::parse(&Value::String("not json".into())), MutedUntil::default());
    }

    #[test]
    fn durations_end_at_the_right_time_always_never() {
        assert_eq!(MuteDuration::OneHour.until(10), Some(10 + 60 * 60 * 1000));
        assert_eq!(MuteDuration::EightHours.until(0), Some(8 * 60 * 60 * 1000));
        assert_eq!(MuteDuration::OneWeek.until(0), Some(7 * 24 * 60 * 60 * 1000));
        assert_eq!(MuteDuration::Always.until(10), None);
    }

    #[test]
    fn a_timed_mute_lists_every_room_with_its_end() {
        let mut mutes = MutedUntil::default();
        mutes.mute(&s(&[A, B]), Some(5_000));
        assert_eq!(mutes.rooms, BTreeMap::from([(A.to_owned(), 5_000), (B.to_owned(), 5_000)]));
    }

    #[test]
    fn muting_always_lists_no_end_and_takes_a_timed_mutes_end_away() {
        let mut mutes = MutedUntil { rooms: BTreeMap::from([(A.to_owned(), 9_000)]) };
        mutes.mute(&s(&[A]), None);
        assert!(mutes.rooms.is_empty());
    }

    #[test]
    fn unmuting_forgets_the_end() {
        let mut mutes = MutedUntil { rooms: BTreeMap::from([(A.to_owned(), 9_000), (B.to_owned(), 9_001)]) };
        mutes.unmute(&s(&[A]));
        assert_eq!(mutes.rooms, BTreeMap::from([(B.to_owned(), 9_001)]));
    }

    #[test]
    fn only_the_mutes_that_are_due_are_due() {
        let mutes = MutedUntil { rooms: BTreeMap::from([(A.to_owned(), 1_000), (B.to_owned(), 3_000), (C.to_owned(), 2_000)]) };
        assert_eq!(mutes.due(2_000), s(&[A, C]));
        assert_eq!(mutes.next_end(), Some(1_000));
        assert!(MutedUntil::default().due(i64::MAX).is_empty());
    }

    #[test]
    fn unknown_keys_and_malformed_entries() {
        let content = json!({"rooms": {A: 1000, "nonsense": 5, B: "x"}, "future": true});
        let mutes = MutedUntil::parse(&content);
        assert_eq!(mutes.rooms, BTreeMap::from([(A.to_owned(), 1_000)]));
        assert_eq!(mutes.write(&content)["future"], json!(true));
    }
}
