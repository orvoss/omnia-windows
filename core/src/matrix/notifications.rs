//! Desktop notifications: the SDK's push rule results for each synced event, put through omnia's rules
//! ([`crate::omnia::notification_rules`]) and handed to the shell as [`CoreEvent::Notify`]; reminders that come due;
//! and clearing a chat's toasts once it's read (here or on another device).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result};
use matrix_sdk::{
    Client, Room,
    ruma::{
        events::{
            AnyStrippedStateEvent, AnySyncMessageLikeEvent, AnySyncTimelineEvent, SyncMessageLikeEvent,
            reaction::OriginalSyncReactionEvent,
            room::{
                member::MembershipState,
                message::{MessageType, Relation},
            },
        },
        push::Action,
        serde::Raw,
    },
    deserialized_responses::RawAnySyncOrStrippedTimelineEvent,
    notification_settings::RoomNotificationMode,
    sync::Notification,
};
use matrix_sdk_base::RoomInfoNotableUpdateReasons;
use tracing::{debug, warn};

use super::account_data::now_ms;
use super::describe::{describe_message, is_reel_preview, strip_reply_fallback};
use super::kept::Kept;
use super::omnia_data::OmniaData;
use crate::events::{CoreEvent, Sink};
use crate::omnia::display_names;
use crate::omnia::hidden::HiddenIndex;
use crate::omnia::network::Network;
use crate::omnia::notification_rules::{self, Context, Incoming, NotificationRules, ReactionFacts, Toast};
use crate::omnia::reaction_notifications;

/// How often reminders are checked against the clock.
const REMINDER_CHECK: Duration = Duration::from_secs(15);
/// How often chats with toasts are checked for having been read.
const READ_CHECK: Duration = Duration::from_secs(30);
/// A toast stays at least this long: the room's unread counts can lag the message (omnia-android's
/// `clearReadRoomsNotifications` waits the same).
const KEEP_TOAST_MS: i64 = 60_000;
/// The same for a read receipt or unread marker that changes while the toast is up: it's the user reading, so it
/// only has to be later than the message's own sync.
const READ_CHANGE_HOLD_MS: i64 = 3_000;

/// What notifications depend on besides the account data: when the session started, the chat on screen, and which
/// chats have toasts up.
pub struct Notifier {
    started_at: i64,
    /// The open chat's room, if the window is in front.
    open_room: Mutex<Option<String>>,
    in_front: std::sync::atomic::AtomicBool,
    /// Chats (their notification room) with toasts, and when the latest was posted.
    posted: Mutex<HashMap<String, i64>>,
}

impl Default for Notifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier {
    pub fn new() -> Self {
        Self {
            started_at: now_ms(),
            open_room: Mutex::new(None),
            in_front: std::sync::atomic::AtomicBool::new(true),
            posted: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_open_room(&self, room: Option<String>) {
        *self.open_room.lock().unwrap_or_else(|e| e.into_inner()) = room;
    }

    pub fn set_in_front(&self, in_front: bool) {
        self.in_front.store(in_front, std::sync::atomic::Ordering::Relaxed);
    }

    fn open_room(&self) -> Option<String> {
        if !self.in_front.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.open_room.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn posted(&self, room: &str) {
        self.posted.lock().unwrap_or_else(|e| e.into_inner()).insert(room.to_owned(), now_ms());
    }

    /// Forgets `room`'s toasts and tells the shell to take them down.
    pub fn clear(&self, sink: &Sink, room: &str) {
        if self.posted.lock().unwrap_or_else(|e| e.into_inner()).remove(room).is_some() {
            sink(CoreEvent::ClearNotifications { room_id: room.to_owned() });
        }
    }
}

/// Runs `f` with omnia's notification rules as the settings are now.
pub fn with_rules<T>(data: &OmniaData, f: impl FnOnce(&NotificationRules<'_>) -> T) -> T {
    let (hidden, folders, merged) = (data.hidden.get(), data.folders.get(), data.merged.get());
    let (networks, overrides) = (data.network_notifications.get(), data.overrides.get());
    let rules = NotificationRules { hidden: &hidden, folders: &folders, merged: &merged, networks: &networks, overrides: &overrides };
    f(&rules)
}

/// Shows a toast for each synced event the push rules say notifies, if omnia's rules agree. Others' messages are kept
/// for the deleted messages feature too, as the phone's notification resolver does.
pub async fn register(client: &Client, sink: Sink, data: Arc<OmniaData>, notifier: Arc<Notifier>, kept: Arc<Kept>) {
    client
        .register_notification_handler(move |notification: Notification, room: Room, client: Client| {
            let (sink, data, notifier, kept) = (sink.clone(), data.clone(), notifier.clone(), kept.clone());
            async move {
                let Some(own) = client.user_id().map(|u| u.to_string()) else { return };
                keep(&kept, &notification, &room, &own, &data);
                let Some(incoming) = read(&notification, &room, &own, &data).await else { return };
                let open = notifier.open_room();
                let context = Context { own_user: &own, now: now_ms(), started_at: notifier.started_at, open_room: open.as_deref() };
                match with_rules(&data, |rules| notification_rules::decide(rules, &incoming, &context)) {
                    Ok(toast) => {
                        notifier.posted(&toast.room_id);
                        sink(CoreEvent::Notify { toast });
                    }
                    Err(skip) => debug!("No toast for {:?} in {}: {skip:?}", incoming.event_id, incoming.room_id),
                }
            }
        })
        .await;
}

/// Shows a toast for a reaction to one of the user's messages ("Reacted ❤️ to “…”", like Messenger and Instagram).
/// The phone gets these pushed by omnia-server's `reaction_to_me` rule; the SDK can't evaluate that rule's related
/// event condition, so this reads each synced reaction, then the message it's on from the server, and keeps those on
/// the user's own messages. The same omnia rules as for messages apply.
pub async fn register_reactions(client: &Client, sink: Sink, data: Arc<OmniaData>, notifier: Arc<Notifier>) {
    client.add_event_handler(move |event: OriginalSyncReactionEvent, raw: matrix_sdk::event_handler::RawEvent, room: Room, client: Client| {
        let (sink, data, notifier) = (sink.clone(), data.clone(), notifier.clone());
        async move {
            let Some(own) = client.user_id().map(|u| u.to_string()) else { return };
            let sent_at = i64::from(event.origin_server_ts.0);
            // Everything that rules a toast out without the reacted message (own, a catch-up's old ones, muted,
            // hidden or open chats, silenced networks) is checked first, so those reactions cost no request.
            let facts = ReactionFacts {
                room_id: room.room_id().as_str(),
                sender: event.sender.as_str(),
                sent_at,
                muted: room.cached_user_defined_notification_mode() == Some(RoomNotificationMode::Mute),
            };
            let open = notifier.open_room();
            let early = Context { own_user: &own, now: now_ms(), started_at: notifier.started_at, open_room: open.as_deref() };
            if let Some(skip) = with_rules(&data, |rules| notification_rules::skip_reaction_early(rules, &facts, &early)) {
                debug!("No toast for the reaction {} in {}: {skip:?}", event.event_id, facts.room_id);
                return;
            }
            let Ok(reaction_json) = serde_json::from_str::<serde_json::Value>(raw.get()) else { return };
            let reacted_id = &event.content.relates_to.event_id;
            let reacted = match room.event(reacted_id, None).await {
                Ok(reacted) => reacted,
                Err(e) => {
                    debug!("Couldn't read {reacted_id} for a reaction's toast: {e:#}");
                    return;
                }
            };
            let Ok(reacted_json) = serde_json::from_str::<serde_json::Value>(reacted.raw().json().get()) else { return };
            let Some(reaction) = reaction_notifications::parse(&reaction_json, &reacted_json) else { return };
            if reaction.reacted_sender != own {
                return;
            }
            let mut incoming = base(&room, &data);
            incoming.sender = event.sender.to_string();
            incoming.event_id = Some(event.event_id.to_string());
            incoming.sent_at = sent_at;
            incoming.text = reaction.toast_text();
            incoming.is_reaction = true;
            complete(&mut incoming, &room).await;
            let open = notifier.open_room();
            let context = Context { own_user: &own, now: now_ms(), started_at: notifier.started_at, open_room: open.as_deref() };
            match with_rules(&data, |rules| notification_rules::decide(rules, &incoming, &context)) {
                Ok(toast) => {
                    notifier.posted(&toast.room_id);
                    sink(CoreEvent::Notify { toast });
                }
                Err(skip) => debug!("No toast for the reaction {:?} in {}: {skip:?}", incoming.event_id, incoming.room_id),
            }
        }
    });
}

/// Keeps a copy of a notifying message from someone else (omnia-android's `DefaultNotifiableEventResolver` hook): not
/// for hidden chats, and not for Telegram groups and channels, whose many messages would crowd the store.
fn keep(kept: &Arc<Kept>, notification: &Notification, room: &Room, own: &str, data: &OmniaData) {
    let RawAnySyncOrStrippedTimelineEvent::Sync(raw) = &notification.event else { return };
    let Ok(AnySyncTimelineEvent::MessageLike(AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(message)))) =
        raw.deserialize()
    else {
        return;
    };
    let sender = message.sender.as_str();
    if sender == own || matches!(message.content.relates_to, Some(Relation::Replacement(_))) {
        return;
    }
    let room_id = room.room_id().to_string();
    let hidden = {
        let (hidden, folders) = (data.hidden.get(), data.folders.get());
        HiddenIndex::new(&hidden, &folders.folders).is_hidden(std::slice::from_ref(&room_id))
    };
    let group = room.direct_targets_length() == 0;
    if hidden || (group && Network::of_user(sender) == Some(Network::Telegram)) {
        return;
    }
    let sent_at = i64::from(message.origin_server_ts.0);
    kept.keep(&room_id, message.event_id.as_str(), sender, sent_at, &message.content.msgtype, true);
}

/// The facts the rules need about a notifying event, or `None` for an event that never makes a toast.
async fn read(notification: &Notification, room: &Room, own: &str, data: &OmniaData) -> Option<Incoming> {
    let actions = &notification.actions;
    let mut incoming = Incoming {
        is_mention_or_reply: actions.iter().any(Action::is_highlight),
        push_noisy: actions.iter().any(|a| a.sound().is_some()),
        ..base(room, data)
    };
    match &notification.event {
        RawAnySyncOrStrippedTimelineEvent::Sync(raw) => read_sync(raw, &mut incoming)?,
        RawAnySyncOrStrippedTimelineEvent::Stripped(raw) => {
            let Ok(AnyStrippedStateEvent::RoomMember(member)) = raw.deserialize() else { return None };
            if member.content.membership != MembershipState::Invite || member.state_key != own {
                return None;
            }
            incoming.sender = member.sender.to_string();
            incoming.is_invite = true;
            incoming.sent_at = now_ms();
        }
    }
    complete(&mut incoming, room).await;
    Some(incoming)
}

/// What every toast starts from: the room's facts.
fn base(room: &Room, data: &OmniaData) -> Incoming {
    Incoming {
        room_id: room.room_id().to_string(),
        is_dm: room.direct_targets_length() > 0,
        room_avatar: room.avatar_url().map(|u| u.to_string()),
        network: data.rooms.get().get(room.room_id().as_str()).and_then(|f| f.network),
        ..Incoming::default()
    }
}

/// Fills in the sender's name and picture, the room's name, and bridged-DM status once the sender is known.
async fn complete(incoming: &mut Incoming, room: &Room) {
    if !incoming.is_dm && room.active_members_count() <= 3 && !room.is_space() {
        let bridged_sender = Network::of_user(&incoming.sender).is_some() && !Network::is_bridge_bot(&incoming.sender);
        if bridged_sender {
            incoming.is_dm = true;
        } else {
            let heroes: Vec<String> = room.heroes().await.into_iter().map(|h| h.user_id.to_string()).collect();
            incoming.is_dm = is_bridged_dm(room.active_members_count(), false, &incoming.sender, &heroes);
        }
    }
    if let Ok(sender) = matrix_sdk::ruma::UserId::parse(&incoming.sender)
        && let Ok(Some(member)) = room.get_member_no_sync(&sender).await
    {
        incoming.sender_name = member.display_name().map(display_names::clean).unwrap_or_default();
        incoming.sender_avatar = member.avatar_url().map(|u| u.to_string());
    }
    if incoming.sender_name.is_empty() {
        incoming.sender_name = localpart(&incoming.sender).to_owned();
    }
    incoming.room_name = match room.cached_display_name() {
        Some(name) => display_names::clean(&name.to_string()),
        None => room.display_name().await.map(|n| display_names::clean(&n.to_string())).unwrap_or_default(),
    };
}

/// Whether a room with `active_members` members is a bridged DM (the user, one other person, and the bridge bot —
/// at most 3 members — excluding a bridge bot's own chat and spaces), matching `room_list::chat_row`.
fn is_bridged_dm(active_members: u64, is_space: bool, sender: &str, heroes: &[String]) -> bool {
    if active_members > 3 || is_space {
        return false;
    }
    if Network::of_user(sender).is_some() && !Network::is_bridge_bot(sender) {
        return true;
    }
    heroes.iter().any(|h| Network::is_bridge_bot(h)) && !heroes.iter().all(|h| Network::is_bridge_bot(h))
}

/// Fills in a timeline event's sender, time, text and kind; `None` for kinds that don't make toasts.
fn read_sync(raw: &Raw<AnySyncTimelineEvent>, incoming: &mut Incoming) -> Option<()> {
    let AnySyncTimelineEvent::MessageLike(event) = raw.deserialize().ok()? else { return None };
    incoming.sender = event.sender().to_string();
    incoming.event_id = Some(event.event_id().to_string());
    incoming.sent_at = i64::from(event.origin_server_ts().0);
    incoming.text = match &event {
        AnySyncMessageLikeEvent::RoomMessage(SyncMessageLikeEvent::Original(message)) => {
            incoming.is_edit = matches!(message.content.relates_to, Some(Relation::Replacement(_)));
            let mut msgtype: MessageType = message.content.msgtype.clone();
            let is_reply = match message.content.relates_to.as_ref() {
                Some(Relation::Reply { .. }) => true,
                Some(Relation::Thread(thread)) => thread.in_reply_to.is_some(),
                _ => false,
            };
            if is_reply {
                strip_reply_fallback(&mut msgtype);
            }
            incoming.body = Some(msgtype.body().to_owned());
            incoming.is_reel = is_reel_preview(&msgtype);
            describe_message(&msgtype)
        }
        // Not decrypted (yet): the keys may come later, but the toast can't wait for them.
        AnySyncMessageLikeEvent::RoomEncrypted(_) => "New message".to_owned(),
        AnySyncMessageLikeEvent::Sticker(_) => "Sticker".to_owned(),
        AnySyncMessageLikeEvent::UnstablePollStart(_) | AnySyncMessageLikeEvent::PollStart(_) => "Poll".to_owned(),
        AnySyncMessageLikeEvent::CallInvite(_) => "Call".to_owned(),
        _ => return None,
    };
    Some(())
}

fn localpart(user_id: &str) -> &str {
    user_id.trim_start_matches('@').split(':').next().unwrap_or(user_id)
}

/// Takes down the toasts of chats that have been read (every room of a merged chat), here or on another device. The
/// phone learns of a read elsewhere from Synapse's unread-count push; the desktop syncs, so a read receipt or unread
/// marker changing in a room's info (what a read on another device does) is checked at once, and every 30 s besides.
pub async fn run_read_check(client: Client, sink: Sink, data: Arc<OmniaData>, notifier: Arc<Notifier>) {
    let mut tick = tokio::time::interval(READ_CHECK);
    let mut updates = client.room_info_notable_update_receiver();
    loop {
        let (hold, changed) = tokio::select! {
            _ = tick.tick() => (KEEP_TOAST_MS, None),
            update = updates.recv() => match update {
                Ok(update) if update.reasons.intersects(READ_CHANGES) => (READ_CHANGE_HOLD_MS, Some(update.room_id.to_string())),
                Ok(_) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => (KEEP_TOAST_MS, None),
                Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
            },
        };
        let now = now_ms();
        let posted: Vec<(String, i64)> = notifier.posted.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(r, t)| (r.clone(), *t)).collect();
        for (room, at) in posted {
            if !may_clear(at, now, hold) {
                continue;
            }
            let rooms = with_rules(&data, |rules| rules.chat_rooms(&room));
            if let Some(changed) = &changed
                && !rooms.contains(changed)
            {
                continue;
            }
            let read = rooms.iter().all(|id| {
                matrix_sdk::ruma::RoomId::parse(id).ok().and_then(|id| client.get_room(&id)).is_none_or(|r| {
                    r.num_unread_notifications() == 0 && r.num_unread_mentions() == 0 && !r.is_marked_unread()
                })
            });
            if read {
                notifier.clear(&sink, &room);
            }
        }
    }
}

/// What in a room's info means the user's reading changed: a read receipt or unread marker update.
const READ_CHANGES: RoomInfoNotableUpdateReasons =
    RoomInfoNotableUpdateReasons::READ_RECEIPT.union(RoomInfoNotableUpdateReasons::UNREAD_MARKER);

/// Whether a chat's toasts, the latest posted at `posted_at`, may be taken down at `now` when its rooms are read: not
/// until `hold` has passed, as a room's unread counts can lag the message that made the toast.
fn may_clear(posted_at: i64, now: i64, hold: i64) -> bool {
    now - posted_at >= hold
}

/// Shows each reminder when it comes due while omnia runs, and one that came due while it didn't if it's less than
/// a day late, once per device (the account data keeps reminders a day after they're due).
pub async fn run_reminders(sink: Sink, data: Arc<OmniaData>) {
    let path = shown_path();
    let mut shown = read_shown(&path).await;
    let mut tick = tokio::time::interval(REMINDER_CHECK);
    loop {
        tick.tick().await;
        if !data.reminders.is_loaded() {
            continue;
        }
        let (reminders, now) = (data.reminders.get(), now_ms());
        let due: Vec<Toast> = notification_rules::due_reminders(&reminders, &shown, now)
            .into_iter()
            .map(|reminder| {
                shown.insert(notification_rules::reminder_key(reminder));
                with_rules(&data, |rules| notification_rules::reminder_toast(rules, &reminder.room_id, reminder.name.as_deref(), reminder.is_snooze()))
            })
            .collect();
        if due.is_empty() {
            continue;
        }
        for toast in due {
            sink(CoreEvent::Notify { toast });
        }
        // Keys of reminders the account data no longer has can go: they'll never be due again.
        shown.retain(|key| reminders.reminders.values().any(|r| notification_rules::reminder_key(r) == *key));
        if let Err(e) = write_shown(&path, &shown).await {
            warn!("Couldn't save the shown reminders: {e:#}");
        }
    }
}

fn shown_path() -> PathBuf {
    super::store::data_dir().join("reminders_shown.json")
}

async fn read_shown(path: &PathBuf) -> HashSet<String> {
    let Ok(bytes) = tokio::fs::read(path).await else { return HashSet::new() };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

async fn write_shown(path: &PathBuf, shown: &HashSet<String>) -> Result<()> {
    if let Some(dir) = path.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    tokio::fs::write(path, serde_json::to_vec(shown)?).await.context("writing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_toast_waits_out_its_hold_before_it_is_taken_down() {
        assert!(!may_clear(1_000, 1_000 + KEEP_TOAST_MS - 1, KEEP_TOAST_MS));
        assert!(may_clear(1_000, 1_000 + KEEP_TOAST_MS, KEEP_TOAST_MS));
        // A read receipt arriving with the message's own sync is too early; one a moment later is the user reading.
        assert!(!may_clear(1_000, 1_500, READ_CHANGE_HOLD_MS));
        assert!(may_clear(1_000, 1_000 + READ_CHANGE_HOLD_MS, READ_CHANGE_HOLD_MS));
    }

    #[test]
    fn bridged_three_member_rooms_are_dms_groups_and_bot_chats_are_not() {
        let ig_user = "@instagram_1:example.com";
        let ig_bot = "@instagrambot:example.com";
        assert!(is_bridged_dm(3, false, ig_user, &[]));
        assert!(is_bridged_dm(3, false, "@alice:x", &[ig_bot.into(), ig_user.into()]));
        // 4+ members is a group chat.
        assert!(!is_bridged_dm(4, false, ig_user, &[ig_bot.into(), ig_user.into()]));
        // A bridge bot's own chat (only the bot + user) and spaces aren't bridged DMs.
        assert!(!is_bridged_dm(2, false, ig_bot, &[ig_bot.into()]));
        assert!(!is_bridged_dm(3, true, ig_user, &[ig_bot.into(), ig_user.into()]));
        // A plain 3-person Matrix group isn't a bridged DM.
        assert!(!is_bridged_dm(3, false, "@alice:x", &["@alice:x".into(), "@bob:x".into()]));
    }
}
