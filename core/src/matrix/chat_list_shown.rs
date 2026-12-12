//! What the UI last got of the chat list, so each [`CoreEvent::ChatList`] carries only what changed: diffs of the
//! rows, the pinned chats only when they changed, and a folder's chats only when they changed.
//!
//! On the wire a folder row's [`FolderRow::chats`] is left empty (and so not serialized); its chats come in the
//! event's `folder_chats`, by folder id, the first time and whenever they change. The UI keeps the last ones of each
//! folder and puts them back into the folder rows (`ui/src/lib/chatListWire.ts`).

use std::collections::{BTreeMap, HashMap, HashSet};

use tracing::warn;

use crate::diff::{self, ListDiff};
use crate::events::CoreEvent;
use crate::omnia::arrange::{self, ChatRow};

#[derive(Default)]
pub(super) struct ChatListShown {
    sent: bool,
    seq: u64,
    /// The rows and pinned chats as sent: folder rows without their chats.
    rows: Vec<ChatRow>,
    pinned: Vec<ChatRow>,
    /// Each folder's chats as last sent, by folder id (folders in the rows or the pinned chats).
    folder_chats: HashMap<String, Vec<ChatRow>>,
    unread_total: u64,
    networks: Vec<&'static str>,
}

impl ChatListShown {
    pub(super) fn update(&mut self, new: arrange::Arranged) -> Option<CoreEvent> {
        let mut folder_chats = HashMap::new();
        let rows = strip_folders(new.rows, &mut folder_chats);
        let pinned = strip_folders(new.pinned, &mut folder_chats);
        let networks: Vec<&'static str> = new.networks.iter().map(|n| n.bridge()).collect();
        if self.sent
            && rows == self.rows
            && pinned == self.pinned
            && folder_chats == self.folder_chats
            && new.unread_total == self.unread_total
            && networks == self.networks
        {
            return None;
        }
        let mut seen = HashSet::new();
        let repeated: Vec<&str> = rows.iter().filter(|r| !seen.insert(&r.id)).map(|r| r.id.as_str()).collect();
        if !repeated.is_empty() {
            warn!("The arranged chat list has rows more than once: {repeated:?}");
        }
        let full = !self.sent;
        let diffs = if full { vec![ListDiff::Reset { values: rows.clone() }] } else { diff::keyed(&self.rows, &rows, |r| r.id.clone()) };
        let pinned_out = (full || pinned != self.pinned).then(|| pinned.clone());
        let changed: BTreeMap<String, Vec<ChatRow>> = folder_chats
            .iter()
            .filter(|(id, chats)| full || self.folder_chats.get(*id) != Some(*chats))
            .map(|(id, chats)| (id.clone(), chats.clone()))
            .collect();
        self.seq += 1;
        let event = CoreEvent::ChatList {
            seq: self.seq,
            diffs,
            length: rows.len(),
            pinned: pinned_out,
            folder_chats: (!changed.is_empty()).then_some(changed),
            unread_total: new.unread_total,
            networks: networks.clone(),
        };
        self.sent = true;
        self.rows = rows;
        self.pinned = pinned;
        self.folder_chats = folder_chats;
        self.unread_total = new.unread_total;
        self.networks = networks;
        Some(event)
    }

    /// The next event sends the whole list, the pinned chats and every folder's chats (keeping the count going, so
    /// the UI sees it follows on).
    pub(super) fn resend(&mut self) {
        self.sent = false;
    }
}

/// `rows` with each folder row's chats taken out into `chats` (by folder id).
fn strip_folders(rows: Vec<ChatRow>, chats: &mut HashMap<String, Vec<ChatRow>>) -> Vec<ChatRow> {
    rows.into_iter()
        .map(|mut row| {
            if let Some(folder) = row.folder.as_mut() {
                chats.insert(folder.id.clone(), std::mem::take(&mut folder.chats));
            }
            row
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::arrange::{Arranged, FolderRow, FOLDER_ROW_PREFIX};

    fn chat(id: &str) -> ChatRow {
        ChatRow { id: id.into(), room_id: id.into(), name: id.into(), ..ChatRow::default() }
    }

    fn folder(id: &str, chats: &[ChatRow]) -> ChatRow {
        ChatRow {
            id: format!("{FOLDER_ROW_PREFIX}{id}"),
            room_id: chats[0].room_id.clone(),
            name: id.into(),
            folder: Some(FolderRow { id: id.into(), chat_count: chats.len(), chats: chats.to_vec() }),
            ..ChatRow::default()
        }
    }

    fn arranged(rows: Vec<ChatRow>, pinned: Vec<ChatRow>) -> Arranged {
        Arranged { rows, pinned, ..Arranged::default() }
    }

    struct Sent {
        diffs: Vec<ListDiff<ChatRow>>,
        pinned: Option<Vec<ChatRow>>,
        folder_chats: Option<BTreeMap<String, Vec<ChatRow>>>,
        json: serde_json::Value,
    }

    fn sent(event: Option<CoreEvent>) -> Sent {
        let event = event.expect("an event");
        let json = serde_json::to_value(&event).unwrap();
        match event {
            CoreEvent::ChatList { diffs, pinned, folder_chats, .. } => Sent { diffs, pinned, folder_chats, json },
            other => panic!("not a chat list: {other:?}"),
        }
    }

    fn folder_ids(s: &Sent) -> Vec<&str> {
        s.folder_chats.as_ref().map(|m| m.keys().map(String::as_str).collect()).unwrap_or_default()
    }

    #[test]
    fn first_event_sends_everything_and_folder_rows_without_their_chats() {
        let mut shown = ChatListShown::default();
        let first = sent(shown.update(arranged(vec![chat("!a"), folder("fam", &[chat("!mum"), chat("!dad")])], vec![chat("!p")])));
        let ListDiff::Reset { values } = &first.diffs[0] else { panic!("not a reset") };
        assert_eq!(values.len(), 2);
        assert!(values[1].folder.as_ref().unwrap().chats.is_empty());
        assert_eq!(first.pinned.as_ref().unwrap()[0].id, "!p");
        assert_eq!(folder_ids(&first), ["fam"]);
        assert_eq!(first.folder_chats.as_ref().unwrap()["fam"].len(), 2);
        // On the wire the folder row has no `chats`, and the chats come once, under `folderChats`.
        let row = &first.json["diffs"][0]["values"][1]["folder"];
        assert_eq!(row["chatCount"], 2);
        assert!(row.get("chats").is_none());
        assert_eq!(first.json["folderChats"]["fam"][0]["id"], "!mum");
        assert_eq!(first.json["pinned"][0]["id"], "!p");
    }

    #[test]
    fn unchanged_pinned_and_folder_chats_are_left_out() {
        let mut shown = ChatListShown::default();
        let fam = folder("fam", &[chat("!mum")]);
        shown.update(arranged(vec![chat("!a"), fam.clone()], vec![chat("!p")]));
        let next = sent(shown.update(arranged(vec![chat("!a"), fam, chat("!b")], vec![chat("!p")])));
        assert!(next.pinned.is_none());
        assert!(next.folder_chats.is_none());
        assert!(next.json.get("pinned").is_none());
        assert!(next.json.get("folderChats").is_none());
        assert!(matches!(next.diffs.as_slice(), [ListDiff::PushBack { value } | ListDiff::Insert { value, .. }] if value.id == "!b"));
    }

    #[test]
    fn the_same_list_again_sends_nothing() {
        let mut shown = ChatListShown::default();
        let list = || arranged(vec![chat("!a"), folder("fam", &[chat("!mum")])], vec![chat("!p")]);
        shown.update(list());
        assert!(shown.update(list()).is_none());
    }

    #[test]
    fn changed_pinned_chats_are_sent_whole() {
        let mut shown = ChatListShown::default();
        shown.update(arranged(vec![chat("!a")], vec![chat("!p")]));
        let next = sent(shown.update(arranged(vec![chat("!a")], vec![chat("!p"), chat("!q")])));
        assert_eq!(next.pinned.unwrap().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["!p", "!q"]);
        assert!(next.diffs.is_empty());
        let next = sent(shown.update(arranged(vec![chat("!a")], vec![])));
        assert_eq!(next.pinned, Some(vec![]));
        assert_eq!(next.json["pinned"], serde_json::json!([]));
    }

    #[test]
    fn only_folders_whose_chats_changed_are_sent() {
        let mut shown = ChatListShown::default();
        let work = folder("work", &[chat("!boss")]);
        shown.update(arranged(vec![folder("fam", &[chat("!mum")]), work.clone()], vec![]));
        let mut mum = chat("!mum");
        mum.unread = 3;
        // The folder row itself is the same (a muted folder's counts don't change), so no row diff; only its chats.
        let next = sent(shown.update(arranged(vec![folder("fam", &[mum]), work], vec![])));
        assert!(next.diffs.is_empty());
        assert_eq!(folder_ids(&next), ["fam"]);
        assert_eq!(next.folder_chats.unwrap()["fam"][0].unread, 3);
    }

    #[test]
    fn a_pinned_folder_chats_change_without_resending_pinned() {
        let mut shown = ChatListShown::default();
        shown.update(arranged(vec![chat("!a")], vec![folder("pin", &[chat("!p1")])]));
        let next = sent(shown.update(arranged(vec![chat("!a")], vec![folder("pin", &[chat("!p1"), chat("!p2")])])));
        // The folder row's count changed, so the pinned chats are sent too; their folder row still carries no chats.
        assert!(next.pinned.as_ref().unwrap()[0].folder.as_ref().unwrap().chats.is_empty());
        assert_eq!(next.folder_chats.unwrap()["pin"].len(), 2);
    }

    #[test]
    fn a_removed_folder_is_sent_again_when_it_comes_back() {
        let mut shown = ChatListShown::default();
        let fam = folder("fam", &[chat("!mum")]);
        shown.update(arranged(vec![chat("!a"), fam.clone()], vec![]));
        let gone = sent(shown.update(arranged(vec![chat("!a")], vec![])));
        assert!(gone.folder_chats.is_none());
        assert!(matches!(gone.diffs.as_slice(), [ListDiff::Remove { index: 1 } | ListDiff::PopBack | ListDiff::Truncate { length: 1 }]));
        let back = sent(shown.update(arranged(vec![chat("!a"), fam], vec![])));
        assert_eq!(folder_ids(&back), ["fam"]);
    }

    #[test]
    fn a_resend_sends_the_whole_list_pinned_and_every_folder() {
        let mut shown = ChatListShown::default();
        let list = || arranged(vec![chat("!a"), folder("fam", &[chat("!mum")]), folder("work", &[chat("!boss")])], vec![chat("!p")]);
        shown.update(list());
        shown.resend();
        let again = sent(shown.update(list()));
        assert!(matches!(again.diffs.as_slice(), [ListDiff::Reset { values }] if values.len() == 3));
        assert_eq!(again.pinned.as_ref().unwrap()[0].id, "!p");
        assert_eq!(folder_ids(&again), ["fam", "work"]);
        assert_eq!(again.json["seq"], 2);
    }
}
