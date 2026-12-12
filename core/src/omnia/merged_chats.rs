//! Port of omnia-android's `OmniaMergedChats` and `MergedChatList`: several rooms shown as one chat.
//!
//! Stored in account data `merged_chats` as `{"chats": [{"rooms": ["<room id>", ...]}, ...]}`. The first room of a
//! chat is its main room. A chat needs at least two rooms, and a room is in at most one chat.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::account_data::{AccountDataType, is_room_id, object, overlay, strings};

/// Each merged chat's rooms, main room first.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergedChats {
    pub chats: Vec<Vec<String>>,
}

impl MergedChats {
    /// The rooms of the merged chat `room` is in, main room first, or an empty list if it isn't merged.
    pub fn rooms_merged_with(&self, room: &str) -> Vec<String> {
        rooms_merged_with(&self.chats, room)
    }

    /// Merges `other` (and anything merged with it) into `room`'s chat.
    pub fn merge(&mut self, room: &str, other: &str) {
        self.chats = merged(&self.chats, room, other);
    }

    /// Merges every room of `rooms` (and anything merged with them) into the first one's chat, in one change.
    pub fn merge_all(&mut self, rooms: &[String]) {
        let Some((main, others)) = rooms.split_first() else { return };
        for other in others {
            self.chats = merged(&self.chats, main, other);
        }
    }

    /// Takes `room` out of its merged chat, leaving the others merged (if at least two are left).
    pub fn take_out(&mut self, room: &str) {
        self.chats = taken_out(&self.chats, room);
    }

    /// Splits the merged chat `room` is in back into separate chats.
    pub fn unmerge(&mut self, room: &str) {
        self.chats = unmerged(&self.chats, room);
    }
}

pub fn rooms_merged_with(chats: &[Vec<String>], room: &str) -> Vec<String> {
    chats.iter().find(|chat| chat.iter().any(|r| r == room)).cloned().unwrap_or_default()
}

/// `chats` with `room` and `other` in one chat, `room`'s rooms first, replacing the chats they were in.
pub fn merged(chats: &[Vec<String>], room: &str, other: &str) -> Vec<Vec<String>> {
    if room == other {
        return chats.to_vec();
    }
    let chat = Some(rooms_merged_with(chats, room)).filter(|c| !c.is_empty()).unwrap_or_else(|| vec![room.to_owned()]);
    let other_chat = Some(rooms_merged_with(chats, other)).filter(|c| !c.is_empty()).unwrap_or_else(|| vec![other.to_owned()]);
    if chat == other_chat {
        return chats.to_vec();
    }
    let mut result: Vec<Vec<String>> = chats.iter().filter(|c| **c != chat && **c != other_chat).cloned().collect();
    result.push(chat.into_iter().chain(other_chat).collect());
    result
}

/// `chats` with `room` removed from its chat; a chat left with fewer than two rooms is dropped.
pub fn taken_out(chats: &[Vec<String>], room: &str) -> Vec<Vec<String>> {
    chats
        .iter()
        .map(|chat| chat.iter().filter(|r| *r != room).cloned().collect::<Vec<_>>())
        .filter(|chat| chat.len() >= 2)
        .collect()
}

/// `chats` without the chat `room` is in.
pub fn unmerged(chats: &[Vec<String>], room: &str) -> Vec<Vec<String>> {
    chats.iter().filter(|chat| !chat.iter().any(|r| r == room)).cloned().collect()
}

impl AccountDataType for MergedChats {
    const EVENT_SUFFIX: &'static str = "merged_chats";

    fn parse(content: &Value) -> Self {
        let Some(entries) = content.get("chats").and_then(Value::as_array) else { return MergedChats::default() };
        let mut seen = HashSet::new();
        let chats = entries
            .iter()
            .filter_map(|entry| {
                let rooms: Vec<String> = strings(entry.get("rooms"))
                    .into_iter()
                    .filter(|room| is_room_id(room))
                    // A room can only be in one merged chat.
                    .filter(|room| seen.insert(room.to_string()))
                    .map(str::to_owned)
                    .collect();
                (rooms.len() >= 2).then_some(rooms)
            })
            .collect();
        MergedChats { chats }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of a chat are kept from the previous chat with the same main room.
        let mut before: HashMap<String, Map<String, Value>> = HashMap::new();
        for entry in previous.get("chats").and_then(Value::as_array).into_iter().flatten() {
            let Some(fields) = entry.as_object() else { continue };
            if let Some(main) = strings(fields.get("rooms")).into_iter().find(|r| is_room_id(r)) {
                before.entry(main.to_owned()).or_insert_with(|| fields.clone());
            }
        }
        let entries = self.chats.iter().map(|rooms| {
            let base = rooms.first().and_then(|main| before.get(main)).cloned().unwrap_or_default();
            overlay(base, [("rooms", Some(json!(rooms)))])
        });
        overlay(object(previous), [("chats", Some(Value::Array(entries.collect())))])
    }
}

/// Replaces the rooms of each merged chat (`chats`) in `list` with a single entry, made by `combine` from the chat's
/// rooms in the list, main room first (the main room is the first room of the chat that is in the list). The entry
/// takes the main room's place; other rooms are unchanged. `room_id` gives an item's room.
pub fn combined_by_merged_chats<T>(
    list: Vec<T>,
    chats: &[Vec<String>],
    room_id: impl Fn(&T) -> String,
    combine: impl Fn(Vec<T>) -> T,
) -> Vec<T> {
    if chats.is_empty() {
        return list;
    }
    let by_room_id: HashMap<String, usize> = list.iter().enumerate().map(|(i, item)| (room_id(item), i)).collect();
    let chat_of: HashMap<&str, &Vec<String>> =
        chats.iter().flat_map(|chat| chat.iter().map(move |room| (room.as_str(), chat))).collect();

    enum Action {
        Keep,
        Drop,
        Combine(Vec<usize>),
    }
    let actions: Vec<Action> = list
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let Some(chat) = chat_of.get(room_id(item).as_str()) else { return Action::Keep };
            let rooms: Vec<usize> = chat.iter().filter_map(|room| by_room_id.get(room).copied()).collect();
            match rooms.first() {
                _ if rooms.len() < 2 => Action::Keep,
                Some(&main) if main == index => Action::Combine(rooms),
                _ => Action::Drop,
            }
        })
        .collect();

    let mut items: Vec<Option<T>> = list.into_iter().map(Some).collect();
    let mut result = Vec::new();
    for (index, action) in actions.into_iter().enumerate() {
        match action {
            Action::Keep => result.extend(items[index].take()),
            Action::Drop => {}
            Action::Combine(rooms) => {
                // The other rooms' items are dropped, so only the entry takes them.
                let rooms = rooms.into_iter().filter_map(|i| items[i].take()).collect();
                result.push(combine(rooms));
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";
    const C: &str = "!c:example.com";
    const D: &str = "!d:example.com";

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|i| i.to_string()).collect()
    }

    fn chats(chats: &[&[&str]]) -> Vec<Vec<String>> {
        chats.iter().map(|c| ids(c)).collect()
    }

    #[test]
    fn merging_two_chats_makes_one_with_the_first_as_main_room() {
        assert_eq!(merged(&[], A, B), chats(&[&[A, B]]));
    }

    #[test]
    fn merging_into_a_merged_chat_adds_to_it_and_merging_two_merged_chats_joins_them() {
        assert_eq!(merged(&chats(&[&[A, B]]), A, C), chats(&[&[A, B, C]]));
        assert_eq!(merged(&chats(&[&[A, B], &[C, D]]), B, D), chats(&[&[A, B, C, D]]));
    }

    #[test]
    fn merging_all_joins_every_room_into_the_first_ones_chat_in_one_change() {
        let mut all = MergedChats { chats: chats(&[&[C, D]]) };
        all.merge_all(&[A.into(), B.into(), C.into()]);
        assert_eq!(all.chats, chats(&[&[A, B, C, D]]));
        all.merge_all(&[]);
        all.merge_all(&[A.into()]);
        assert_eq!(all.chats, chats(&[&[A, B, C, D]]));
    }

    #[test]
    fn merging_a_chat_with_itself_changes_nothing() {
        let existing = chats(&[&[A, B]]);
        assert_eq!(merged(&existing, A, A), existing);
        assert_eq!(merged(&existing, A, B), existing);
    }

    #[test]
    fn unmerging_splits_the_whole_chat() {
        assert_eq!(unmerged(&chats(&[&[A, B, C], &[D, "!e:x.y"]]), B), chats(&[&[D, "!e:x.y"]]));
    }

    #[test]
    fn taking_one_room_out_leaves_the_rest_merged_or_splits_a_pair() {
        assert_eq!(taken_out(&chats(&[&[A, B, C], &[D, B]]), B), chats(&[&[A, C]]));
        assert!(taken_out(&chats(&[&[A, B]]), A).is_empty());
    }

    #[test]
    fn merges_survive_being_stored() {
        let merged = MergedChats { chats: chats(&[&[A, B], &[C, D]]) };
        assert_eq!(MergedChats::parse(&merged.write(&Value::Null)), merged);
    }

    #[test]
    fn bad_stored_data_is_ignored() {
        assert!(MergedChats::parse(&json!("not json")).chats.is_empty());
        let lonely = json!({"chats": [{"rooms": ["!a:example.com"]}, {"rooms": "x"}]});
        assert!(MergedChats::parse(&lonely).chats.is_empty());
        // A room in two merged chats only counts in the first.
        let twice = json!({"chats": [{"rooms": [A, B]}, {"rooms": [B, C, D]}]});
        assert_eq!(MergedChats::parse(&twice).chats, chats(&[&[A, B], &[C, D]]));
    }

    #[derive(Debug, PartialEq)]
    struct Chat {
        room_id: String,
        rooms: Vec<String>,
    }

    fn chat(room: &str) -> Chat {
        Chat { room_id: room.to_owned(), rooms: ids(&[room]) }
    }

    #[test]
    fn merged_chats_replace_their_rooms_in_a_list_in_the_main_rooms_place() {
        let list = vec![chat(C), chat(B), chat(D), chat(A)];
        let combined = combined_by_merged_chats(list, &chats(&[&[A, B]]), |c| c.room_id.clone(), |rooms| {
            let mut rooms = rooms.into_iter();
            let main = rooms.next().unwrap();
            let all = std::iter::once(main.room_id.clone()).chain(rooms.map(|r| r.room_id)).collect();
            Chat { rooms: all, ..main }
        });
        // b comes first in the list, but a is the main room.
        assert_eq!(combined, vec![chat(C), chat(D), Chat { room_id: A.to_owned(), rooms: ids(&[A, B]) }]);
    }

    #[test]
    fn a_merged_chat_with_only_one_room_in_the_list_stays_as_it_is() {
        let list = ids(&[A, C]);
        let same = combined_by_merged_chats(list.clone(), &chats(&[&[A, B]]), |r| r.clone(), |_| panic!("not combined"));
        assert_eq!(same, list);
    }

    #[test]
    fn a_malformed_entry_is_skipped() {
        let parsed = MergedChats::parse(&json!({"chats": [null, 3, {"rooms": [A, 5, "nope", B]}, {"x": 1}]}));
        assert_eq!(parsed.chats, chats(&[&[A, B]]));
        assert_eq!(MergedChats::parse(&json!({"chats": {"rooms": [A, B]}})), MergedChats::default());
    }

    #[test]
    fn writing_keeps_unknown_keys_on_the_top_level_and_on_chats_with_the_same_main_room() {
        let previous = json!({"future": 1, "chats": [
            {"rooms": [A, B], "label": "Mum"},
            {"rooms": [C, D], "label": "Gone"},
        ]});
        let mut merged = MergedChats::parse(&previous);
        merged.unmerge(C);
        merged.merge("!x:y.z", "!w:y.z");
        assert_eq!(
            merged.write(&previous),
            json!({"future": 1, "chats": [{"rooms": [A, B], "label": "Mum"}, {"rooms": ["!x:y.z", "!w:y.z"]}]})
        );
    }

    #[test]
    fn rooms_merged_with_finds_the_chat() {
        let merged = MergedChats { chats: chats(&[&[A, B]]) };
        assert_eq!(merged.rooms_merged_with(B), ids(&[A, B]));
        assert!(merged.rooms_merged_with(C).is_empty());
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let parsed = MergedChats::parse(&json!({"chats": [{"rooms": ["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", A]}]}));
        assert_eq!(parsed.chats, chats(&[&["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", A]]));
    }
}
