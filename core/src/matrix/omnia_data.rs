//! The session's copy of omnia's synced settings, and the changes the UI can make to them.

use std::sync::Arc;

use anyhow::{Result, bail};
use matrix_sdk::Client;
use serde::Deserialize;
use tokio::sync::Notify;

use super::account_data::{AnyStore, Store, now_ms};
use crate::events::Sink;
use crate::omnia::{
    appearance::Appearance, archived::Archived, bottom_bar::BottomBar, chat_overrides::ChatOverrides, chat_themes::ChatThemes, contacts::Contacts, folders::Folders, hidden::Hidden,
    merged_chats::MergedChats, muted_until::MutedUntil, network_notifications::{NetworkNotifications, NotifyLevel}, note_to_self::NoteToSelf, playback::Playback,
    reactions::Reactions, reminders::Reminders, reported_ads::{AdFilter, AdSettings}, room_features::RoomFeatures, rooms::RoomMap, status::ServerStatus, theme_list::ThemeList,
};

/// Every `app.omnia.*` type, kept live by [`super::account_data::run_live_sync`].
pub struct OmniaData {
    pub archived: Arc<Store<Archived>>,
    /// The views shown on the rail / phone bottom bar, in order.
    pub bottom_bar: Arc<Store<BottomBar>>,
    pub hidden: Arc<Store<Hidden>>,
    pub folders: Arc<Store<Folders>>,
    pub merged: Arc<Store<MergedChats>>,
    pub overrides: Arc<Store<ChatOverrides>>,
    /// The user's corrections to who is who in People.
    pub contacts: Arc<Store<Contacts>>,
    /// Each chat's colour theme and wallpaper.
    pub chat_themes: Arc<Store<ChatThemes>>,
    pub reminders: Arc<Store<Reminders>>,
    /// When each timed mute ends; `Omnia::run_mute_expiry` ends them, woken by `mutes_changed`.
    pub muted_until: Arc<Store<MutedUntil>>,
    pub note_to_self: Arc<Store<NoteToSelf>>,
    pub reactions: Arc<Store<Reactions>>,
    /// How loud videos and audio play.
    pub playback: Arc<Store<Playback>>,
    pub network_notifications: Arc<Store<NetworkNotifications>>,
    pub appearance: Arc<Store<Appearance>>,
    /// The imported colour themes, from every device.
    pub themes: Arc<Store<ThemeList>>,
    /// Ad blocking; [`AdFilter`] follows it.
    pub ads: Arc<Store<AdSettings>>,
    // Written by omnia's server; read only.
    pub rooms: Arc<Store<RoomMap>>,
    pub status: Arc<Store<ServerStatus>>,
    pub room_features: Arc<Store<RoomFeatures>>,
    /// The scheduled (send later) messages: the server's delayed events and the app's own.
    pub send_later: Arc<super::send_later::Scheduler>,
    /// Telegram channels and their discussion groups, which the chat list shows as one.
    pub linked_pairs: Arc<super::linked_pairs::LinkedPairs>,
    /// The chats the user has written in, for the Codes view.
    pub sent_in: Arc<super::sent_in::KeptSentIn>,
    /// Woken when any of the types the chat list depends on changes.
    pub list_changed: Arc<Notify>,
    /// Woken when the timed mutes change.
    pub mutes_changed: Arc<Notify>,
    /// Woken when the account's colours change (`super::appearance` reconciles them with this computer's).
    pub appearance_changed: Arc<Notify>,
}

impl OmniaData {
    pub fn new() -> Self {
        let list_changed = Arc::new(Notify::new());
        let appearance_changed = Arc::new(Notify::new());
        let mutes_changed = Arc::new(Notify::new());
        fn listed<T: crate::omnia::account_data::AccountDataType>(changed: &Arc<Notify>) -> Arc<Store<T>> {
            Arc::new(Store::notifying(changed.clone()))
        }
        Self {
            archived: listed(&list_changed),
            bottom_bar: Default::default(),
            hidden: listed(&list_changed),
            folders: listed(&list_changed),
            merged: listed(&list_changed),
            overrides: listed(&list_changed),
            contacts: listed(&list_changed),
            chat_themes: Default::default(),
            reminders: listed(&list_changed),
            muted_until: Arc::new(Store::notifying(mutes_changed.clone())),
            rooms: listed(&list_changed),
            note_to_self: Default::default(),
            reactions: Default::default(),
            playback: Default::default(),
            network_notifications: Default::default(),
            appearance: Arc::new(Store::notifying(appearance_changed.clone())),
            themes: Default::default(),
            // The chat list's previews and order leave ads out.
            ads: Arc::new(Store::notifying(list_changed.clone()).with_hook(AdFilter::set)),
            status: Default::default(),
            room_features: Default::default(),
            send_later: Arc::new(super::send_later::Scheduler::new(list_changed.clone())),
            linked_pairs: Arc::new(super::linked_pairs::LinkedPairs::load(list_changed.clone())),
            sent_in: Arc::new(super::sent_in::KeptSentIn::load()),
            list_changed,
            mutes_changed,
            appearance_changed,
        }
    }

    /// Every store, for the live sync.
    pub fn all(&self) -> Arc<[Arc<dyn AnyStore>]> {
        Arc::from([
            self.archived.clone() as Arc<dyn AnyStore>,
            self.bottom_bar.clone(),
            self.hidden.clone(),
            self.folders.clone(),
            self.merged.clone(),
            self.overrides.clone(),
            self.contacts.clone(),
            self.chat_themes.clone(),
            self.reminders.clone(),
            self.muted_until.clone(),
            self.note_to_self.clone(),
            self.reactions.clone(),
            self.playback.clone(),
            self.network_notifications.clone(),
            self.appearance.clone(),
            self.themes.clone(),
            self.ads.clone(),
            self.rooms.clone(),
            self.status.clone(),
            self.room_features.clone(),
        ])
    }

    /// Everything the live sync keeps current: every store, and the linked Telegram pairs (read from the server only).
    pub fn live(&self) -> Arc<[Arc<dyn AnyStore>]> {
        let mut all = self.all().to_vec();
        all.push(self.linked_pairs.clone());
        Arc::from(all)
    }

    /// Makes `change` and writes the type it changes.
    pub async fn apply(&self, client: &Client, sink: &Sink, change: SettingsChange) -> Result<()> {
        use SettingsChange::*;
        let now = now_ms();
        match change {
            Archive { room, archived } => {
                self.archived.update(client, sink, |a| a.set_archived(&room, archived, now)).await?;
            }
            Hide { rooms, hidden } => {
                self.hidden.update(client, sink, |h| h.set_rooms_hidden(&rooms, hidden)).await?;
            }
            HideFolder { folder, hidden } => {
                self.hidden.update(client, sink, |h| h.set_folder_hidden(&folder, hidden)).await?;
            }
            CreateFolder { name, rooms } => {
                if name.trim().is_empty() {
                    bail!("Give the folder a name");
                }
                self.folders.update(client, sink, |f| drop(f.create(&name, &rooms))).await?;
            }
            AddToFolder { folder, rooms } => {
                self.folders.update(client, sink, |f| f.add(&folder, &rooms)).await?;
            }
            RemoveFromFolder { rooms } => {
                self.folders.update(client, sink, |f| f.remove(&rooms)).await?;
            }
            RenameFolder { folder, name } => {
                if name.trim().is_empty() {
                    bail!("Give the folder a name");
                }
                self.folders.update(client, sink, |f| f.rename(&folder, &name)).await?;
            }
            PinFolder { folder, pinned } => {
                self.folders.update(client, sink, |f| f.set_pinned(&folder, pinned)).await?;
            }
            MuteFolder { folder, muted } => {
                // The rooms' own mute is set by `Omnia::change_settings` (see `SettingsChange::room_mutes`).
                self.folders.update(client, sink, |f| f.set_muted(&folder, muted)).await?;
            }
            DeleteFolder { folder } => {
                self.folders.update(client, sink, |f| f.delete(&folder)).await?;
                // A deleted folder's hidden mark goes too, or it stays in the account data for good.
                if self.hidden.get().folders.contains(&folder) {
                    self.hidden.update(client, sink, |h| h.set_folder_hidden(&folder, false)).await?;
                }
            }
            Merge { room, other } => {
                self.merged.update(client, sink, |m| m.merge(&room, &other)).await?;
            }
            MergeAll { rooms } => {
                self.merged.update(client, sink, |m| m.merge_all(&rooms)).await?;
            }
            Unmerge { room } => {
                self.merged.update(client, sink, |m| m.unmerge(&room)).await?;
            }
            TakeOut { room } => {
                self.merged.update(client, sink, |m| m.take_out(&room)).await?;
            }
            SetChatName { room, name } => {
                self.overrides.update(client, sink, |o| o.set_name(&room, name.as_deref())).await?;
            }
            SetChatPhoto { room, mxc_url } => {
                self.overrides.update(client, sink, |o| o.set_avatar(&room, mxc_url.as_deref())).await?;
            }
            ResetChat { room } => {
                self.overrides.update(client, sink, |o| o.reset(&room)).await?;
            }
            SetContactName { rooms, name } => {
                self.contacts.update(client, sink, |c| *c = c.with_rename(&rooms, name.as_deref())).await?;
            }
            LinkContact { rooms, other_rooms } => {
                self.contacts.update(client, sink, |c| *c = c.with_link(&rooms, &other_rooms)).await?;
            }
            SeparateContact { rooms, other_rooms } => {
                self.contacts.update(client, sink, |c| *c = c.with_separated(&rooms, &other_rooms)).await?;
            }
            SetChatTheme { room, color, wallpaper, dim } => {
                self.chat_themes.update(client, sink, |t| t.set(&room, color.as_deref(), wallpaper.as_deref(), dim)).await?;
            }
            SetReminder { room, name, at, snooze } => {
                self.reminders.update(client, sink, |r| r.set_all(&[(room, name)], at, snooze, now)).await?;
            }
            SetReminders { chats, at, snooze } => {
                let chats: Vec<(String, Option<String>)> = chats.into_iter().map(|c| (c.room, c.name)).collect();
                self.reminders.update(client, sink, |r| r.set_all(&chats, at, snooze, now)).await?;
            }
            ArchiveAll { rooms, archived } => {
                self.archived
                    .update(client, sink, |a| {
                        for room in &rooms {
                            a.set_archived(room, archived, now);
                        }
                    })
                    .await?;
            }
            SetNetworkNotifications { network, level } => {
                self.network_notifications.update(client, sink, |n| n.set(&network, level)).await?;
            }
            SetFavouriteReactions { favourites } => {
                self.reactions.update(client, sink, |r| r.set(favourites)).await?;
            }
            ReportAd { text, links, event_id } => {
                self.ads.update(client, sink, |a| a.report(text.as_deref(), &links, event_id.as_deref(), now)).await?;
            }
            RemoveReportedAd { at, text } => {
                self.ads.update(client, sink, |a| a.remove(at, &text)).await?;
            }
            NotAnAd { event_id } => {
                AdFilter::forget_hidden(&event_id);
                self.ads.update(client, sink, |a| a.mark_not_ad(&event_id)).await?;
            }
            SetHideMarkedAds { hide } => {
                self.ads.update(client, sink, |a| a.set_hide_marked(hide)).await?;
            }
            SetPlayback { volume, muted } => {
                self.playback.update(client, sink, |p| p.set(volume, muted)).await?;
            }
            SetBottomBar { views } => {
                self.bottom_bar.update(client, sink, |b| b.set(views)).await?;
            }
            AddThemes { themes } => {
                // Checked first, so a refused import writes nothing.
                self.themes.get().add(&themes)?;
                // (Against the server's newer copy too; past the limit there it's left as it is.)
                self.themes.update(client, sink, |t| {
                    let _ = t.add(&themes);
                }).await?;
            }
            RemoveTheme { name } => {
                self.themes.update(client, sink, |t| t.remove(&name)).await?;
            }
        }
        Ok(())
    }
}

impl Default for OmniaData {
    fn default() -> Self {
        Self::new()
    }
}

/// A change to omnia's synced settings, as the UI sends it: `{"type": "archive", "room": "!a:x", "archived": true}`.
/// A merged chat's settings are keyed by its main room; `rooms` lists every room of the chats it's about.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SettingsChange {
    Archive { room: String, archived: bool },
    Hide { rooms: Vec<String>, hidden: bool },
    HideFolder { folder: String, hidden: bool },
    CreateFolder { name: String, rooms: Vec<String> },
    AddToFolder { folder: String, rooms: Vec<String> },
    RemoveFromFolder { rooms: Vec<String> },
    RenameFolder { folder: String, name: String },
    PinFolder { folder: String, pinned: bool },
    MuteFolder { folder: String, muted: bool },
    DeleteFolder { folder: String },
    Merge { room: String, other: String },
    /// Merges all these rooms (the review's ticked chats' main rooms) into the first one's chat, in one write.
    MergeAll { rooms: Vec<String> },
    Unmerge { room: String },
    TakeOut { room: String },
    SetChatName { room: String, name: Option<String> },
    SetChatPhoto { room: String, mxc_url: Option<String> },
    ResetChat { room: String },
    /// People: names the person whose chats are `rooms` (blank or none goes back to their newest chat's name).
    SetContactName { rooms: Vec<String>, name: Option<String> },
    /// People, "Add a chat": the chats `other_rooms` are the same person as `rooms`.
    LinkContact { rooms: Vec<String>, other_rooms: Vec<String> },
    /// People, "Not this person": the chat `rooms` is a different person from `other_rooms`.
    SeparateContact { rooms: Vec<String>, other_rooms: Vec<String> },
    /// A chat's theme: its colour (`#RRGGBB`), photo (`mxc://`) and how much the photo is dimmed (0.0 to 0.6), or
    /// `color: null` to go back to omnia's own.
    SetChatTheme {
        room: String,
        color: Option<String>,
        wallpaper: Option<String>,
        #[serde(default)]
        dim: Option<f32>,
    },
    /// A reminder, or with `snooze` a snooze (the chat is hidden until `at`); `at: null` clears it.
    SetReminder {
        room: String,
        name: Option<String>,
        at: Option<i64>,
        #[serde(default)]
        snooze: bool,
    },
    /// The same for several chats (a selection's), in one write.
    SetReminders {
        chats: Vec<ReminderChat>,
        at: Option<i64>,
        #[serde(default)]
        snooze: bool,
    },
    /// Archives or brings back several chats (a selection's), in one write.
    ArchiveAll { rooms: Vec<String>, archived: bool },
    SetNetworkNotifications { network: String, level: NotifyLevel },
    SetFavouriteReactions { favourites: Vec<String> },
    /// "Report as ad": the message's text or caption, the links the user ticked, and the message.
    ReportAd { text: Option<String>, links: Vec<String>, event_id: Option<String> },
    /// A reported ad, by when it was reported and its text.
    RemoveReportedAd { at: i64, text: String },
    NotAnAd { event_id: String },
    SetHideMarkedAds { hide: bool },
    /// How loud videos and audio play (0 to 1), and whether they're muted.
    SetPlayback { volume: f64, muted: bool },
    /// The views shown on the rail / phone bottom bar, in order (`app.omnia.bottom_bar`).
    SetBottomBar { views: Vec<String> },
    /// Imported colour themes (each `{"name", "type", "colors", "tokens", "dark"}`), each replacing one of its name.
    AddThemes { themes: Vec<serde_json::Value> },
    RemoveTheme { name: String },
}

/// A chat in [`SettingsChange::SetReminders`]: its main room and name.
#[derive(Clone, Debug, Deserialize)]
pub struct ReminderChat {
    pub room: String,
    pub name: Option<String>,
}

impl SettingsChange {
    /// The rooms whose Matrix per-room mute this change sets or clears, as omnia-android's `OmniaFoldersPresenter`
    /// does: a muted folder mutes its chats so the server sends no push for them. Muting or unmuting a folder does
    /// its rooms; a chat added to a muted folder is muted; a chat leaving a muted folder (moved, taken out, or the
    /// folder deleted) gets the default back, but only the chats that were in a muted folder: one the user muted on its
    /// own stays muted (omnia-android's faef5af4f3). `folders` is the state before the change.
    pub fn room_mutes(&self, folders: &Folders) -> Option<(Vec<String>, bool)> {
        let folder = |id: &str| folders.folders.iter().find(|f| f.id == id);
        // The rooms among `rooms` that are in a muted folder now.
        let from_muted_folder = |rooms: &[String]| -> Vec<String> {
            let in_muted = |room: &String| folders.folders.iter().any(|f| f.muted && f.rooms.contains(room));
            rooms.iter().filter(|room| in_muted(room)).cloned().collect()
        };
        let unmuted = |rooms: &[String]| Some(from_muted_folder(rooms)).filter(|r| !r.is_empty()).map(|r| (r, false));
        match self {
            SettingsChange::MuteFolder { folder: id, muted } => folder(id).map(|f| (f.rooms.clone(), *muted)),
            SettingsChange::AddToFolder { folder: id, rooms } => {
                if folder(id).is_some_and(|f| f.muted) { Some((rooms.clone(), true)) } else { unmuted(rooms) }
            }
            SettingsChange::CreateFolder { rooms, .. } | SettingsChange::RemoveFromFolder { rooms } => unmuted(rooms),
            SettingsChange::DeleteFolder { folder: id } => folder(id).filter(|f| f.muted).map(|f| (f.rooms.clone(), false)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muted_folders_mute_their_rooms() {
        let mut folders = Folders::default();
        folders.create_with_id("quiet", "Quiet", &["!a".into(), "!b".into()]);
        folders.set_muted("quiet", true);
        folders.create_with_id("loud", "Loud", &["!c".into()]);
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mutes = |change: SettingsChange| change.room_mutes(&folders);

        assert_eq!(mutes(SettingsChange::MuteFolder { folder: "loud".into(), muted: true }), Some((s(&["!c"]), true)));
        assert_eq!(mutes(SettingsChange::MuteFolder { folder: "quiet".into(), muted: false }), Some((s(&["!a", "!b"]), false)));
        assert_eq!(mutes(SettingsChange::AddToFolder { folder: "quiet".into(), rooms: s(&["!x"]) }), Some((s(&["!x"]), true)));
        assert_eq!(mutes(SettingsChange::AddToFolder { folder: "loud".into(), rooms: s(&["!a"]) }), Some((s(&["!a"]), false)));
        assert_eq!(mutes(SettingsChange::AddToFolder { folder: "loud".into(), rooms: s(&["!x"]) }), None);
        // Only the chats that were in a muted folder are unmuted: one muted on its own (!x) stays muted.
        assert_eq!(mutes(SettingsChange::AddToFolder { folder: "loud".into(), rooms: s(&["!x", "!a"]) }), Some((s(&["!a"]), false)));
        assert_eq!(mutes(SettingsChange::RemoveFromFolder { rooms: s(&["!x", "!b"]) }), Some((s(&["!b"]), false)));
        assert_eq!(mutes(SettingsChange::CreateFolder { name: "N".into(), rooms: s(&["!c", "!a"]) }), Some((s(&["!a"]), false)));
        assert_eq!(mutes(SettingsChange::RemoveFromFolder { rooms: s(&["!b"]) }), Some((s(&["!b"]), false)));
        assert_eq!(mutes(SettingsChange::RemoveFromFolder { rooms: s(&["!c"]) }), None);
        assert_eq!(mutes(SettingsChange::CreateFolder { name: "N".into(), rooms: s(&["!a"]) }), Some((s(&["!a"]), false)));
        assert_eq!(mutes(SettingsChange::DeleteFolder { folder: "quiet".into() }), Some((s(&["!a", "!b"]), false)));
        assert_eq!(mutes(SettingsChange::DeleteFolder { folder: "loud".into() }), None);
        assert_eq!(mutes(SettingsChange::RenameFolder { folder: "quiet".into(), name: "Q".into() }), None);
    }

    #[test]
    fn changes_read_as_the_ui_sends_them() {
        let change: SettingsChange =
            serde_json::from_str(r#"{"type": "setReminder", "room": "!a:x", "name": "Mum", "at": 5}"#).unwrap();
        assert!(matches!(change, SettingsChange::SetReminder { at: Some(5), snooze: false, .. }));
        let change: SettingsChange = serde_json::from_str(
            r#"{"type": "setReminders", "chats": [{"room": "!a:x", "name": "Mum"}, {"room": "!b:x", "name": null}], "at": 5, "snooze": true}"#,
        )
        .unwrap();
        assert!(matches!(&change, SettingsChange::SetReminders { chats, at: Some(5), snooze: true } if chats.len() == 2));
        let change: SettingsChange = serde_json::from_str(r#"{"type": "archiveAll", "rooms": ["!a:x"], "archived": true}"#).unwrap();
        assert!(matches!(change, SettingsChange::ArchiveAll { archived: true, .. }));
        let change: SettingsChange =
            serde_json::from_str(r#"{"type": "setChatPhoto", "room": "!a:x", "mxcUrl": null}"#).unwrap();
        assert!(matches!(change, SettingsChange::SetChatPhoto { mxc_url: None, .. }));
        let change: SettingsChange = serde_json::from_str(
            r#"{"type": "setNetworkNotifications", "network": "telegram", "level": "mentionsOnly"}"#,
        )
        .unwrap();
        assert!(matches!(change, SettingsChange::SetNetworkNotifications { level: NotifyLevel::MentionsOnly, .. }));
        let change: SettingsChange = serde_json::from_str(r#"{"type": "setContactName", "rooms": ["!a:x"], "name": null}"#).unwrap();
        assert!(matches!(change, SettingsChange::SetContactName { name: None, .. }));
        let change: SettingsChange =
            serde_json::from_str(r#"{"type": "separateContact", "rooms": ["!a:x"], "otherRooms": ["!b:x"]}"#).unwrap();
        assert!(matches!(change, SettingsChange::SeparateContact { .. }));
        let change: SettingsChange = serde_json::from_str(r#"{"type": "setPlayback", "volume": 0.4, "muted": false}"#).unwrap();
        assert!(matches!(change, SettingsChange::SetPlayback { muted: false, .. }));
        let change: SettingsChange =
            serde_json::from_str(r#"{"type": "setBottomBar", "views": ["inbox", "archive"]}"#).unwrap();
        assert!(matches!(change, SettingsChange::SetBottomBar { views } if views == vec!["inbox", "archive"]));
    }

    #[test]
    fn every_type_is_live() {
        let prefix = crate::omnia::account_data::prefix();
        let types: Vec<String> = OmniaData::new().all().iter().map(|s| s.event_type()).collect();
        assert_eq!(types.len(), 20);
        assert!(types.iter().all(|t| t.starts_with(&prefix)));
    }
}
