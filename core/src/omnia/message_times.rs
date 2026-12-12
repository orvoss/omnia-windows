//! Port of omnia-android's `OmniaMessageTimes`: when each chat's latest *message* was sent, for ordering the chat list.
//!
//! A chat's latest event can be a join, an accepted invite or a bridge's housekeeping, which shouldn't move it (see
//! [`super::room_list_order::counts_for_chat_order`]). Then the last message time seen for it is used: the newer of
//! the one kept on this computer and omnia's server's room map, or else one found by looking back through its
//! timeline ([`NO_MESSAGE`] if it has none). Without any, the chat keeps its place under the chat above it in the
//! SDK's order, which a bridge's housekeeping bumps, so chats jumped around the list.
//!
//! A chat that none of that knows yet (the server's room map has loaded and doesn't list it, and its latest event isn't
//! a message) counts as having no message while it's looked up, so a burst of new empty rooms (a Google Messages relogin's
//! hundreds) waits at the bottom instead of filling the top. An invite keeps its own time and isn't looked up.

use std::collections::HashMap;

use super::arrange::ChatRow;
use super::rooms::RoomMap;

/// The time used for a chat with no messages at all: last on the list.
pub const NO_MESSAGE: i64 = 0;

/// The key the file keeps its version under, with the rooms' times.
pub const VERSION_KEY: &str = "omnia_version";
/// 3: times kept before then can be an edit's (see [`was_not_a_message`]). Older ones are dropped once and found
/// again from the server's room map and the chats' latest events (omnia-android's `VERSION`).
pub const VERSION: i64 = 3;

/// Whether the event the SDK calls a chat's latest message, sent at `latest_message`, can't be one: a bridge's edit of
/// an old message (Google Messages' images after a new login) is reported as the latest message at the edit's time,
/// and the server's room map leaves edits out. It has seen past that event (`newest_on_server`, its newest message in
/// any chat) but its time for the chat (`server`, `None` when the chat isn't in the map) is older.
pub fn was_not_a_message(server: Option<i64>, newest_on_server: i64, latest_message: i64) -> bool {
    server.is_some_and(|server| server < latest_message) && newest_on_server > latest_message
}

/// Each room's last message time known on this computer, by room ID.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MessageTimes(pub HashMap<String, i64>);

impl MessageTimes {
    /// The times in a saved file (`{"<room>": ms, "omnia_version": 3}`), and whether they were dropped because the
    /// file is from an older version.
    pub fn from_saved(mut saved: HashMap<String, i64>) -> (Self, bool) {
        let version = saved.remove(VERSION_KEY).unwrap_or(1);
        if version < VERSION { (Self::default(), true) } else { (Self(saved), false) }
    }

    /// What to save: the times and the version.
    pub fn to_saved(&self) -> HashMap<String, i64> {
        let mut saved = self.0.clone();
        saved.insert(VERSION_KEY.to_owned(), VERSION);
        saved
    }

    /// Keeps `time` for `room` if it's newer than the one kept. Whether it changed.
    pub fn record(&mut self, room: &str, time: i64) -> bool {
        match self.0.get(room) {
            Some(&kept) if kept >= time => false,
            _ => {
                self.0.insert(room.to_owned(), time);
                true
            }
        }
    }

    /// Keeps each row's latest message time (when its latest event is a message) and gives the others the one kept
    /// here. A row whose "message" the server's room map has seen past ([`was_not_a_message`]: a bridge's edit of an
    /// old message) gets the newer of the kept time and the map's instead, and keeps nothing. Returns whether anything
    /// new was kept, and the rooms that have no time here and aren't in the room map, to look up (until they're found,
    /// they have [`NO_MESSAGE`] once the room map has loaded). An invite sorts by when it came, but that is no message:
    /// it isn't kept, either (it would keep the joined chat, a bridge's new empty one, at the invite's time for good),
    /// and isn't looked up, as it isn't joined and isn't in the room map.
    pub fn fill_in(&mut self, rows: &mut [ChatRow], map: &RoomMap) -> (bool, Vec<String>) {
        let newest_on_server = map.0.values().filter_map(|f| f.last_message).max().unwrap_or(NO_MESSAGE);
        let mut changed = false;
        let mut unknown = Vec::new();
        for row in rows {
            if row.invited {
                continue;
            }
            match row.latest_message {
                Some(time) => {
                    let server = map.get(&row.room_id).map(|f| f.last_message.unwrap_or(NO_MESSAGE));
                    if was_not_a_message(server, newest_on_server, time) {
                        let kept = self.0.get(&row.room_id).copied().unwrap_or(NO_MESSAGE);
                        row.latest_message = Some(kept.max(server.unwrap_or(NO_MESSAGE)));
                    } else {
                        changed |= self.record(&row.room_id, time);
                    }
                }
                None => match self.0.get(&row.room_id) {
                    Some(&time) => row.latest_message = Some(time),
                    None if map.get(&row.room_id).is_none() => {
                        // The map has every chat it has seen (it's published every 2 minutes): one it doesn't list
                        // is new, and a new chat whose latest event isn't a message has none yet.
                        if !map.0.is_empty() {
                            row.latest_message = Some(NO_MESSAGE);
                        }
                        unknown.push(row.room_id.clone());
                    }
                    None => {}
                },
            }
        }
        (changed, unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::rooms::RoomFacts;

    fn row(id: &str, latest: Option<i64>) -> ChatRow {
        ChatRow { id: id.to_owned(), room_id: id.to_owned(), latest_message: latest, ..ChatRow::default() }
    }

    fn map_of(rooms: &[(&str, Option<i64>)]) -> RoomMap {
        RoomMap(rooms.iter().map(|(id, t)| ((*id).to_owned(), RoomFacts { network: None, last_message: *t })).collect())
    }

    // omnia-android's OmniaMessageTimesTest.
    #[test]
    fn an_edit_the_server_has_seen_past_keeps_the_chat_at_its_last_message() {
        // An old image edited at 15:16; the server still has December's message and a newer one from another chat.
        assert!(was_not_a_message(Some(1_000), 9_000, 5_000));
    }

    #[test]
    fn a_new_message_the_server_hasnt_caught_up_with_yet_counts() {
        assert!(!was_not_a_message(Some(1_000), 4_000, 5_000));
        assert!(!was_not_a_message(Some(1_000), 5_000, 5_000));
    }

    #[test]
    fn a_message_the_server_has_counts() {
        assert!(!was_not_a_message(Some(5_000), 9_000, 5_000));
    }

    #[test]
    fn a_chat_the_server_doesnt_know_keeps_the_sdks_time() {
        assert!(!was_not_a_message(None, 9_000, 5_000));
    }

    #[test]
    fn an_edit_of_an_old_message_gets_the_servers_time_and_isnt_kept() {
        let map = map_of(&[("!old", Some(1_000)), ("!busy", Some(9_000))]);
        let mut times = MessageTimes::default();
        times.record("!old", 800);
        let mut rows = [row("!old", Some(5_000)), row("!busy", Some(9_000))];
        let (changed, _) = times.fill_in(&mut rows, &map);
        assert_eq!(rows[0].latest_message, Some(1_000), "the map's time is newer than the kept one");
        assert_eq!(times.0["!old"], 800, "the edit's time isn't kept");
        assert_eq!(rows[1].latest_message, Some(9_000));
        assert!(changed, "the busy chat's own time was kept");
        // The kept time wins when it is newer than the server's.
        times.record("!old", 2_000);
        let mut rows = [row("!old", Some(5_000))];
        times.fill_in(&mut rows, &map);
        assert_eq!(rows[0].latest_message, Some(2_000));
    }

    #[test]
    fn kept_times_from_before_version_3_are_dropped_once() {
        let old: HashMap<String, i64> = [("!a".to_owned(), 5)].into_iter().collect();
        let (times, dropped) = MessageTimes::from_saved(old);
        assert!(dropped && times.0.is_empty());
        let mut current = MessageTimes::default();
        current.record("!a", 5);
        let (again, dropped) = MessageTimes::from_saved(current.to_saved());
        assert!(!dropped);
        assert_eq!(again, current);
        assert_eq!(current.to_saved()[VERSION_KEY], 3);
    }

    #[test]
    fn a_message_time_is_kept_and_used_once_the_latest_event_isnt_a_message() {
        let mut times = MessageTimes::default();
        let (changed, unknown) = times.fill_in(&mut [row("!a", Some(100))], &RoomMap::default());
        assert!(changed && unknown.is_empty());
        // A bridge's housekeeping arrives: the row has no message time, the kept one is used.
        let mut rows = [row("!a", None)];
        let (changed, unknown) = times.fill_in(&mut rows, &RoomMap::default());
        assert!(!changed && unknown.is_empty());
        assert_eq!(rows[0].latest_message, Some(100));
    }

    #[test]
    fn only_newer_times_are_kept() {
        let mut times = MessageTimes::default();
        assert!(times.record("!a", 200));
        assert!(!times.record("!a", 100), "an older lookup doesn't replace a newer message");
        assert!(times.record("!a", 300));
        assert_eq!(times.0["!a"], 300);
    }

    // omnia-android's 357305a900: a chat the room map doesn't know yet counts as having no message while it's looked up.
    #[test]
    fn a_new_chat_the_room_map_doesnt_know_waits_at_the_bottom_while_it_is_looked_up() {
        let mut times = MessageTimes::default();
        let map = map_of(&[("!known", Some(50))]);
        let mut rows = [row("!new", None), row("!known", None)];
        let (_, unknown) = times.fill_in(&mut rows, &map);
        assert_eq!(unknown, ["!new"]);
        assert_eq!(rows[0].latest_message, Some(NO_MESSAGE));
        assert_eq!(rows[1].latest_message, None, "the server's time is added when arranging");
        // Found: its message time is used from then on.
        times.record("!new", 70);
        let mut rows = [row("!new", None)];
        let (_, unknown) = times.fill_in(&mut rows, &map);
        assert!(unknown.is_empty());
        assert_eq!(rows[0].latest_message, Some(70));
    }

    #[test]
    fn before_the_room_map_has_loaded_a_chat_keeps_the_sdks_place() {
        let mut times = MessageTimes::default();
        let mut rows = [row("!new", None)];
        let (_, unknown) = times.fill_in(&mut rows, &RoomMap::default());
        assert_eq!(unknown, ["!new"]);
        assert_eq!(rows[0].latest_message, None);
    }

    #[test]
    fn an_invite_keeps_its_own_time_which_isnt_kept_or_looked_up() {
        let mut times = MessageTimes::default();
        let map = map_of(&[("!known", Some(50))]);
        let mut rows = [ChatRow { invited: true, ..row("!invite", Some(900)) }, ChatRow { invited: true, ..row("!invite2", None) }];
        let (changed, unknown) = times.fill_in(&mut rows, &map);
        assert!(!changed && unknown.is_empty());
        assert_eq!(rows[0].latest_message, Some(900));
        assert_eq!(rows[1].latest_message, None);
        assert!(times.0.is_empty(), "an invite's time isn't a message's");
    }

    #[test]
    fn rooms_neither_here_nor_on_the_server_are_looked_up() {
        let mut times = MessageTimes::default();
        times.record("!kept", 50);
        let mut rows = [row("!kept", None), row("!server", None), row("!unknown", None), row("!message", Some(10))];
        let (_, unknown) = times.fill_in(&mut rows, &map_of(&[("!server", None)]));
        assert_eq!(unknown, ["!unknown"]);
        assert_eq!(rows[1].latest_message, None, "the server's time is added when arranging");
    }
}
