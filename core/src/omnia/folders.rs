//! Port of omnia-android's `OmniaFolders`: folders of chats on the chat list.
//!
//! Chats in a folder are shown inside it instead of in the inbox. Stored in account data `folders` as
//! `{"folders": [{"id": "<id>", "name": "<name>", "rooms": ["<room id>", ...], "muted": false, "pinned": true}, ...]}`,
//! in display order. A room is in at most one folder.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::account_data::{AccountDataType, boolean, is_room_id, object, overlay, strings, text};

/// A folder of chats on the chat list. `rooms` are the chats' rooms (a merged chat's main room). A `muted` folder's
/// chats are muted (Matrix's per-room mute), including chats added to it later. A `pinned` folder sorts first in the
/// inbox.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub rooms: Vec<String>,
    pub muted: bool,
    pub pinned: bool,
}

/// The folders, in display order.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Folders {
    pub folders: Vec<Folder>,
}

impl Folders {
    /// Makes a new folder called `name` (trimmed) holding `rooms`, with a new random id, and returns the id.
    pub fn create(&mut self, name: &str, rooms: &[String]) -> String {
        let id = uuid::Uuid::new_v4().to_string();
        self.create_with_id(&id, name, rooms);
        id
    }

    /// [`Folders::create`] with the id given.
    pub fn create_with_id(&mut self, id: &str, name: &str, rooms: &[String]) {
        let mut folders = std::mem::take(&mut self.folders);
        let index = folders.len();
        folders.push(Folder { id: id.to_owned(), name: name.trim().to_owned(), ..Folder::default() });
        self.folders = moved(&folders, index, rooms);
    }

    /// Moves `rooms` into the folder `folder_id`, out of any other folder. An unknown folder changes nothing.
    pub fn add(&mut self, folder_id: &str, rooms: &[String]) {
        if let Some(index) = self.folders.iter().position(|f| f.id == folder_id) {
            self.folders = moved(&self.folders, index, rooms);
        }
    }

    /// Takes `rooms` out of their folders, back to the inbox.
    pub fn remove(&mut self, rooms: &[String]) {
        self.folders = removed(&self.folders, rooms);
    }

    pub fn rename(&mut self, folder_id: &str, name: &str) {
        self.change(folder_id, |f| f.name = name.trim().to_owned());
    }

    pub fn set_muted(&mut self, folder_id: &str, muted: bool) {
        self.change(folder_id, |f| f.muted = muted);
    }

    pub fn set_pinned(&mut self, folder_id: &str, pinned: bool) {
        self.change(folder_id, |f| f.pinned = pinned);
    }

    /// Deletes the folder `folder_id`; its chats go back to the inbox.
    pub fn delete(&mut self, folder_id: &str) {
        self.folders.retain(|f| f.id != folder_id);
    }

    /// The folder holding any of `rooms`, if one does.
    pub fn folder_of(&self, rooms: &[String]) -> Option<&Folder> {
        folder_of(&self.folders, rooms)
    }

    fn change(&mut self, folder_id: &str, change: impl Fn(&mut Folder)) {
        self.folders.iter_mut().filter(|f| f.id == folder_id).for_each(change);
    }
}

/// The folder holding any of `rooms`, if one does (the first one in list order).
pub fn folder_of<'a>(folders: &'a [Folder], rooms: &[String]) -> Option<&'a Folder> {
    folders.iter().find(|folder| folder.rooms.iter().any(|room| rooms.contains(room)))
}

/// `folders` with `rooms` taken out of every folder.
pub fn removed(folders: &[Folder], rooms: &[String]) -> Vec<Folder> {
    folders
        .iter()
        .map(|folder| Folder { rooms: folder.rooms.iter().filter(|r| !rooms.contains(r)).cloned().collect(), ..folder.clone() })
        .collect()
}

/// `folders` with `rooms` (each once) moved to the end of the folder at `index`, out of any other.
pub fn moved(folders: &[Folder], index: usize, rooms: &[String]) -> Vec<Folder> {
    let mut distinct: Vec<String> = Vec::new();
    for room in rooms {
        if !distinct.contains(room) {
            distinct.push(room.clone());
        }
    }
    let mut folders = removed(folders, rooms);
    if let Some(folder) = folders.get_mut(index) {
        folder.rooms.extend(distinct);
    }
    folders
}

impl AccountDataType for Folders {
    const EVENT_SUFFIX: &'static str = "folders";

    fn parse(content: &Value) -> Self {
        let Some(entries) = content.get("folders").and_then(Value::as_array) else { return Folders::default() };
        let mut seen = HashSet::new();
        let folders = entries
            .iter()
            .filter_map(|entry| {
                let entry = entry.as_object()?;
                let id = text(entry.get("id"))?;
                let rooms = strings(entry.get("rooms"))
                    .into_iter()
                    .filter(|room| is_room_id(room))
                    // A room can only be in one folder.
                    .filter(|room| seen.insert(room.to_string()))
                    .map(str::to_owned)
                    .collect();
                Some(Folder {
                    id,
                    name: text(entry.get("name")).unwrap_or_default(),
                    rooms,
                    muted: boolean(entry.get("muted")).unwrap_or(false),
                    pinned: boolean(entry.get("pinned")).unwrap_or(false),
                })
            })
            .collect();
        Folders { folders }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of a folder are kept from the previous folder with the same id.
        let before: HashMap<String, Map<String, Value>> = previous
            .get("folders")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|entry| Some((text(entry.get("id"))?, entry.as_object()?.clone())))
            .collect();
        let entries = self.folders.iter().map(|folder| {
            let base = before.get(&folder.id).cloned().unwrap_or_default();
            overlay(
                base,
                [
                    ("id", Some(json!(folder.id))),
                    ("name", Some(json!(folder.name))),
                    ("rooms", Some(json!(folder.rooms))),
                    ("muted", Some(json!(folder.muted))),
                    ("pinned", folder.pinned.then_some(json!(true))),
                ],
            )
        });
        overlay(object(previous), [("folders", Some(Value::Array(entries.collect())))])
    }
}

/// Replaces the chats of `list` that are in `folders` with one entry per folder, made by `folder_entry` from the
/// folder's chats, in the place of its first chat. Folders with no chat in the list are left out. `room_ids` gives a
/// chat's rooms.
pub fn grouped_into_folders<T>(
    list: Vec<T>,
    folders: &[Folder],
    room_ids: impl Fn(&T) -> Vec<String>,
    folder_entry: impl Fn(&Folder, Vec<T>) -> T,
) -> Vec<T> {
    if folders.iter().all(|f| f.rooms.is_empty()) {
        return list;
    }
    // The first folder (in list order) holding any of a chat's rooms, like `folder_of`, found by room instead of
    // searching every folder for every chat.
    let mut first_folder_of_room: HashMap<&str, usize> = HashMap::new();
    for (index, folder) in folders.iter().enumerate() {
        for room in &folder.rooms {
            first_folder_of_room.entry(room).or_insert(index);
        }
    }
    let folder_of_chat: Vec<Option<usize>> = list
        .iter()
        .map(|chat| room_ids(chat).iter().filter_map(|room| first_folder_of_room.get(room.as_str()).copied()).min())
        .collect();

    enum Slot<T> {
        Chat(T),
        Folder(usize),
    }
    let mut chats_by_folder: HashMap<usize, Vec<T>> = HashMap::new();
    let mut slots = Vec::new();
    for (chat, folder) in list.into_iter().zip(folder_of_chat) {
        match folder {
            None => slots.push(Slot::Chat(chat)),
            Some(folder) => {
                let chats = chats_by_folder.entry(folder).or_default();
                if chats.is_empty() {
                    slots.push(Slot::Folder(folder));
                }
                chats.push(chat);
            }
        }
    }
    slots
        .into_iter()
        .map(|slot| match slot {
            Slot::Chat(chat) => chat,
            Slot::Folder(index) => folder_entry(&folders[index], chats_by_folder.remove(&index).unwrap_or_default()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";
    const C: &str = "!c:example.com";
    const D: &str = "!d:example.com";

    fn s(id: &str) -> String {
        id.to_owned()
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|i| s(i)).collect()
    }

    fn work() -> Folder {
        Folder { id: s("work"), name: s("Work"), rooms: ids(&[A, B]), ..Folder::default() }
    }

    fn family() -> Folder {
        Folder { id: s("family"), name: s("Family"), rooms: ids(&[C]), ..Folder::default() }
    }

    fn with_rooms(folder: Folder, rooms: &[&str]) -> Folder {
        Folder { rooms: ids(rooms), ..folder }
    }

    #[test]
    fn moving_chats_into_a_folder_takes_them_out_of_any_other() {
        let result = moved(&[work(), family()], 1, &ids(&[B, D]));
        assert_eq!(result, vec![with_rooms(work(), &[A]), with_rooms(family(), &[C, B, D])]);
    }

    #[test]
    fn removing_chats_leaves_the_folder() {
        assert_eq!(removed(&[work()], &ids(&[A, B])), vec![with_rooms(work(), &[])]);
    }

    #[test]
    fn a_chats_folder_is_found_by_any_of_its_rooms() {
        let folders = [work(), family()];
        assert_eq!(folder_of(&folders, &ids(&[D, C])), Some(&family()));
        assert_eq!(folder_of(&folders, &ids(&[D])), None);
    }

    fn sample() -> Vec<Folder> {
        let family = Folder { muted: true, pinned: true, ..family() };
        let empty = Folder { id: s("empty"), name: s("Empty \"quoted\""), ..Folder::default() };
        vec![work(), family, empty]
    }

    #[test]
    fn folders_survive_being_stored() {
        let folders = Folders { folders: sample() };
        assert_eq!(Folders::parse(&folders.write(&Value::Null)), folders);
    }

    #[test]
    fn bad_stored_data_is_ignored() {
        assert!(Folders::parse(&json!("not json")).folders.is_empty());
        assert!(Folders::parse(&json!({"folders": [{"name": "No id"}, 3]})).folders.is_empty());
        // A room in two folders only counts in the first.
        let twice = json!({"folders": [
            {"id": "1", "name": "One", "rooms": [A]},
            {"id": "2", "name": "Two", "rooms": [A, B]},
        ]});
        let one = Folder { id: s("1"), name: s("One"), rooms: ids(&[A]), ..Folder::default() };
        let two = Folder { id: s("2"), name: s("Two"), rooms: ids(&[B]), ..Folder::default() };
        assert_eq!(Folders::parse(&twice).folders, vec![one, two]);
    }

    #[test]
    fn chats_in_folders_are_replaced_by_one_entry_per_folder_where_its_first_chat_was() {
        let list = vec![ids(&[D]), ids(&[B]), ids(&[C]), ids(&[A])];
        let grouped = grouped_into_folders(list, &[work(), family()], |chat| chat.clone(), |folder, chats| {
            let mut entry = vec![format!("!{}:x.y", folder.id)];
            entry.extend(chats.into_iter().flatten());
            entry
        });
        assert_eq!(grouped, vec![ids(&[D]), ids(&["!work:x.y", B, A]), ids(&["!family:x.y", C])]);
    }

    #[test]
    fn without_folders_the_list_is_unchanged() {
        let list = vec![ids(&[A]), ids(&[B])];
        let same = grouped_into_folders(list.clone(), &[], |chat| chat.clone(), |_, _| panic!("no folders"));
        assert_eq!(same, list);
    }

    #[test]
    fn a_malformed_entry_is_skipped_and_a_malformed_event_reads_as_empty() {
        for content in [json!(null), json!(7), json!({"folders": "x"}), json!({"folders": {"id": "1"}})] {
            assert_eq!(Folders::parse(&content), Folders::default());
        }
        let parsed = Folders::parse(&json!({"folders": [null, "x", {"id": "ok", "rooms": [A, 3, "nope"], "muted": "true"}]}));
        assert_eq!(parsed.folders, vec![Folder { id: s("ok"), rooms: ids(&[A]), muted: true, ..Folder::default() }]);
    }

    #[test]
    fn writing_keeps_unknown_keys_on_the_top_level_and_on_folders_with_the_same_id() {
        let previous = json!({
            "future": 1,
            "folders": [
                {"id": "work", "name": "Old", "rooms": [], "muted": false, "colour": "red", "pinned": true},
                {"id": "gone", "name": "Gone", "extra": 1},
            ],
        });
        let mut folders = Folders::parse(&previous);
        folders.delete("gone");
        folders.set_pinned("work", false);
        folders.rename("work", "  New ");
        folders.create_with_id("fresh", "Fresh", &ids(&[A]));
        assert_eq!(
            folders.write(&previous),
            json!({
                "future": 1,
                "folders": [
                    {"id": "work", "name": "New", "rooms": [], "muted": false, "colour": "red"},
                    {"id": "fresh", "name": "Fresh", "rooms": [A], "muted": false},
                ],
            })
        );
    }

    #[test]
    fn pinned_is_written_only_when_true_and_muted_always() {
        let written = Folders { folders: sample() }.write(&Value::Null);
        assert_eq!(written["folders"][0].get("pinned"), None);
        assert_eq!(written["folders"][0]["muted"], json!(false));
        assert_eq!(written["folders"][1]["pinned"], json!(true));
    }

    #[test]
    fn the_operations_edit_the_list() {
        let mut folders = Folders::default();
        let id = folders.create(" Family ", &ids(&[A, A, B]));
        assert_eq!(folders.folders[0].name, "Family");
        assert_eq!(folders.folders[0].rooms, ids(&[A, B]));
        folders.create_with_id("work", "Work", &[]);
        folders.add("work", &ids(&[B, C]));
        folders.add("nope", &ids(&[D]));
        assert_eq!(folders.folders[0].rooms, ids(&[A]));
        assert_eq!(folders.folders[1].rooms, ids(&[B, C]));
        folders.set_muted(&id, true);
        folders.remove(&ids(&[A]));
        assert!(folders.folders[0].muted && folders.folders[0].rooms.is_empty());
        assert_eq!(folders.folder_of(&ids(&[C])).map(|f| f.id.as_str()), Some("work"));
        folders.delete(&id);
        assert_eq!(folders.folders.len(), 1);
    }

    #[test]
    fn room_version_12_ids_without_a_server_are_accepted() {
        let parsed = Folders::parse(&json!({"folders": [{"id": "1", "rooms": ["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", A]}]}));
        assert_eq!(parsed.folders[0].rooms, ids(&["!9HckExl6TB-EudkH-sEoqlb0jHGNC5zRJaHKFk9O940", A]));
    }
}
