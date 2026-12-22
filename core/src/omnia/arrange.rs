//! The chat list as omnia shows it: port of `emitArranged` in omnia-android's `RoomListDataSource`.
//!
//! Every room is loaded; this turns them into the rows of the current view. Merged chats become one row, chat names
//! and photos are overridden, archived chats are left out of the inbox (and are all the Archive view shows), hidden
//! chats and folders show only in the Hidden view, chats in a folder become the folder's row in the inbox, the network
//! filter applies, and rows are sorted like Beeper: pinned first, low priority last, otherwise newest message first.
//! In the inbox, pinned chats are taken out to be drawn as circles above the list.
//!
//! Pure: the Matrix side builds one [`ChatRow`] per room and hands in a [`Settings`] snapshot.

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;

use super::archived::{self, Archived};
use super::chat_overrides::ChatOverrides;
use super::display_names;
use super::folders::{Folder, Folders, grouped_into_folders};
use super::hidden::{Hidden, HiddenIndex};
use super::merge_suggestions::merge_keys;
use super::merged_chats::{MergedChats, combined_by_merged_chats};
use super::network::Network;
use super::reels;
use super::reminders::{Reminders, SnoozeAction, snooze_action, snooze_of};
use super::room_list_order::sorted_by_priority_then_latest_message;
use super::message_times::NO_MESSAGE;
use super::people::{Person, grouped_into_people};
use super::contacts::Contacts;
use super::rooms::RoomMap;
use super::whatsapp_stories;

/// Where a folder row's id starts; the rest is the folder's id.
pub const FOLDER_ROW_PREFIX: &str = "omnia_folder_";

/// The latest message shown under a chat's name.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub sender: String,
    pub own: bool,
    pub text: String,
}

/// A folder's row: which folder, how many of the view's chats are in it, and those chats, in the order the list puts
/// chats in (pinned first, low priority last, newest message first), so the UI can open the folder in place.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRow {
    pub id: String,
    pub chat_count: usize,
    /// Empty (and not serialized) in the chat list's events, which send a folder's chats separately and only when
    /// they change (`CoreEvent::ChatList`'s `folder_chats`). A folder row always has chats otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chats: Vec<ChatRow>,
}

/// One row of the chat list: a chat (one room, or a merged chat) or a folder.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatRow {
    /// The row's key: the (main) room's id, or [`FOLDER_ROW_PREFIX`] and the folder's id.
    pub id: String,
    /// The room the row opens: the main room of a merged chat; a folder's latest chat.
    pub room_id: String,
    /// A merged chat's other rooms.
    pub merged_room_ids: Vec<String>,
    pub name: String,
    /// An `mxc://` URL.
    pub avatar: Option<String>,
    pub network: Option<Network>,
    /// Every network of a merged chat or a folder's chats.
    pub merged_networks: Vec<Network>,
    /// The room's people as far as known (its heroes), for merge suggestions. Not sent to the UI.
    #[serde(skip)]
    pub heroes: Vec<String>,
    pub is_dm: bool,
    /// A one-to-one chat with a person (a DM, or a bridged chat with one person and the bot; not a bot's own chat, a
    /// space or a group): what the People view lists. Not sent to the UI.
    #[serde(skip)]
    pub is_person: bool,
    pub invited: bool,
    /// Matrix's favourite tag: pinned.
    pub pinned: bool,
    pub low_priority: bool,
    pub muted: bool,
    pub unread: u64,
    pub mentions: u64,
    pub notifications: u64,
    pub marked_unread: bool,
    pub preview: Option<Preview>,
    /// When the latest *message* was sent (ms): what the list is sorted by. Joins and bridge housekeeping don't count.
    pub latest_message: Option<i64>,
    /// Archived and with no newer message: in the Archive view only.
    pub archived: bool,
    pub reminder_at: Option<i64>,
    /// Snoozed and not back yet (the chat menu says "Snoozed until"): the reminder's time is when it comes back.
    pub snoozed: bool,
    pub folder: Option<FolderRow>,
    /// The verification code the latest message is, if it is one (see [`super::verification_codes`]); the row offers
    /// to copy it. Set when arranging.
    pub code: Option<String>,
    /// That code comes from a business or a service, not a person: the chat is in Codes even if the user wrote in it.
    /// Set when arranging. Not sent to the UI.
    #[serde(skip)]
    pub code_is_automated: bool,
    /// In the People view: the person this row stands for, with their chats on every network.
    pub person: Option<Person>,
}

impl ChatRow {
    /// Every room of the row (a merged chat's too).
    pub fn room_ids(&self) -> Vec<String> {
        let mut ids = self.merged_room_ids.clone();
        ids.push(self.room_id.clone());
        ids
    }
}

/// The views of the side rail (the phone's Spaces sheet). A network's view is the inbox with the network filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum View {
    #[default]
    Inbox,
    Archive,
    Reminders,
    SendLater,
    Requests,
    LowPriority,
    Hidden,
    /// Chats whose latest message is a verification code, kept out of the inbox.
    Codes,
    /// One entry per person across networks, a unified contact (see [`super::people`]).
    People,
}

/// The filter chips above the list (Element's, with "Rooms" called Groups). Several can be on; a chat has to match
/// all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ListFilter {
    /// Something unread: messages, mentions or marked unread.
    Unread,
    /// Direct chats.
    People,
    /// Group chats.
    Groups,
    /// Pinned (Matrix's favourite tag).
    Favourites,
}

impl ListFilter {
    fn matches(self, chat: &ChatRow) -> bool {
        match self {
            ListFilter::Unread => chat.unread > 0 || chat.mentions > 0 || chat.notifications > 0 || chat.marked_unread,
            ListFilter::People => chat.is_dm,
            ListFilter::Groups => !chat.is_dm,
            ListFilter::Favourites => chat.pinned,
        }
    }
}

/// What the user picked: the view, the network filter, the filter chips and the open folder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Selection {
    pub view: View,
    pub network: Option<Network>,
    pub filters: Vec<ListFilter>,
    pub open_folder: Option<String>,
}

impl Selection {
    /// A network or a chip is on: the list shows every matching chat flat (out of folders, pinned in the list).
    fn filtered(&self) -> bool {
        self.network.is_some() || !self.filters.is_empty()
    }
}

/// The synced settings the list depends on.
#[derive(Clone, Copy)]
pub struct Settings<'a> {
    pub archived: &'a Archived,
    pub hidden: &'a Hidden,
    pub folders: &'a Folders,
    pub merged: &'a MergedChats,
    pub overrides: &'a ChatOverrides,
    pub reminders: &'a Reminders,
    pub rooms: &'a RoomMap,
    /// The soonest message waiting to be sent later, by room.
    pub send_later: &'a HashMap<String, i64>,
    /// Bridged Telegram discussion groups' rooms, each to its channel's room.
    pub linked_groups: &'a HashMap<String, String>,
    /// The rooms the user has sent a message in: a chat there is only a code chat if the code is a business's.
    pub sent_in: &'a std::collections::HashSet<String>,
    /// The time now (ms), for snoozes: one that isn't due hides its chat, one that is brings it back.
    pub now: i64,
    /// The user's corrections to who is who in People.
    pub contacts: &'a Contacts,
}

/// The arranged list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arranged {
    /// Pinned chats, drawn as circles above the list (inbox only, with no filter or open folder).
    pub pinned: Vec<ChatRow>,
    pub rows: Vec<ChatRow>,
    /// Unread notifications of the inbox's chats (not hidden or archived ones), for the title bar, rail, tray and
    /// taskbar.
    pub unread_total: u64,
    /// The networks that have chats, for the filters.
    pub networks: Vec<Network>,
    /// Snoozes that came due or ended, for the caller to act on (kept out of the UI's view of the list).
    pub snooze_actions: Vec<SnoozeAction>,
}

/// Arranges `rooms` (one row per room, as the SDK has them) for `selection`.
pub fn arrange(rooms: Vec<ChatRow>, settings: Settings<'_>, selection: &Selection) -> Arranged {
    // The WhatsApp bridge's status room is shown as Stories, not as a chat.
    let rooms: Vec<ChatRow> = rooms
        .into_iter()
        .filter(|r| !whatsapp_stories::is_status_room(&r.name, r.network, false, r.folder.is_some()))
        .collect();
    let rooms = with_server_facts(rooms, settings.rooms);
    let folders = &settings.folders.folders;
    let hidden = HiddenIndex::new(settings.hidden, folders);
    let tucked = tucked_groups(&rooms, settings.linked_groups, folders);
    let networks: Vec<Network> =
        rooms.iter().filter_map(|r| r.network).collect::<BTreeSet<_>>().into_iter().collect();

    let network = selection.network;
    let now = settings.now;
    // Snoozed chats are left out of every list but Reminders until their time, then come back at the top, marked
    // unread, until read. A merged chat's snooze, archive and reminder can be on any of its rooms.
    let mut snoozed: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut snooze_actions: Vec<SnoozeAction> = Vec::new();
    let chats: Vec<ChatRow> = combined_by_merged_chats(rooms, &settings.merged.chats, |r| r.room_id.clone(), merged)
        .into_iter()
        .map(|mut chat| {
            let ids = chat.room_ids();
            if let Some(snooze) = snooze_of(settings.reminders, &ids) {
                let has_new = chat.unread > 0 || chat.mentions > 0 || chat.notifications > 0 || chat.marked_unread;
                snooze_actions.extend(snooze_action(settings.reminders, &ids, chat.latest_message, has_new, now));
                if snooze.hides_chat(chat.latest_message, now) {
                    snoozed.insert(chat.room_id.clone());
                } else if snooze.returned || snooze.at <= now {
                    chat.latest_message = Some(chat.latest_message.unwrap_or(0).max(snooze.at));
                }
                chat.snoozed = !snooze.returned;
            }
            let archived_at = ids.iter().filter_map(|id| settings.archived.rooms.get(id)).max().copied();
            chat.archived = archived::is_hidden(archived_at, chat.latest_message);
            chat.reminder_at = ids.iter().filter_map(|id| settings.reminders.reminders.get(id)).map(|r| r.at).min();
            chat.code = verification_code(&chat);
            chat.code_is_automated = chat.code.is_some() && is_code_automated(&chat);
            with_override(chat, settings.overrides)
        })
        .collect();
    let in_folders: std::collections::HashSet<&str> = folders.iter().flat_map(|f| f.rooms.iter().map(String::as_str)).collect();
    // A chat whose latest message is a verification code is only in Codes, unless it looks like a real conversation: the
    // user wrote in it, pinned it or put it in a folder, and the code isn't a business's or a service's (owner,
    // 2026-12-22). The next message that isn't a code brings it back.
    let in_codes = |c: &ChatRow| {
        c.code.is_some()
            && (c.code_is_automated
                || !c.pinned && !c.room_ids().iter().any(|id| in_folders.contains(id.as_str()) || settings.sent_in.contains(id)))
    };
    // Only the inbox's chats count: not hidden or archived ones or those in Codes, and a tucked discussion group's
    // unreads show on its channel's Discuss button.
    let unread_total = chats
        .iter()
        .filter(|c| !c.archived && !hidden.is_hidden(&c.room_ids()) && !tucked.contains(&c.room_id) && !in_codes(c))
        .map(|c| c.notifications)
        .sum();
    let chats: Vec<ChatRow> = chats
        .into_iter()
        .filter(|chat| network.is_none() || chat.network == network || chat.merged_networks.iter().any(|n| Some(*n) == network))
        .filter(|chat| selection.filters.iter().all(|f| f.matches(chat)))
        .collect();

    let open_folder = selection.open_folder.as_ref().and_then(|id| folders.iter().find(|f| &f.id == id));
    let view = selection.view;
    let shown: Vec<ChatRow> = match view {
        // Chats with a reminder, soonest first, wherever they are (archived, hidden or in a folder).
        View::Reminders => {
            let mut shown: Vec<ChatRow> = chats.into_iter().filter(|c| c.reminder_at.is_some()).collect();
            shown.sort_by_key(|c| c.reminder_at);
            shown
        }
        // Chats with messages waiting to be sent later, soonest first, wherever they are.
        View::SendLater => {
            let mut shown: Vec<(i64, ChatRow)> = chats
                .into_iter()
                .filter_map(|c| c.room_ids().iter().filter_map(|id| settings.send_later.get(id)).min().copied().map(|at| (at, c)))
                .collect();
            shown.sort_by_key(|(at, _)| *at);
            shown.into_iter().map(|(_, c)| c).collect()
        }
        _ if open_folder.is_some() => {
            let rooms = &open_folder.unwrap().rooms;
            chats
                .into_iter()
                .filter(|c| !c.archived && !snoozed.contains(&c.room_id) && !in_codes(c) && c.room_ids().iter().any(|id| rooms.contains(id)))
                .collect()
        }
        // Hidden chats and folders only show here, archived or not.
        View::Hidden => grouped_into_folders(
            chats.into_iter().filter(|c| hidden.is_hidden(&c.room_ids())).collect(),
            folders,
            ChatRow::room_ids,
            folder_row,
        ),
        // Chats whose latest message is a verification code (they're left out of the inbox).
        View::Codes => chats.into_iter().filter(|c| in_codes(c) && !c.archived && !hidden.is_hidden(&c.room_ids())).collect(),
        // One entry per person, their chats on every network together (already newest first).
        View::People => grouped_into_people(
            chats.into_iter().filter(|c| c.is_person && !c.invited && !hidden.is_hidden(&c.room_ids())).collect(),
            settings.contacts,
        ),
        View::Requests => chats.into_iter().filter(|c| c.invited && !hidden.is_hidden(&c.room_ids())).collect(),
        View::LowPriority => chats
            .into_iter()
            .filter(|c| {
                c.low_priority
                    && !c.archived
                    && !snoozed.contains(&c.room_id)
                    && !hidden.is_hidden(&c.room_ids())
                    && !tucked.contains(&c.room_id)
                    && !in_codes(c)
            })
            .collect(),
        View::Inbox | View::Archive => {
            let archived_only = view == View::Archive;
            let shown: Vec<ChatRow> = chats
                .into_iter()
                .filter(|c| {
                    c.archived == archived_only && !snoozed.contains(&c.room_id) && !hidden.is_hidden(&c.room_ids()) && !tucked.contains(&c.room_id)
                })
                // A chat in Codes is only there.
                .filter(|c| view != View::Inbox || !in_codes(c))
                .collect();
            // Filtered lists show every matching chat, in a folder or not.
            if selection.filtered() || archived_only { shown } else { grouped_into_folders(shown, folders, ChatRow::room_ids, folder_row) }
        }
    };

    let sorted = if matches!(view, View::Reminders | View::SendLater | View::People) {
        shown
    } else {
        sorted_by_priority_then_latest_message(
            shown,
            |c| if c.pinned { 0 } else if c.low_priority { 2 } else { 1 },
            |c| c.latest_message,
        )
    };

    // In the inbox, pinned chats and pinned folders are circles above the list, like Beeper (a pinned folder sorts
    // with the pinned chats at the top of other lists).
    let show_pinned = open_folder.is_none() && view == View::Inbox && !selection.filtered();
    let (pinned, rows) = if show_pinned { sorted.into_iter().partition(|c| c.pinned) } else { (vec![], sorted) };
    Arranged { pinned, rows, unread_total, networks, snooze_actions }
}

/// The discussion groups the list leaves out: the chat list shows a bridged channel and its group as one entry, the
/// channel (the group opens from its Discuss button). A group is tucked when its channel is listed, it isn't pinned and
/// it isn't in a folder. (Port of omnia-android's `isTuckedGroup`.) They still show in search, a folder's view, Hidden
/// and `every_chat`.
fn tucked_groups(rooms: &[ChatRow], linked_groups: &HashMap<String, String>, folders: &[Folder]) -> std::collections::HashSet<String> {
    if linked_groups.is_empty() {
        return Default::default();
    }
    let listed: std::collections::HashSet<&str> = rooms.iter().map(|r| r.room_id.as_str()).collect();
    rooms
        .iter()
        .filter(|r| {
            !r.pinned
                && linked_groups.get(&r.room_id).is_some_and(|channel| listed.contains(channel.as_str()))
                && !folders.iter().any(|f| f.rooms.contains(&r.room_id))
        })
        .map(|r| r.room_id.clone())
        .collect()
}

/// Each room's network as omnia's server knows it (from the bridge's own state), else the guess from its members;
/// and its latest message time, the newer of the server's and what this client has seen (the server's room map is
/// rewritten at most every 2 minutes).
/// Every chat that isn't hidden or an invite, merged chats as one, with omnia's names and photos, newest message
/// first: what a picker (adding chats to a folder, forwarding) offers. The WhatsApp bridge's status room isn't a chat
/// to send to (it's the Stories), so it's left out.
pub fn every_chat(rooms: Vec<ChatRow>, settings: Settings<'_>) -> Vec<ChatRow> {
    let rooms: Vec<ChatRow> = rooms
        .into_iter()
        .filter(|r| !whatsapp_stories::is_status_room(&r.name, r.network, false, r.folder.is_some()))
        .collect();
    let rooms = with_server_facts(rooms, settings.rooms);
    let hidden = HiddenIndex::new(settings.hidden, &settings.folders.folders);
    let chats: Vec<ChatRow> = combined_by_merged_chats(rooms, &settings.merged.chats, |r| r.room_id.clone(), merged)
        .into_iter()
        .map(|chat| with_override(chat, settings.overrides))
        .filter(|chat| !chat.invited && !hidden.is_hidden(&chat.room_ids()))
        .collect();
    sorted_by_priority_then_latest_message(chats, |_| 0, |c| c.latest_message)
}

/// The person whose chats include `room` (any room of a merged chat), as the People view groups them: the open chat's
/// header shows their other chats as tabs in every view. `None` for a group, a bot's chat, a hidden chat or a chat the
/// grouping dropped as a duplicate on its network.
pub fn person_of(rooms: Vec<ChatRow>, settings: Settings<'_>, room: &str) -> Option<Person> {
    let selection = Selection { view: View::People, ..Default::default() };
    arrange(rooms, settings, &selection)
        .rows
        .into_iter()
        .find_map(|row| row.person.filter(|p| p.chats.iter().any(|c| c.room_ids.iter().any(|id| id == room))))
}

/// Lower case without accents, like the SDK's room name matching (omnia-android's `omniaNormalizedForSearch`).
pub fn normalized_for_search(text: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    use unicode_normalization::char::is_combining_mark;
    text.trim().nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().to_lowercase()
}

/// The chats whose name has `query` in it (any case or accents), newest first like [`every_chat`]: a room's own
/// name or the name omnia gave it, any of a merged chat's rooms. Hidden chats and invites aren't found. Borrows the
/// rows and copies only the found chats' rooms (each keystroke searches every room).
pub fn search_chats(rooms: &[ChatRow], settings: Settings<'_>, query: &str) -> Vec<ChatRow> {
    let query = normalized_for_search(query);
    if query.is_empty() {
        return Vec::new();
    }
    let fits = |name: &str| normalized_for_search(name).contains(&query);
    let found: BTreeSet<String> = rooms
        .iter()
        .filter(|r| {
            fits(&r.name) || settings.overrides.rooms.get(&r.room_id).and_then(|o| o.name.as_deref()).is_some_and(fits)
        })
        .map(|r| r.room_id.clone())
        .collect();
    if found.is_empty() {
        return Vec::new();
    }
    // A merged chat is found by any of its rooms, and is made from all of them.
    let mut wanted: BTreeSet<String> = found.clone();
    for id in &found {
        wanted.extend(settings.merged.rooms_merged_with(id));
    }
    let candidates: Vec<ChatRow> = rooms.iter().filter(|r| wanted.contains(&r.room_id)).cloned().collect();
    every_chat(candidates, settings).into_iter().filter(|chat| chat.room_ids().iter().any(|id| found.contains(id))).collect()
}

/// The chats the merge picker offers for `room`'s chat (port of omnia-android's `mergeCandidates`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeCandidates {
    /// The chat's rooms (just the one, if it isn't merged), main room first, each with omnia's name and photo.
    pub rooms: Vec<ChatRow>,
    /// Rooms that share a name or phone number with any of the chat's rooms ([`merge_keys`]), newest first.
    pub suggestions: Vec<ChatRow>,
    /// Every other room it can be merged with, newest first.
    pub others: Vec<ChatRow>,
}

/// What `room`'s chat can be merged with, matching `query` (in the name, any case). Rooms, not merged chats: picking
/// a room that is already merged brings its whole chat in. Invites aren't offered.
pub fn merge_candidates(rooms: Vec<ChatRow>, settings: Settings<'_>, room: &str, query: &str) -> MergeCandidates {
    let rooms: Vec<ChatRow> = with_server_facts(rooms, settings.rooms).into_iter().map(|r| with_override(r, settings.overrides)).collect();
    let chat_room_ids = Some(settings.merged.rooms_merged_with(room)).filter(|r| !r.is_empty()).unwrap_or_else(|| vec![room.to_owned()]);
    let keys_of = |r: &ChatRow| merge_keys(Some(&r.name), &r.heroes.iter().map(String::as_str).collect::<Vec<_>>());
    let chat_rooms: Vec<ChatRow> =
        chat_room_ids.iter().filter_map(|id| rooms.iter().find(|r| &r.room_id == id).cloned()).collect();
    let chat_keys: BTreeSet<String> = chat_rooms.iter().flat_map(keys_of).collect();
    let search = query.trim().to_lowercase();
    let candidates: Vec<ChatRow> = rooms
        .into_iter()
        .filter(|r| !chat_room_ids.contains(&r.room_id) && !r.invited && (search.is_empty() || r.name.to_lowercase().contains(&search)))
        .collect();
    let candidates = sorted_by_priority_then_latest_message(candidates, |_| 0, |c| c.latest_message.or(Some(i64::MIN)));
    let (suggestions, others) = candidates.into_iter().partition(|r| keys_of(r).iter().any(|k| chat_keys.contains(k)));
    MergeCandidates { rooms: chat_rooms, suggestions, others }
}

/// "Find chats to merge" for `rooms` (see [`super::merge_review`]): with omnia's names, the server's networks and message
/// times, leaving out hidden chats and the groups in `skipped`.
pub fn merge_review(rooms: Vec<ChatRow>, settings: Settings<'_>, skipped: &std::collections::HashSet<String>) -> Vec<super::merge_review::MergeGroup> {
    let rooms: Vec<ChatRow> = with_server_facts(rooms, settings.rooms).into_iter().map(|r| with_override(r, settings.overrides)).collect();
    let hidden = HiddenIndex::new(settings.hidden, &settings.folders.folders);
    // Hidden chats, and chats in hidden folders, are never offered.
    let hidden_rooms: std::collections::HashSet<String> =
        rooms.iter().filter(|r| hidden.is_hidden(std::slice::from_ref(&r.room_id))).map(|r| r.room_id.clone()).collect();
    super::merge_review::merge_review_groups(&rooms, settings.merged, &hidden_rooms, skipped)
}

/// `rooms` with each room once (its first row), and the rooms that were listed more than once. The SDK's room list
/// can list a room twice after a race in its updates (element-x-android#5031; the phone drops repeats the same way
/// before arranging), which showed one chat as two rows or two pinned circles.
pub fn without_repeated_rooms(rooms: Vec<ChatRow>) -> (Vec<ChatRow>, Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    let mut repeated = Vec::new();
    let rooms = rooms
        .into_iter()
        .filter(|r| {
            let first = seen.insert(r.room_id.clone());
            if !first && !repeated.contains(&r.room_id) {
                repeated.push(r.room_id.clone());
            }
            first
        })
        .collect();
    (rooms, repeated)
}

fn with_server_facts(rooms: Vec<ChatRow>, map: &RoomMap) -> Vec<ChatRow> {
    let (mut rooms, _) = without_repeated_rooms(rooms);
    if map.0.is_empty() {
        return rooms;
    }
    for room in &mut rooms {
        if let Some(facts) = map.get(&room.room_id) {
            if facts.network.is_some() {
                room.network = facts.network;
            }
            // Like the phone: a room the server knows without a message time has none (last on the list).
            let time = room.latest_message.unwrap_or(NO_MESSAGE).max(facts.last_message.unwrap_or(NO_MESSAGE));
            room.latest_message = Some(time);
        }
    }
    rooms
}

/// Keeps a shared reel's preview text matched to whether the chat list names its sender before it.
fn align_reel_preview(preview: &mut Preview, names_sender: bool) {
    if names_sender && preview.text == reels::REEL_PREVIEW_DM {
        preview.text = reels::REEL_PREVIEW_NAMED.to_owned();
    } else if !names_sender && preview.text == reels::REEL_PREVIEW_NAMED {
        preview.text = reels::REEL_PREVIEW_DM.to_owned();
    }
}

/// A merged chat's row from its rooms, main room first (omnia-android's `mergedWith`): the main room's name, pin and
/// low priority; the main room's photo, else the first other room's that has one (a Facebook chat without a picture
/// merged with the person's Instagram one shows the Instagram picture); the newest room's preview, time and network;
/// every room's unread counts.
fn merged(rooms: Vec<ChatRow>) -> ChatRow {
    let latest = rooms.iter().max_by_key(|r| r.latest_message.unwrap_or(i64::MIN)).cloned().expect("a merged chat has rooms");
    let mut main = rooms[0].clone();
    main.unread = rooms.iter().map(|r| r.unread).sum();
    main.mentions = rooms.iter().map(|r| r.mentions).sum();
    main.notifications = rooms.iter().map(|r| r.notifications).sum();
    main.marked_unread = rooms.iter().any(|r| r.marked_unread);
    main.avatar = rooms.iter().find_map(|r| r.avatar.clone());
    main.preview = latest.preview.map(|mut p| {
        if (main.is_dm || latest.is_dm) && !p.own {
            p.sender.clear();
        }
        let names_sender = p.own || !main.is_dm && !p.sender.is_empty();
        align_reel_preview(&mut p, names_sender);
        p
    });
    main.latest_message = latest.latest_message;
    main.network = latest.network.or(main.network);
    main.merged_room_ids = rooms.iter().map(|r| r.room_id.clone()).filter(|id| id != &main.room_id).collect();
    main.merged_networks = distinct(rooms.iter().filter_map(|r| r.network));
    main
}

/// The chat's omnia name and photo, if it has them (omnia-android's `withChatOverride`).
fn with_override(mut chat: ChatRow, overrides: &ChatOverrides) -> ChatRow {
    if let Some(o) = overrides.rooms.get(&chat.room_id) {
        if let Some(name) = &o.name {
            chat.name = name.clone();
            if let Some(p) = chat.preview.as_mut()
                && !p.own
                && display_names::is_named_after(&chat.name, &p.sender)
            {
                p.sender.clear();
                align_reel_preview(p, false);
            }
        }
        if let Some(avatar) = &o.avatar {
            chat.avatar = Some(avatar.clone());
        }
    }
    chat
}

/// A folder's row (omnia-android's `folderSummary`): its latest chat's preview prefixed with that chat's name, the
/// unread counts of its chats that aren't muted, muted if the folder is, and pinned (sorted with the pinned chats,
/// not drawn as a circle) if the folder is.
fn folder_row(folder: &Folder, chats: Vec<ChatRow>) -> ChatRow {
    let latest = chats.iter().max_by_key(|c| c.latest_message.unwrap_or(i64::MIN)).cloned().expect("a folder row has chats");
    let chat_count = chats.len();
    let not_muted: Vec<&ChatRow> = chats.iter().filter(|c| !c.muted).collect();
    ChatRow {
        id: format!("{FOLDER_ROW_PREFIX}{}", folder.id),
        room_id: latest.room_id.clone(),
        merged_room_ids: vec![],
        name: folder.name.clone(),
        avatar: None,
        network: None,
        merged_networks: distinct(chats.iter().flat_map(|c| c.network.into_iter().chain(c.merged_networks.iter().copied()))),
        heroes: vec![],
        is_dm: false,
        is_person: false,
        invited: false,
        pinned: folder.pinned,
        low_priority: false,
        muted: folder.muted,
        unread: not_muted.iter().map(|c| c.unread).sum(),
        mentions: not_muted.iter().map(|c| c.mentions).sum(),
        notifications: not_muted.iter().map(|c| c.notifications).sum(),
        marked_unread: not_muted.iter().any(|c| c.marked_unread),
        preview: latest.preview.map(|mut p| {
            align_reel_preview(&mut p, true);
            let text = if p.own {
                format!("{}: You: {}", latest.name, p.text)
            } else {
                format!("{}: {}", latest.name, p.text)
            };
            Preview { sender: String::new(), own: false, text }
        }),
        latest_message: latest.latest_message,
        archived: false,
        reminder_at: None,
        snoozed: false,
        folder: Some(FolderRow { id: folder.id.clone(), chat_count, chats: in_list_order(chats) }),
        code: None,
        code_is_automated: false,
        person: None,
    }
}

/// `chats` in the order of the list: pinned first, low priority last, otherwise newest message first.
fn in_list_order(chats: Vec<ChatRow>) -> Vec<ChatRow> {
    sorted_by_priority_then_latest_message(chats, |c| if c.pinned { 0 } else if c.low_priority { 2 } else { 1 }, |c| c.latest_message)
}

/// Whether the chat's code is a business's or a service's. Not in a group, or a chat merged across networks (a person).
fn is_code_automated(chat: &ChatRow) -> bool {
    chat.is_person
        && chat.merged_networks.len() < 2
        && chat.preview.as_ref().is_some_and(|p| super::verification_codes::is_automated(&chat.name, &p.text))
}

/// The code a chat's latest message is, if it is one: not for invites, not for a message that isn't text (a photo's
/// "Photo" preview has no code), and not for one the user sent (part of a conversation).
fn verification_code(chat: &ChatRow) -> Option<String> {
    if chat.invited {
        return None;
    }
    super::verification_codes::code_in(&chat.preview.as_ref().filter(|p| !p.own)?.text)
}

fn distinct(networks: impl Iterator<Item = Network>) -> Vec<Network> {
    let mut out = Vec::new();
    for n in networks {
        if !out.contains(&n) {
            out.push(n);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::chat_overrides::ChatOverride;
    use crate::omnia::reminders::Reminder;
    use crate::omnia::rooms::RoomFacts;

    fn room(id: &str, at: i64) -> ChatRow {
        ChatRow {
            id: id.into(),
            room_id: id.into(),
            name: id.trim_start_matches('!').into(),
            latest_message: Some(at),
            preview: Some(Preview { sender: "x".into(), own: false, text: format!("in {id}") }),
            ..ChatRow::default()
        }
    }

    #[derive(Default)]
    struct Fixture {
        archived: Archived,
        hidden: Hidden,
        folders: Folders,
        merged: MergedChats,
        overrides: ChatOverrides,
        reminders: Reminders,
        rooms: RoomMap,
        send_later: HashMap<String, i64>,
        linked_groups: HashMap<String, String>,
        sent_in: std::collections::HashSet<String>,
        now: i64,
        contacts: Contacts,
    }

    impl Fixture {
        fn arrange(&self, rooms: Vec<ChatRow>, selection: &Selection) -> Arranged {
            let settings = Settings {
                archived: &self.archived,
                hidden: &self.hidden,
                folders: &self.folders,
                merged: &self.merged,
                overrides: &self.overrides,
                reminders: &self.reminders,
                rooms: &self.rooms,
                send_later: &self.send_later,
                linked_groups: &self.linked_groups,
                sent_in: &self.sent_in,
                now: self.now,
                contacts: &self.contacts,
            };
            arrange(rooms, settings, selection)
        }

        fn merge_candidates(&self, rooms: Vec<ChatRow>, room: &str, query: &str) -> MergeCandidates {
            let settings = Settings {
                archived: &self.archived,
                hidden: &self.hidden,
                folders: &self.folders,
                merged: &self.merged,
                overrides: &self.overrides,
                reminders: &self.reminders,
                rooms: &self.rooms,
                send_later: &self.send_later,
                linked_groups: &self.linked_groups,
                sent_in: &self.sent_in,
                now: self.now,
                contacts: &self.contacts,
            };
            merge_candidates(rooms, settings, room, query)
        }

        fn person_of(&self, rooms: Vec<ChatRow>, room: &str) -> Option<Person> {
            let settings = Settings {
                archived: &self.archived,
                hidden: &self.hidden,
                folders: &self.folders,
                merged: &self.merged,
                overrides: &self.overrides,
                reminders: &self.reminders,
                rooms: &self.rooms,
                send_later: &self.send_later,
                linked_groups: &self.linked_groups,
                sent_in: &self.sent_in,
                now: self.now,
                contacts: &self.contacts,
            };
            person_of(rooms, settings, room)
        }
    }

    fn named(id: &str, latest: i64, name: &str, heroes: &[&str]) -> ChatRow {
        ChatRow { name: name.into(), heroes: heroes.iter().map(|h| h.to_string()).collect(), ..room(id, latest) }
    }

    #[test]
    fn the_whatsapp_status_room_is_not_a_chat() {
        let status = ChatRow { network: Some(Network::WhatsApp), ..named("!status", 300, whatsapp_stories::STATUS_ROOM_NAME, &[]) };
        let other_network = ChatRow { network: Some(Network::Signal), ..named("!sig", 200, whatsapp_stories::STATUS_ROOM_NAME, &[]) };
        let chat = ChatRow { network: Some(Network::WhatsApp), ..named("!alice", 100, "Alice", &[]) };
        let arranged = Fixture::default().arrange(vec![status, other_network, chat], &Selection::default());
        let ids: Vec<&str> = arranged.rows.iter().map(|r| r.room_id.as_str()).collect();
        assert_eq!(ids, ["!sig", "!alice"]);
    }

    #[test]
    fn merge_suggestions_share_a_name_or_number_and_come_first() {
        let rooms = vec![
            named("!wa", 100, "Alice Smith (WA)", &["@whatsapp_61400000000:example.com"]),
            named("!sig", 50, "alice smith", &["@signal_x:example.com"]),
            named("!tg", 300, "+61 400 000 000", &["@telegram_1:example.com"]),
            named("!bob", 400, "Bob", &[]),
        ];
        let found = Fixture::default().merge_candidates(rooms.clone(), "!wa", "");
        assert_eq!(ids(&found.rooms), ["!wa"]);
        assert_eq!(ids(&found.suggestions), ["!tg", "!sig"], "same number, then same name; newest first");
        assert_eq!(ids(&found.others), ["!bob"]);
        // The search narrows both lists by name.
        let found = Fixture::default().merge_candidates(rooms, "!wa", "BO");
        assert!(found.suggestions.is_empty());
        assert_eq!(ids(&found.others), ["!bob"]);
    }

    #[test]
    fn a_merged_chat_offers_neither_of_its_rooms_and_matches_on_both() {
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        let rooms = vec![
            named("!wa", 100, "Alice", &[]),
            named("!sig", 50, "Ally", &[]),
            named("!tg", 300, "ally", &[]),
            named("!invite", 500, "Alice", &[]),
        ];
        let mut rooms = rooms;
        rooms[3].invited = true;
        let found = f.merge_candidates(rooms, "!sig", "");
        assert_eq!(ids(&found.rooms), ["!wa", "!sig"], "main room first");
        assert_eq!(ids(&found.suggestions), ["!tg"], "matches the second room's name; invites aren't offered");
        assert!(found.others.is_empty());
    }

    fn ids(rows: &[ChatRow]) -> Vec<&str> {
        rows.iter().map(|r| r.id.as_str()).collect()
    }

    fn inbox() -> Selection {
        Selection::default()
    }

    fn view(view: View) -> Selection {
        Selection { view, ..Selection::default() }
    }

    #[test]
    fn the_inbox_is_newest_message_first_with_low_priority_last_and_pinned_as_circles() {
        let mut low = room("!low", 500);
        low.low_priority = true;
        let mut pin = room("!pin", 1);
        pin.pinned = true;
        let arranged = Fixture::default().arrange(vec![room("!a", 100), low, room("!b", 300), pin], &inbox());
        assert_eq!(ids(&arranged.rows), ["!b", "!a", "!low"]);
        assert_eq!(ids(&arranged.pinned), ["!pin"]);
    }

    fn martin(id: &str, at: i64) -> ChatRow {
        ChatRow { name: "Alex Rivera".into(), pinned: true, is_dm: true, ..room(id, at) }
    }

    #[test]
    fn a_room_the_sdk_lists_twice_is_one_pinned_chat() {
        // The SDK's room list can repeat a room (element-x-android#5031); it showed as two pinned circles.
        let arranged = Fixture::default().arrange(vec![martin("!martin", 5), room("!a", 3), martin("!martin", 5)], &inbox());
        assert_eq!(ids(&arranged.pinned), ["!martin"]);
        assert_eq!(ids(&arranged.rows), ["!a"]);
        let (rows, repeated) = without_repeated_rooms(vec![martin("!martin", 5), room("!a", 3), martin("!martin", 5)]);
        assert_eq!(ids(&rows), ["!martin", "!a"]);
        assert_eq!(repeated, ["!martin"]);
    }

    #[test]
    fn a_merged_chat_listed_twice_by_the_sdk_is_still_one_pinned_chat() {
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!wa".into(), "!fb".into()]];
        let rooms = vec![martin("!wa", 5), martin("!fb", 9), martin("!wa", 5), martin("!fb", 9)];
        let arranged = f.arrange(rooms, &inbox());
        assert_eq!(ids(&arranged.pinned), ["!wa"]);
        assert!(arranged.rows.is_empty());
    }

    #[test]
    fn two_separate_rooms_with_the_same_name_are_two_pinned_chats_until_merged() {
        // The other way to see "Alex Rivera" twice: two rooms (two networks) both pinned and not merged.
        let mut f = Fixture::default();
        let rooms = || vec![martin("!wa", 5), martin("!fb", 9)];
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).pinned), ["!fb", "!wa"]);
        f.merged.chats = vec![vec!["!wa".into(), "!fb".into()]];
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).pinned), ["!wa"]);
    }

    #[test]
    fn pinned_chats_stay_in_the_list_with_a_filter() {
        let mut pin = room("!pin", 1);
        pin.pinned = true;
        pin.network = Some(Network::Telegram);
        let arranged =
            Fixture::default().arrange(vec![pin], &Selection { network: Some(Network::Telegram), ..Selection::default() });
        assert!(arranged.pinned.is_empty());
        assert_eq!(ids(&arranged.rows), ["!pin"]);
    }

    #[test]
    fn archived_chats_leave_the_inbox_until_a_newer_message() {
        let mut f = Fixture::default();
        f.archived.rooms.insert("!old".into(), 200);
        f.archived.rooms.insert("!new".into(), 200);
        let rooms = || vec![room("!old", 100), room("!new", 300), room("!plain", 50)];
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).rows), ["!new", "!plain"]);
        assert_eq!(ids(&f.arrange(rooms(), &view(View::Archive)).rows), ["!old"]);
    }

    #[test]
    fn hidden_chats_and_folders_show_only_in_the_hidden_view() {
        let mut f = Fixture::default();
        f.hidden.rooms.insert("!secret".into());
        f.folders.create_with_id("f1", "Private", &["!infolder".into()]);
        f.hidden.folders.insert("f1".into());
        let rooms = || vec![room("!secret", 3), room("!infolder", 2), room("!plain", 1)];
        let inbox = f.arrange(rooms(), &inbox());
        assert_eq!(ids(&inbox.rows), ["!plain"]);
        let hidden = f.arrange(rooms(), &view(View::Hidden));
        assert_eq!(ids(&hidden.rows), ["!secret", "omnia_folder_f1"]);
    }

    fn with_pair() -> Fixture {
        let mut f = Fixture::default();
        f.linked_groups.insert("!group".into(), "!chan".into());
        f
    }

    fn pair_rooms() -> Vec<ChatRow> {
        let mut group = room("!group", 5);
        group.notifications = 3;
        let mut chan = room("!chan", 4);
        chan.notifications = 1;
        vec![group, chan, room("!other", 1)]
    }

    #[test]
    fn a_linked_group_is_tucked_under_its_listed_channel() {
        let f = with_pair();
        let inbox_rows = f.arrange(pair_rooms(), &inbox());
        assert_eq!(ids(&inbox_rows.rows), ["!chan", "!other"]);
        assert_eq!(inbox_rows.unread_total, 1, "the group's unreads aren't counted");
        let mut low = pair_rooms();
        low.iter_mut().for_each(|r| r.low_priority = true);
        assert_eq!(ids(&f.arrange(low, &view(View::LowPriority)).rows), ["!chan", "!other"]);
        // Without its channel listed, the group shows.
        let alone = vec![pair_rooms().remove(0)];
        assert_eq!(ids(&f.arrange(alone, &inbox()).rows), ["!group"]);
    }

    #[test]
    fn a_tucked_group_is_left_out_of_the_archive() {
        let mut f = with_pair();
        f.archived.rooms.insert("!group".into(), 100);
        f.archived.rooms.insert("!chan".into(), 100);
        assert_eq!(ids(&f.arrange(pair_rooms(), &view(View::Archive)).rows), ["!chan"]);
    }

    #[test]
    fn a_pinned_group_or_one_in_a_folder_is_not_tucked() {
        let f = with_pair();
        let mut rooms = pair_rooms();
        rooms[0].pinned = true;
        let arranged = f.arrange(rooms, &inbox());
        assert_eq!(ids(&arranged.pinned), ["!group"]);
        assert_eq!(arranged.unread_total, 4);
        let mut f = with_pair();
        f.folders.create_with_id("f", "Folder", &["!group".into()]);
        let arranged = f.arrange(pair_rooms(), &inbox());
        assert_eq!(ids(&arranged.rows), ["omnia_folder_f", "!chan", "!other"]);
        let open = f.arrange(pair_rooms(), &Selection { open_folder: Some("f".into()), ..Selection::default() });
        assert_eq!(ids(&open.rows), ["!group"]);
    }

    #[test]
    fn a_tucked_group_still_shows_in_hidden_search_and_every_chat() {
        let mut f = with_pair();
        fn settings(f: &Fixture) -> Settings<'_> {
            Settings {
                archived: &f.archived,
                hidden: &f.hidden,
                folders: &f.folders,
                merged: &f.merged,
                overrides: &f.overrides,
                reminders: &f.reminders,
                rooms: &f.rooms,
                send_later: &f.send_later,
                linked_groups: &f.linked_groups,
                sent_in: &f.sent_in,
            now: f.now,
                contacts: &f.contacts,
            }
        }
        assert_eq!(ids(&every_chat(pair_rooms(), settings(&f))), ["!group", "!chan", "!other"]);
        assert_eq!(ids(&search_chats(&pair_rooms(), settings(&f), "group")), ["!group"]);
        f.hidden.rooms.insert("!group".into());
        assert_eq!(ids(&f.arrange(pair_rooms(), &view(View::Hidden)).rows), ["!group"]);
    }

    #[test]
    fn hidden_rooms_dont_count_towards_the_unread_total() {
        let mut f = Fixture::default();
        f.hidden.rooms.insert("!secret".into());
        let mut secret = room("!secret", 1);
        secret.notifications = 5;
        let mut plain = room("!plain", 1);
        plain.notifications = 2;
        assert_eq!(f.arrange(vec![secret, plain], &inbox()).unread_total, 2);
    }

    #[test]
    fn archived_chats_dont_count_towards_the_unread_total() {
        let mut f = Fixture::default();
        f.archived.rooms.insert("!old".into(), 100);
        let mut old = room("!old", 50);
        old.notifications = 5;
        let mut plain = room("!plain", 1);
        plain.notifications = 2;
        let rooms = || vec![old.clone(), plain.clone()];
        assert_eq!(f.arrange(rooms(), &inbox()).unread_total, 2);
        assert_eq!(f.arrange(rooms(), &view(View::Archive)).unread_total, 2, "the same total in every view");
    }

    #[test]
    fn a_folder_is_one_row_in_the_inbox_and_opens_to_its_chats() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!mum".into(), "!dad".into()]);
        let mut mum = room("!mum", 300);
        mum.notifications = 1;
        mum.name = "Mum".into();
        let mut dad = room("!dad", 100);
        dad.notifications = 4;
        dad.muted = true;
        let rooms = || vec![mum.clone(), dad.clone(), room("!other", 200)];
        let arranged = f.arrange(rooms(), &inbox());
        assert_eq!(ids(&arranged.rows), ["omnia_folder_fam", "!other"]);
        let folder = &arranged.rows[0];
        assert_eq!(folder.name, "Family");
        assert_eq!(folder.room_id, "!mum");
        assert_eq!(folder.notifications, 1, "a muted chat's unread messages don't count");
        assert_eq!(folder.preview.as_ref().unwrap().text, "Mum: in !mum");
        let inside = folder.folder.as_ref().unwrap();
        assert_eq!((inside.id.as_str(), inside.chat_count), ("fam", 2));
        assert_eq!(ids(&inside.chats), ["!mum", "!dad"], "the folder's chats come with its row");

        let open = f.arrange(rooms(), &Selection { open_folder: Some("fam".into()), ..Selection::default() });
        assert_eq!(ids(&open.rows), ["!mum", "!dad"]);
    }

    #[test]
    fn a_folders_chats_are_in_list_order_and_the_pinned_folder_carries_them_too() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!old".into(), "!low".into(), "!new".into(), "!pin".into()]);
        f.folders.set_pinned("fam", true);
        let mut low = room("!low", 900);
        low.low_priority = true;
        let mut pin = room("!pin", 1);
        pin.pinned = true;
        let arranged = f.arrange(vec![room("!old", 10), low, room("!new", 50), pin], &inbox());
        let folder = arranged.pinned[0].folder.as_ref().unwrap();
        assert_eq!(ids(&folder.chats), ["!pin", "!new", "!old", "!low"]);
        assert_eq!(folder.chat_count, 4);
    }

    #[test]
    fn a_folder_row_in_hidden_has_its_chats_too() {
        let mut f = Fixture::default();
        f.folders.create_with_id("f1", "Private", &["!a".into(), "!b".into()]);
        f.hidden.folders.insert("f1".into());
        let hidden = f.arrange(vec![room("!a", 1), room("!b", 2)], &view(View::Hidden));
        assert_eq!(ids(&hidden.rows[0].folder.as_ref().unwrap().chats), ["!b", "!a"]);
    }

    #[test]
    fn a_pinned_folder_is_a_circle_in_the_inbox() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!mum".into()]);
        f.folders.set_pinned("fam", true);
        let arranged = f.arrange(vec![room("!mum", 1), room("!other", 200)], &inbox());
        assert_eq!(ids(&arranged.pinned), ["omnia_folder_fam"]);
        assert_eq!(ids(&arranged.rows), ["!other"]);
    }

    #[test]
    fn every_chat_is_flat_without_hidden_chats_or_invites() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!mum".into()]);
        f.hidden.rooms.insert("!secret".into());
        f.archived.rooms.insert("!old".into(), 500);
        f.overrides.rooms.insert("!mum".into(), ChatOverride { name: Some("Mother".into()), ..ChatOverride::default() });
        let mut invite = room("!invite", 9);
        invite.invited = true;
        let rooms = vec![room("!mum", 3), room("!secret", 8), room("!old", 1), invite, room("!new", 5)];
        let settings = Settings {
            archived: &f.archived,
            hidden: &f.hidden,
            folders: &f.folders,
            merged: &f.merged,
            overrides: &f.overrides,
            reminders: &f.reminders,
            rooms: &f.rooms,
            send_later: &f.send_later,
            linked_groups: &f.linked_groups,
            sent_in: &f.sent_in,
            now: f.now,
            contacts: &f.contacts,
        };
        let chats = every_chat(rooms, settings);
        assert_eq!(ids(&chats), ["!new", "!mum", "!old"]);
        assert_eq!(chats[1].name, "Mother");
    }

    #[test]
    fn every_chat_leaves_out_the_whatsapp_status_room() {
        let f = Fixture::default();
        let status = ChatRow { network: Some(Network::WhatsApp), ..named("!status", 300, whatsapp_stories::STATUS_ROOM_NAME, &[]) };
        let settings = Settings {
            archived: &f.archived,
            hidden: &f.hidden,
            folders: &f.folders,
            merged: &f.merged,
            overrides: &f.overrides,
            reminders: &f.reminders,
            rooms: &f.rooms,
            send_later: &f.send_later,
            linked_groups: &f.linked_groups,
            sent_in: &f.sent_in,
            now: f.now,
            contacts: &f.contacts,
        };
        assert_eq!(ids(&every_chat(vec![status, room("!new", 5)], settings)), ["!new"]);
    }

    #[test]
    fn chats_are_found_by_any_name_without_accents_or_case() {
        let mut f = Fixture::default();
        f.hidden.rooms.insert("!secret".into());
        f.overrides.rooms.insert("!mum".into(), ChatOverride { name: Some("Mother".into()), ..ChatOverride::default() });
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        let rooms = vec![
            named("!mum", 3, "Margaret", &[]),
            named("!secret", 8, "Margot", &[]),
            named("!cafe", 5, "Café crew", &[]),
            named("!wa", 6, "Zoë", &[]),
            named("!sig", 7, "Zoe Signal", &[]),
        ];
        let settings = Settings {
            archived: &f.archived,
            hidden: &f.hidden,
            folders: &f.folders,
            merged: &f.merged,
            overrides: &f.overrides,
            reminders: &f.reminders,
            rooms: &f.rooms,
            send_later: &f.send_later,
            linked_groups: &f.linked_groups,
            sent_in: &f.sent_in,
            now: f.now,
            contacts: &f.contacts,
        };
        let search = |q: &str| search_chats(&rooms, settings, q).into_iter().map(|c| c.id).collect::<Vec<_>>();
        assert_eq!(search("marg"), ["!mum"], "by its own name; hidden chats aren't found");
        assert_eq!(search("MOTH"), ["!mum"], "by omnia's name");
        assert_eq!(search("cafe"), ["!cafe"]);
        assert_eq!(search("signal"), ["!wa"], "a merged chat by any of its rooms");
        assert!(search("  ").is_empty());
    }

    #[test]
    fn filter_chips_must_all_match_and_show_chats_flat() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!mum".into()]);
        let mut mum = room("!mum", 4);
        mum.is_dm = true;
        mum.unread = 1;
        let mut pinned_dm = room("!pin", 3);
        pinned_dm.is_dm = true;
        pinned_dm.pinned = true;
        let mut marked = room("!group", 2);
        marked.marked_unread = true;
        let rooms = || vec![mum.clone(), pinned_dm.clone(), marked.clone(), room("!quiet", 1)];
        let with = |filters: Vec<ListFilter>| Selection { filters, ..Selection::default() };

        let people = f.arrange(rooms(), &with(vec![ListFilter::People]));
        assert_eq!(ids(&people.rows), ["!pin", "!mum"], "pinned sorts first and stays in the list");
        assert!(people.pinned.is_empty());
        assert_eq!(ids(&f.arrange(rooms(), &with(vec![ListFilter::Unread])).rows), ["!mum", "!group"]);
        assert_eq!(ids(&f.arrange(rooms(), &with(vec![ListFilter::Unread, ListFilter::Groups])).rows), ["!group"]);
        assert_eq!(ids(&f.arrange(rooms(), &with(vec![ListFilter::Favourites])).rows), ["!pin"]);
    }

    #[test]
    fn a_network_filter_shows_chats_in_folders_too() {
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!mum".into()]);
        let mut mum = room("!mum", 1);
        mum.network = Some(Network::WhatsApp);
        let arranged = f.arrange(vec![mum, room("!other", 2)], &Selection { network: Some(Network::WhatsApp), ..Selection::default() });
        assert_eq!(ids(&arranged.rows), ["!mum"]);
    }

    #[test]
    fn a_merged_chat_is_one_row_with_the_main_rooms_name_and_the_newest_preview() {
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        let mut wa = room("!wa", 100);
        wa.name = "Alice".into();
        wa.network = Some(Network::WhatsApp);
        wa.unread = 1;
        let mut sig = room("!sig", 300);
        sig.name = "Alice Signal".into();
        sig.network = Some(Network::Signal);
        sig.unread = 2;
        let arranged = f.arrange(vec![sig, room("!other", 200), wa], &inbox());
        assert_eq!(ids(&arranged.rows), ["!wa", "!other"]);
        let chat = &arranged.rows[0];
        assert_eq!(chat.name, "Alice");
        assert_eq!(chat.merged_room_ids, ["!sig"]);
        assert_eq!(chat.unread, 3);
        assert_eq!(chat.latest_message, Some(300));
        assert_eq!(chat.preview.as_ref().unwrap().text, "in !sig");
        assert_eq!(chat.network, Some(Network::Signal));
        assert_eq!(chat.merged_networks, [Network::WhatsApp, Network::Signal], "main room first");
    }

    #[test]
    fn reel_preview_wording_stays_aligned_across_merges_overrides_and_folders() {
        // Native DM (is_dm=true) merged under a bridged DM (is_dm=false): keeps "Sent you a reel" with no sender.
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!bridged".into(), "!matrix".into()]];
        let mut bridged = room("!bridged", 100);
        bridged.is_dm = false;
        let mut matrix = room("!matrix", 200);
        matrix.is_dm = true;
        matrix.preview = Some(Preview { sender: "Alice".into(), own: false, text: reels::REEL_PREVIEW_DM.into() });
        let row = &f.arrange(vec![bridged, matrix], &inbox()).rows[0];
        let preview = row.preview.as_ref().unwrap();
        assert_eq!((preview.sender.as_str(), preview.text.as_str()), ("", "Sent you a reel"));

        // Group-sized bridged room merged under a native DM (is_dm=true): switches "Sent a reel" -> "Sent you a reel".
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!matrix".into(), "!bridged".into()]];
        let mut matrix = room("!matrix", 100);
        matrix.is_dm = true;
        let mut bridged = room("!bridged", 200);
        bridged.is_dm = false;
        bridged.preview = Some(Preview { sender: "Alice".into(), own: false, text: reels::REEL_PREVIEW_NAMED.into() });
        let row = &f.arrange(vec![matrix, bridged], &inbox()).rows[0];
        let preview = row.preview.as_ref().unwrap();
        assert_eq!((preview.sender.as_str(), preview.text.as_str()), ("", "Sent you a reel"));

        // Chat override renaming a room after the sender clears the sender prefix and uses "Sent you a reel".
        let mut f = Fixture::default();
        f.overrides.rooms.insert("!r".into(), ChatOverride { name: Some("Alice".into()), ..ChatOverride::default() });
        let mut r = room("!r", 100);
        r.name = "Old Name".into();
        r.preview = Some(Preview { sender: "Alice".into(), own: false, text: reels::REEL_PREVIEW_NAMED.into() });
        let row = &f.arrange(vec![r], &inbox()).rows[0];
        let preview = row.preview.as_ref().unwrap();
        assert_eq!((preview.sender.as_str(), preview.text.as_str()), ("", "Sent you a reel"));

        // Folder row prefixes the chat's name, clears sender, and switches "Sent you a reel" -> "Sent a reel".
        let mut f = Fixture::default();
        f.folders.create_with_id("fam", "Family", &["!alice".into()]);
        let mut alice = room("!alice", 100);
        alice.name = "Alice".into();
        alice.is_dm = true;
        alice.preview = Some(Preview { sender: "Alice".into(), own: false, text: reels::REEL_PREVIEW_DM.into() });
        let folder = &f.arrange(vec![alice.clone()], &inbox()).rows[0];
        let preview = folder.preview.as_ref().unwrap();
        assert_eq!((preview.sender.as_str(), preview.own, preview.text.as_str()), ("", false, "Alice: Sent a reel"));

        // Your own reel inside a folder reads "Alice: You: Sent a reel" rather than "You: Alice: Sent a reel".
        alice.preview = Some(Preview { sender: "Me".into(), own: true, text: reels::REEL_PREVIEW_NAMED.into() });
        let folder = &f.arrange(vec![alice], &inbox()).rows[0];
        let preview = folder.preview.as_ref().unwrap();
        assert_eq!((preview.sender.as_str(), preview.own, preview.text.as_str()), ("", false, "Alice: You: Sent a reel"));
    }

    #[test]
    fn a_merged_chat_without_a_main_photo_shows_another_rooms() {
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!fb".into(), "!ig".into(), "!wa".into()]];
        let fb = room("!fb", 100);
        let mut ig = room("!ig", 200);
        ig.avatar = Some("mxc://x/ig".into());
        let mut wa = room("!wa", 300);
        wa.avatar = Some("mxc://x/wa".into());
        let row = &f.arrange(vec![fb.clone(), ig.clone(), wa], &inbox()).rows[0];
        assert_eq!(row.avatar.as_deref(), Some("mxc://x/ig"), "the first room with a photo, in the chat's order");
        let mut fb = fb;
        fb.avatar = Some("mxc://x/fb".into());
        let row = &f.arrange(vec![fb, ig], &inbox()).rows[0];
        assert_eq!(row.avatar.as_deref(), Some("mxc://x/fb"), "the main room's own photo comes first");
    }

    #[test]
    fn a_merged_chat_matches_a_filter_on_any_of_its_networks() {
        let mut f = Fixture::default();
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        let mut wa = room("!wa", 300);
        wa.network = Some(Network::WhatsApp);
        let mut sig = room("!sig", 100);
        sig.network = Some(Network::Signal);
        let arranged = f.arrange(vec![wa, sig], &Selection { network: Some(Network::Signal), ..Selection::default() });
        assert_eq!(ids(&arranged.rows), ["!wa"]);
    }

    #[test]
    fn omnia_names_and_photos_replace_the_rooms() {
        let mut f = Fixture::default();
        f.overrides.rooms.insert("!a".into(), ChatOverride { name: Some("Mum".into()), avatar: None });
        let mut a = room("!a", 1);
        a.avatar = Some("mxc://x/real".into());
        let row = &f.arrange(vec![a], &inbox()).rows[0];
        assert_eq!(row.name, "Mum");
        assert_eq!(row.avatar.as_deref(), Some("mxc://x/real"));
    }

    #[test]
    fn the_room_map_gives_the_network_and_a_newer_message_time() {
        let mut f = Fixture::default();
        f.rooms.0.insert("!a".into(), RoomFacts { network: Some(Network::Telegram), last_message: Some(500) });
        f.rooms.0.insert("!b".into(), RoomFacts { network: None, last_message: Some(10) });
        let mut b = room("!b", 400);
        b.network = Some(Network::Signal);
        let arranged = f.arrange(vec![room("!a", 100), b], &inbox());
        assert_eq!(ids(&arranged.rows), ["!a", "!b"]);
        assert_eq!(arranged.rows[0].network, Some(Network::Telegram));
        assert_eq!(arranged.rows[1].network, Some(Network::Signal), "no network in the map keeps the guess");
        assert_eq!(arranged.rows[1].latest_message, Some(400), "a newer local message wins");
        assert_eq!(arranged.networks, [Network::Signal, Network::Telegram].into_iter().collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>());
    }

    #[test]
    fn a_room_the_server_knows_without_messages_goes_last_not_under_its_neighbour() {
        let mut f = Fixture::default();
        f.rooms.0.insert("!empty".into(), RoomFacts { network: None, last_message: None });
        // The SDK put "!empty" first (a bridge's housekeeping bumped it); its latest event isn't a message.
        let mut empty = room("!empty", 0);
        empty.latest_message = None;
        let arranged = f.arrange(vec![empty, room("!a", 100), room("!b", 200)], &inbox());
        assert_eq!(ids(&arranged.rows), ["!b", "!a", "!empty"]);
    }

    #[test]
    fn the_reminders_view_is_soonest_first_from_anywhere() {
        let mut f = Fixture::default();
        f.archived.rooms.insert("!archived".into(), 1000);
        for (id, at) in [("!late", 900), ("!archived", 100)] {
            f.reminders.reminders.insert(id.into(), Reminder::new(id, at, None));
        }
        let arranged = f.arrange(vec![room("!late", 5), room("!archived", 5), room("!none", 5)], &view(View::Reminders));
        assert_eq!(ids(&arranged.rows), ["!archived", "!late"]);
        assert_eq!(arranged.rows[0].reminder_at, Some(100));
    }

    fn snoozed(f: &mut Fixture, id: &str, at: i64, snoozed_at: i64, returned: bool) {
        let reminder = Reminder { snoozed_at: Some(snoozed_at), returned, ..Reminder::new(id, at, None) };
        f.reminders.reminders.insert(id.into(), reminder);
    }

    #[test]
    fn a_snoozed_chat_is_left_out_of_every_list_but_reminders_until_its_time() {
        let mut f = Fixture { now: 2_000, ..Fixture::default() };
        snoozed(&mut f, "!snoozed", 5_000, 1_000, false);
        let rooms = || vec![room("!snoozed", 900), room("!other", 800)];
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).rows), ["!other"]);
        assert_eq!(ids(&f.arrange(rooms(), &view(View::Archive)).rows), Vec::<&str>::new());
        let low = |mut r: ChatRow| {
            r.low_priority = true;
            r
        };
        let low_rooms = vec![low(room("!snoozed", 900)), low(room("!other", 800))];
        assert_eq!(ids(&f.arrange(low_rooms, &view(View::LowPriority)).rows), ["!other"]);
        f.folders.create_with_id("work", "Work", &["!snoozed".into(), "!other".into()]);
        let open = Selection { open_folder: Some("work".into()), ..Selection::default() };
        assert_eq!(ids(&f.arrange(rooms(), &open).rows), ["!other"]);
        // Reminders lists it, with the time it comes back.
        let reminders = f.arrange(rooms(), &view(View::Reminders));
        assert_eq!(ids(&reminders.rows), ["!snoozed"]);
        assert_eq!((reminders.rows[0].reminder_at, reminders.rows[0].snoozed), (Some(5_000), true));
        assert!(reminders.snooze_actions.is_empty());
    }

    #[test]
    fn a_message_after_the_snooze_brings_the_chat_back_early_and_ends_the_snooze() {
        let mut f = Fixture { now: 2_000, ..Fixture::default() };
        snoozed(&mut f, "!snoozed", 5_000, 1_000, false);
        let arranged = f.arrange(vec![room("!snoozed", 1_500), room("!other", 800)], &inbox());
        assert_eq!(ids(&arranged.rows), ["!snoozed", "!other"]);
        let ended = Reminder { snoozed_at: Some(1_000), ..Reminder::new("!snoozed", 5_000, None) };
        assert_eq!(arranged.snooze_actions, [SnoozeAction::End(ended)]);
    }

    #[test]
    fn a_snooze_that_is_due_comes_back_at_the_top_until_it_is_read() {
        let mut f = Fixture { now: 6_000, ..Fixture::default() };
        snoozed(&mut f, "!snoozed", 5_000, 1_000, false);
        let arranged = f.arrange(vec![room("!snoozed", 900), room("!other", 5_500)], &inbox());
        // Sorted as if its latest message were at the snooze's time, but below a message newer than that.
        assert_eq!(ids(&arranged.rows), ["!other", "!snoozed"]);
        assert_eq!(arranged.rows[1].latest_message, Some(5_000));
        let due = Reminder { snoozed_at: Some(1_000), ..Reminder::new("!snoozed", 5_000, None) };
        assert_eq!(arranged.snooze_actions, [SnoozeAction::Return(due)]);

        // Returned: stays at the top while unread, and is removed once read (after the unread mark had time to arrive).
        snoozed(&mut f, "!snoozed", 5_000, 1_000, true);
        let mut unread = room("!snoozed", 900);
        unread.marked_unread = true;
        let arranged = f.arrange(vec![unread, room("!other", 4_000)], &inbox());
        assert_eq!(ids(&arranged.rows), ["!snoozed", "!other"]);
        assert!(arranged.snooze_actions.is_empty());
        f.now = 5_000 + crate::omnia::reminders::SNOOZE_READ_GRACE_MS + 1;
        let arranged = f.arrange(vec![room("!snoozed", 900)], &inbox());
        assert!(matches!(arranged.snooze_actions.as_slice(), [SnoozeAction::Finish(_)]));
    }

    #[test]
    fn a_merged_chats_snooze_archive_and_reminder_can_be_on_any_of_its_rooms() {
        let mut f = Fixture { now: 2_000, ..Fixture::default() };
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        snoozed(&mut f, "!sig", 5_000, 1_000, false);
        let rooms = || vec![room("!wa", 900), room("!sig", 800), room("!other", 700)];
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).rows), ["!other"]);
        let reminders = f.arrange(rooms(), &view(View::Reminders));
        assert_eq!(ids(&reminders.rows), ["!wa"]);
        assert_eq!(reminders.rows[0].reminder_at, Some(5_000));

        let mut f = Fixture { now: 2_000, ..Fixture::default() };
        f.merged.chats = vec![vec!["!wa".into(), "!sig".into()]];
        f.archived.rooms.insert("!sig".into(), 1_000);
        assert_eq!(ids(&f.arrange(rooms(), &inbox()).rows), ["!other"]);
        assert_eq!(ids(&f.arrange(rooms(), &view(View::Archive)).rows), ["!wa"]);
        // The latest archive among the rooms counts, and a newer message brings the chat back.
        f.archived.rooms.insert("!wa".into(), 100);
        assert_eq!(ids(&f.arrange(vec![room("!wa", 1_500), room("!sig", 800)], &inbox()).rows), ["!wa"]);
    }

    #[test]
    fn the_send_later_view_is_soonest_first() {
        let mut f = Fixture::default();
        f.send_later.insert("!a".into(), 50);
        f.send_later.insert("!b".into(), 10);
        let arranged = f.arrange(vec![room("!a", 1), room("!b", 2), room("!c", 3)], &view(View::SendLater));
        assert_eq!(ids(&arranged.rows), ["!b", "!a"]);
    }

    #[test]
    fn requests_and_low_priority_views() {
        let mut invite = room("!invite", 1);
        invite.invited = true;
        let mut low = room("!low", 2);
        low.low_priority = true;
        let f = Fixture::default();
        let rooms = || vec![invite.clone(), low.clone(), room("!plain", 3)];
        assert_eq!(ids(&f.arrange(rooms(), &view(View::Requests)).rows), ["!invite"]);
        assert_eq!(ids(&f.arrange(rooms(), &view(View::LowPriority)).rows), ["!low"]);
    }

    fn code_room(id: &str, at: i64) -> ChatRow {
        let mut r = room(id, at);
        r.preview = Some(Preview { sender: "x".into(), own: false, text: "Your code is 482913".into() });
        r
    }

    #[test]
    fn a_chat_whose_latest_message_is_a_code_moves_from_the_inbox_to_codes() {
        let f = Fixture::default();
        let rooms = || vec![code_room("!code", 3), room("!plain", 2)];
        let inbox = f.arrange(rooms(), &view(View::Inbox));
        assert_eq!(ids(&inbox.rows), ["!plain"]);
        let codes = f.arrange(rooms(), &view(View::Codes));
        assert_eq!(ids(&codes.rows), ["!code"]);
        assert_eq!(codes.rows[0].code.as_deref(), Some("482913"));
        // Not an invite, and not a message that only mentions a number without being a code.
        let mut invite = code_room("!invite", 1);
        invite.invited = true;
        assert!(f.arrange(vec![invite], &view(View::Codes)).rows.is_empty());
    }

    #[test]
    fn pinned_chats_chats_in_folders_and_chats_you_wrote_in_stay_in_the_inbox() {
        let mut pinned = code_room("!pinned", 4);
        pinned.pinned = true;
        let mut f = Fixture::default();
        f.folders.folders.push(Folder { id: "f1".into(), name: "Banks".into(), rooms: vec!["!foldered".into()], ..Folder::default() });
        f.sent_in.insert("!wrote".into());
        let rooms = vec![pinned, code_room("!foldered", 3), code_room("!wrote", 2), code_room("!code", 1)];
        let inbox = f.arrange(rooms.clone(), &view(View::Inbox));
        assert_eq!(ids(&inbox.pinned), ["!pinned"]);
        let mut shown = ids(&inbox.rows);
        shown.sort();
        assert_eq!(shown, ["!wrote", "omnia_folder_f1"]);
        // Each chat is in one place: Codes holds only the one that left the inbox.
        let in_codes = f.arrange(rooms, &view(View::Codes));
        assert_eq!(ids(&in_codes.rows), ["!code"]);
    }

    #[test]
    fn a_business_code_is_only_in_codes_even_if_pinned_in_a_folder_or_written_in() {
        let business = |id: &str, at: i64| ChatRow { is_person: true, name: "Uber".into(), notifications: 1, ..code_room(id, at) };
        let with_text = |row: ChatRow, text: &str, own: bool| ChatRow { preview: Some(Preview { sender: "x".into(), own, text: text.into() }), ..row };
        let otp = "Your Uber code is 482913. Never share it.";
        let mut f = Fixture::default();
        f.folders.folders.push(Folder { id: "f1".into(), name: "Apps".into(), rooms: vec!["!foldered".into()], ..Folder::default() });
        f.sent_in.extend(["!wrote", "!friend", "!group", "!person"].map(String::from));
        let rooms = vec![
            with_text(ChatRow { pinned: true, ..business("!pinned", 9) }, otp, false),
            with_text(business("!foldered", 8), otp, false),
            with_text(ChatRow { low_priority: true, ..business("!wrote", 7) }, otp, false),
            // Real people: a friend's door code, a group, a person merged across networks, and your own message.
            with_text(ChatRow { name: "Alice".into(), ..business("!friend", 6) }, "The door code is 4821", false),
            with_text(ChatRow { is_person: false, ..business("!group", 5) }, otp, false),
            with_text(ChatRow { merged_networks: vec![Network::Signal, Network::WhatsApp], ..business("!person", 4) }, otp, false),
            with_text(business("!own", 3), otp, true),
        ];
        let inbox = f.arrange(rooms.clone(), &view(View::Inbox));
        assert!(inbox.pinned.is_empty());
        assert_eq!(ids(&inbox.rows), ["!friend", "!group", "!person", "!own"]);
        assert_eq!(inbox.unread_total, 4, "chats in Codes don't count");
        let in_codes = f.arrange(rooms.clone(), &view(View::Codes));
        let mut codes = ids(&in_codes.rows);
        codes.sort();
        assert_eq!(codes, ["!foldered", "!pinned", "!wrote"]);
        assert!(f.arrange(rooms.clone(), &view(View::LowPriority)).rows.is_empty());
        let folder = Selection { open_folder: Some("f1".into()), ..Selection::default() };
        assert!(f.arrange(rooms, &folder).rows.is_empty());
    }

    #[test]
    fn the_people_view_has_one_entry_per_person_and_leaves_out_groups_invites_and_hidden_chats() {
        let person = |id: &str, name: &str, at: i64, network: Network| ChatRow { is_person: true, network: Some(network), ..named(id, at, name, &[]) };
        let mut f = Fixture::default();
        f.hidden.rooms.insert("!secret".into());
        let rooms = vec![
            person("!wa", "Alice", 100, Network::WhatsApp),
            person("!tg", "Alice", 300, Network::Telegram),
            person("!bob", "Bob", 200, Network::Signal),
            named("!group", 400, "Book club", &[]),
            ChatRow { invited: true, ..person("!invite", "Carol", 500, Network::Signal) },
            person("!secret", "Dave", 600, Network::Signal),
        ];
        let people = f.arrange(rooms.clone(), &view(View::People));
        assert_eq!(ids(&people.rows), ["!tg", "!bob"]);
        assert_eq!(people.rows[0].merged_networks, [Network::Telegram, Network::WhatsApp]);
        assert!(people.rows[0].person.is_some());
        // A contact's name replaces the newest chat's, and its rooms stay together.
        f.contacts = f.contacts.with_rename(&["!wa".into(), "!bob".into()], Some("Mum"));
        let people = f.arrange(rooms, &view(View::People));
        assert_eq!(people.rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Mum"]);
        assert_eq!(people.rows[0].person.as_ref().unwrap().chats.len(), 3);
    }

    #[test]
    fn person_of_finds_the_person_whose_chats_include_a_room_in_any_view() {
        let person = |id: &str, name: &str, at: i64, network: Network| ChatRow { is_person: true, network: Some(network), ..named(id, at, name, &[]) };
        let mut f = Fixture::default();
        f.hidden.rooms.insert("!secret".into());
        let rooms = vec![
            person("!wa", "Alice", 100, Network::WhatsApp),
            person("!tg", "Alice", 300, Network::Telegram),
            person("!bob", "Bob", 200, Network::Signal),
            named("!group", 400, "Book club", &[]),
            person("!secret", "Dave", 600, Network::Signal),
        ];
        let found = |f: &Fixture, room: &str| f.person_of(rooms.clone(), room);
        let alice = found(&f, "!wa").expect("Alice's WhatsApp chat is hers");
        assert_eq!(alice.chats.iter().map(|c| c.room_id.as_str()).collect::<Vec<_>>(), ["!tg", "!wa"]);
        assert_eq!(found(&f, "!tg"), Some(alice));
        assert_eq!(found(&f, "!bob").unwrap().chats.len(), 1);
        assert_eq!(found(&f, "!group"), None, "a group isn't a person");
        assert_eq!(found(&f, "!secret"), None, "a hidden chat has no tabs");
        assert_eq!(found(&f, "!nobody"), None);
        // The user's corrections count: "Not this person" splits them.
        f.contacts = f.contacts.with_separated(&["!wa".into()], &["!tg".into()]);
        assert_eq!(found(&f, "!wa").unwrap().chats.len(), 1);
    }
}
