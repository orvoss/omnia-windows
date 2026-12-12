//! Port of omnia-android's `OmniaHidden` and `OmniaHiddenIndex`: hidden chats (by room) and hidden folders (by id).
//!
//! Hidden chats and folders only show in the chat list's Hidden view, even when new messages arrive. Stored in
//! account data `hidden` as `{"rooms": ["<room id>", ...], "folders": ["<folder id>", ...]}`.

use std::collections::{BTreeSet, HashMap, HashSet};

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, is_room_id, object, overlay, strings, text};
use super::folders::{Folder, folder_of};

/// Hidden chats (by room) and hidden folders (by id).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hidden {
    pub rooms: BTreeSet<String>,
    pub folders: BTreeSet<String>,
}

impl Hidden {
    /// Hides or shows a chat; `rooms` are all its rooms (a merged chat has several).
    pub fn set_rooms_hidden(&mut self, rooms: &[String], hidden: bool) {
        for room in rooms {
            if hidden {
                self.rooms.insert(room.clone());
            } else {
                self.rooms.remove(room);
            }
        }
    }

    pub fn set_folder_hidden(&mut self, folder_id: &str, hidden: bool) {
        if hidden {
            self.folders.insert(folder_id.to_owned());
        } else {
            self.folders.remove(folder_id);
        }
    }

    /// Whether a chat with `room_ids` is hidden, itself or by being in a hidden folder.
    pub fn is_hidden(&self, folders: &[Folder], room_ids: &[String]) -> bool {
        room_ids.iter().any(|id| self.rooms.contains(id))
            || folder_of(folders, room_ids).is_some_and(|folder| self.folders.contains(&folder.id))
    }
}

impl AccountDataType for Hidden {
    const EVENT_SUFFIX: &'static str = "hidden";

    fn parse(content: &Value) -> Self {
        Hidden {
            rooms: strings(content.get("rooms")).into_iter().filter(|r| is_room_id(r)).map(str::to_owned).collect(),
            folders: strings(content.get("folders")).into_iter().map(str::to_owned).collect(),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        overlay(
            object(previous),
            [("rooms", Some(json!(self.rooms))), ("folders", Some(json!(self.folders)))],
        )
    }
}

/// [`Hidden::is_hidden`] for many chats against the same hidden items and folders: the folders are indexed once, so
/// each check is a few look-ups instead of a scan of every folder. Gives the same answers.
pub struct HiddenIndex<'a> {
    hidden: &'a Hidden,
    folders: &'a [Folder],
    // The first folder (in list order) holding each room, like `folder_of`.
    first_folder_index: HashMap<&'a str, usize>,
}

impl<'a> HiddenIndex<'a> {
    pub fn new(hidden: &'a Hidden, folders: &'a [Folder]) -> Self {
        let mut first_folder_index = HashMap::new();
        for (index, folder) in folders.iter().enumerate() {
            for room in &folder.rooms {
                first_folder_index.entry(room.as_str()).or_insert(index);
            }
        }
        HiddenIndex { hidden, folders, first_folder_index }
    }

    pub fn is_hidden(&self, room_ids: &[String]) -> bool {
        let mut folder_index = usize::MAX;
        for id in room_ids {
            if self.hidden.rooms.contains(id) {
                return true;
            }
            if let Some(&index) = self.first_folder_index.get(id.as_str()) {
                folder_index = folder_index.min(index);
            }
        }
        folder_index != usize::MAX && self.hidden.folders.contains(&self.folders[folder_index].id)
    }
}

/// What the log needs to tell why a hidden folder's chats might show in the inbox (ids, names and counts; no
/// messages): for each hidden folder, how many rooms it lists, how many of those an earlier folder also lists (a room
/// is in its first folder only, so those follow the earlier folder) and how many this computer doesn't have (left,
/// or replaced by a new room); and hidden folder ids that no folder has. Empty when no folder is hidden.
/// `folders_raw` is the `folders` content as stored, since parsing drops a room's later copies.
pub fn hidden_folder_report(hidden: &Hidden, folders_raw: &Value, loaded: &HashSet<&str>) -> String {
    let entries: Vec<(String, String, Vec<&str>)> = folders_raw
        .get("folders")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let id = text(entry.get("id"))?;
            let name = text(entry.get("name")).unwrap_or_default();
            Some((id, name, strings(entry.get("rooms")).into_iter().filter(|r| is_room_id(r)).collect()))
        })
        .collect();
    let mut parts = Vec::new();
    for id in &hidden.folders {
        let Some(index) = entries.iter().position(|(folder, _, _)| folder == id) else {
            parts.push(format!("{id} is hidden but no folder has that id"));
            continue;
        };
        let (_, name, rooms) = &entries[index];
        let mut earlier: Vec<(&str, &str, usize)> = Vec::new();
        for room in rooms {
            if let Some((other, other_name, _)) = entries[..index].iter().find(|(_, _, r)| r.contains(room)) {
                match earlier.iter_mut().find(|(o, _, _)| *o == other.as_str()) {
                    Some(seen) => seen.2 += 1,
                    None => earlier.push((other, other_name, 1)),
                }
            }
        }
        let missing = rooms.iter().filter(|r| !loaded.contains(*r)).count();
        let mut part = format!("{name:?} ({id}): {} rooms", rooms.len());
        for (other, other_name, count) in earlier {
            part.push_str(&format!(", {count} also in the earlier folder {other_name:?} ({other}), shown there"));
        }
        if missing > 0 {
            part.push_str(&format!(", {missing} not on this computer"));
        }
        parts.push(part);
    }
    parts.join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(id: &str) -> String {
        id.to_owned()
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|i| s(i)).collect()
    }

    fn folder(id: &str, name: &str, rooms: &[String]) -> Folder {
        Folder { id: s(id), name: s(name), rooms: rooms.to_vec(), muted: false, pinned: false }
    }

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";
    const C: &str = "!c:example.com";

    #[test]
    fn a_chat_is_hidden_by_any_of_its_rooms_or_by_its_folder() {
        let folders = [folder("secret", "Secret", &[s(C)])];
        let hidden = Hidden { rooms: set(&[A]), folders: set(&["secret"]) };
        assert!(hidden.is_hidden(&folders, &[s(B), s(A)]));
        assert!(hidden.is_hidden(&folders, &[s(C)]));
        assert!(!hidden.is_hidden(&folders, &[s(B)]));
    }

    #[test]
    fn hidden_items_survive_being_stored() {
        let hidden = Hidden { rooms: set(&[A, B]), folders: set(&["secret"]) };
        assert_eq!(Hidden::parse(&hidden.write(&Value::Null)), hidden);
    }

    #[test]
    fn bad_stored_data_is_ignored() {
        assert_eq!(Hidden::parse(&json!("not json")), Hidden::default());
        let parsed = Hidden::parse(&json!({"rooms": ["not a room", A], "folders": 3}));
        assert_eq!(parsed, Hidden { rooms: set(&[A]), folders: set(&[]) });
    }

    #[test]
    fn hiding_and_showing_update_the_sets() {
        let mut hidden = Hidden::default();
        hidden.set_rooms_hidden(&[s(A), s(B)], true);
        hidden.set_folder_hidden("f", true);
        hidden.set_rooms_hidden(&[s(A)], false);
        assert_eq!(hidden, Hidden { rooms: set(&[B]), folders: set(&["f"]) });
        hidden.set_folder_hidden("f", false);
        assert!(hidden.folders.is_empty());
    }

    #[test]
    fn a_malformed_entry_is_skipped() {
        let parsed = Hidden::parse(&json!({"rooms": [A, 5, null, {"x": 1}, B], "folders": ["f", 7]}));
        assert_eq!(parsed, Hidden { rooms: set(&[A, B]), folders: set(&["f"]) });
    }

    #[test]
    fn writing_keeps_unknown_keys_and_drops_removed_items() {
        let previous = json!({"rooms": [A, B], "folders": ["f"], "future": [1]});
        let mut hidden = Hidden::parse(&previous);
        hidden.set_rooms_hidden(&[s(B)], false);
        assert_eq!(hidden.write(&previous), json!({"rooms": [A], "folders": ["f"], "future": [1]}));
    }

    // The index: room 1 is in both "a" and "b"; room 2 only in "b"; room 3 in "c"; rooms 4 and 5 are in no folder.
    fn room(n: u32) -> String {
        format!("!room{n}:server")
    }

    fn index_folders() -> Vec<Folder> {
        vec![
            folder("a", "A", &[room(1)]),
            folder("b", "B", &[room(2), room(1)]),
            folder("c", "C", &[room(3)]),
        ]
    }

    fn chats() -> Vec<Vec<String>> {
        vec![
            vec![room(1)],
            vec![room(2)],
            vec![room(3)],
            vec![room(4)],
            vec![room(5)],
            vec![room(1), room(2)],
            vec![room(2), room(1)],
            vec![room(4), room(2)],
            vec![room(4), room(3), room(2)],
            vec![room(4), room(5)],
            vec![],
        ]
    }

    fn hidden_cases() -> Vec<Hidden> {
        let h = |rooms: &[u32], folders: &[&str]| Hidden {
            rooms: rooms.iter().map(|n| room(*n)).collect(),
            folders: folders.iter().map(|f| s(f)).collect(),
        };
        vec![
            Hidden::default(),
            h(&[], &["a"]),
            h(&[], &["b"]),
            h(&[], &["c"]),
            h(&[], &["a", "c"]),
            h(&[4], &[]),
            h(&[2], &["c"]),
            h(&[5], &["b"]),
            h(&[], &["missing"]),
        ]
    }

    #[test]
    fn the_index_gives_the_same_answer_as_is_hidden() {
        let folders = index_folders();
        for hidden in hidden_cases() {
            let index = HiddenIndex::new(&hidden, &folders);
            for chat in chats() {
                assert_eq!(index.is_hidden(&chat), hidden.is_hidden(&folders, &chat), "{hidden:?} {chat:?}");
            }
        }
    }

    #[test]
    fn a_room_in_two_folders_belongs_to_the_first_one() {
        let folders = index_folders();
        let b = Hidden { folders: set(&["b"]), ..Hidden::default() };
        let a = Hidden { folders: set(&["a"]), ..Hidden::default() };
        assert!(!HiddenIndex::new(&b, &folders).is_hidden(&[room(1)]));
        assert!(HiddenIndex::new(&a, &folders).is_hidden(&[room(1)]));
    }

    #[test]
    fn a_merged_chat_is_hidden_by_its_first_rooms_folder_in_list_order() {
        let folders = index_folders();
        let hidden = Hidden { folders: set(&["b"]), ..Hidden::default() };
        let index = HiddenIndex::new(&hidden, &folders);
        assert!(index.is_hidden(&[room(2), room(3)]));
        assert!(!index.is_hidden(&[room(3), room(4)]));
    }

    #[test]
    fn a_hidden_room_hides_its_chat() {
        let folders = index_folders();
        let hidden = Hidden { rooms: [room(4)].into(), ..Hidden::default() };
        let index = HiddenIndex::new(&hidden, &folders);
        assert!(index.is_hidden(&[room(5), room(4)]));
        assert!(!index.is_hidden(&[room(5)]));
    }

    // Bug report 2026-11-08: chats of the hidden "China" folder in the inbox. Each of these is a way the stored data
    // makes that happen; none could be told apart from code alone, so the log gets `hidden_folder_report`.
    fn china_case() -> (Value, Vec<String>) {
        let folders = json!({"folders": [
            {"id": "friends", "name": "Friends", "rooms": [room(1)], "muted": false},
            {"id": "china", "name": "China", "rooms": [room(1), room(2), room(3)], "muted": false},
        ]});
        // Room 3 was replaced by room 9 (moved to a new room); the folder still lists room 3.
        (folders, vec![room(1), room(2), room(9)])
    }

    #[test]
    fn a_hidden_folders_chat_shows_when_an_earlier_folder_or_a_new_room_has_it() {
        let (raw, loaded) = china_case();
        let folders = crate::omnia::folders::Folders::parse(&raw).folders;
        let hidden = Hidden { folders: set(&["china"]), ..Hidden::default() };
        let index = HiddenIndex::new(&hidden, &folders);
        assert!(index.is_hidden(&[room(2)]));
        assert!(!index.is_hidden(&[room(1)]), "an earlier, unhidden folder lists it, so it's that folder's");
        assert!(!index.is_hidden(&[room(9)]), "the new room isn't in the folder");
        let gone = Hidden { folders: set(&["recreated"]), ..Hidden::default() };
        assert!(!HiddenIndex::new(&gone, &folders).is_hidden(&[room(2)]), "a hidden id no folder has hides nothing");
        let loaded: HashSet<&str> = loaded.iter().map(String::as_str).collect();
        assert_eq!(
            hidden_folder_report(&Hidden { folders: set(&["china", "recreated"]), ..Hidden::default() }, &raw, &loaded),
            "\"China\" (china): 3 rooms, 1 also in the earlier folder \"Friends\" (friends), shown there, 1 not on this \
             computer; recreated is hidden but no folder has that id"
        );
        assert_eq!(hidden_folder_report(&Hidden::default(), &raw, &loaded), "");
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let parsed = Hidden::parse(&json!({"rooms": ["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"]}));
        assert_eq!(parsed.rooms, set(&["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940"]));
    }
}
