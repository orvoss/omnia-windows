//! The open chat's timeline as omnia shows it: the SDK's items put in send order with bridge noise hidden and day
//! dividers rebuilt ([`arranged_for_omnia`]), each turned into a plain [`TimelineEntry`] for the UI, and sent as keyed
//! diffs so a new message or reaction only touches its own row.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{Local, Offset, TimeZone};
use eyeball_im::Vector;
use matrix_sdk::Room;
use matrix_sdk::ruma::events::room::message::{FormattedBody, MessageFormat, MessageType};
use matrix_sdk::ruma::{OwnedEventId, OwnedUserId, UserId};
use matrix_sdk_ui::timeline::{
    EventSendState, EventTimelineItem, MsgLikeContent, MsgLikeKind, TimelineDetails, TimelineItem,
    TimelineItemContent, TimelineItemKind, VirtualTimelineItem,
};
use ruma_html::{HtmlSanitizerMode, RemoveReplyFallback, sanitize_html};
use serde::Serialize;

use super::describe::{describe, describe_message};
use super::kept::RoomKept;
use super::facts;
use super::media::{MediaRef, MediaRegistry};
use super::room_list::sender_name;
use crate::omnia::delivery::{self, Delivery, DeliveryFact};
use crate::omnia::display_names;
use crate::omnia::imported_history::{Shield, keeps_shield};
use crate::omnia::reels;
use crate::omnia::network::Network;
use crate::omnia::merged_timeline::{self, MemberItems, merge_timeline_items, other_room_id};
use crate::omnia::link_previews::{link_previews_in, preview_url_in};
use crate::omnia::message_visibility;
use crate::omnia::timeline_order::{self, TimelineEventFacts, arranged_for_omnia, local_day};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TimelineEntry {
    Event(Box<EventEntry>),
    /// `time_gap`: just a time, before a message sent an hour or more after the one before it (see
    /// [`timeline_order::TIME_GAP_MS`]); else a new day, with its first message's time.
    DayDivider { id: String, timestamp: u64, time_gap: bool },
    ReadMarker { id: String },
    TimelineStart { id: String },
}

impl TimelineEntry {
    pub fn id(&self) -> &str {
        match self {
            TimelineEntry::Event(e) => &e.id,
            TimelineEntry::DayDivider { id, .. } | TimelineEntry::ReadMarker { id } | TimelineEntry::TimelineStart { id } => {
                id
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventEntry {
    /// Stable across updates of the same item (the SDK's unique id); the UI's key and the id the commands take.
    pub id: String,
    pub event_id: Option<String>,
    pub sender: String,
    pub sender_name: String,
    pub sender_avatar: Option<String>,
    pub own: bool,
    pub timestamp: u64,
    pub content: Content,
    /// One line of text for the message (copy, previews of replies to it, the menu's header).
    pub summary: String,
    pub reply_to: Option<ReplyTo>,
    pub reactions: Vec<Reaction>,
    /// The newest reaction on the message, for its animation (omnia-android's `omniaNewestReaction`).
    pub newest_reaction: Option<NewestReaction>,
    /// The bridge's link previews of a text message: `None` when it sent none (the UI asks the server for the first
    /// link's), an empty list when it chose no preview.
    pub link_previews: Option<Vec<super::links::LinkPreview>>,
    /// The link to ask the server a preview of when the bridge sent none (`preview_url_in`): text messages only.
    pub link_preview_url: Option<String>,
    /// Replies in the thread this message starts.
    pub thread_replies: u32,
    /// Part of a thread (shown with a "In a thread" note in the main timeline).
    pub in_thread: bool,
    pub edited: bool,
    /// `sending`, `failed` or `sent`; `None` for remote events.
    pub send_state: Option<&'static str>,
    /// Who has read up to this message (not the user, not bridge bots).
    pub read_by: Vec<Person>,
    /// Own messages: `delivered` once the bridge handed it, or one after it, to its network (the bridge bot's
    /// receipt), `failed` when the bridge said it couldn't ([`crate::omnia::delivery`]).
    pub delivery: Option<Delivery>,
    /// It mentions the user.
    pub highlighted: bool,
    /// Only emoji (drawn big, without a bubble).
    pub only_emoji: bool,
    /// Deleted, and drawn from the copy omnia kept (dimmed, "Deleted" by the time, no reactions).
    pub deleted: bool,
    /// A shared Instagram or Facebook reel (a photo or video captioned with its link).
    pub reel: Option<Reel>,
    /// A Messenger or Instagram call (a notice from omnia-server's patched Meta bridges), drawn as a call card.
    pub call: Option<crate::omnia::call_logs::CallLog>,
    /// The SDK's warning about who really sent the message, unless omnia drops it (`imported_history::keeps_shield`).
    pub shield: Option<MessageShield>,
    /// The room the message is in: a merged chat has several, and a thread opens in its own room.
    pub room_id: Option<String>,
    /// In a merged chat, the network of the room the message is in (its badge beside the message).
    pub network: Option<Network>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reel {
    pub url: String,
    /// The bridge only sent its preview: asking it (`resolve_reel`) makes it edit the message into the video.
    pub unresolved: bool,
    /// The caption is nothing but the link, so it isn't shown.
    pub hide_caption: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageShield {
    /// Red (a real problem) or grey (a note).
    pub red: bool,
    /// The SDK's code: `sentInClear`, `unknownDevice`, `unsignedDevice`, `unverifiedIdentity`,
    /// `authenticityNotGuaranteed`, `verificationViolation` or `mismatchedSender`.
    pub code: &'static str,
}

/// What a message shows. `html` and `captionHtml` are sanitised to the tags the Matrix spec allows, without reply
/// fallbacks.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Content {
    Text { body: String, html: Option<String> },
    Emote { body: String, html: Option<String> },
    Notice { body: String, html: Option<String> },
    Image { media: MediaRef, thumbnail: Option<MediaRef>, width: Option<u64>, height: Option<u64>, caption: Option<String>, caption_html: Option<String>, filename: String },
    Video { media: MediaRef, thumbnail: Option<MediaRef>, width: Option<u64>, height: Option<u64>, duration_ms: Option<u64>, caption: Option<String>, caption_html: Option<String>, filename: String },
    Audio { media: MediaRef, duration_ms: Option<u64>, voice: bool, waveform: Vec<u16>, caption: Option<String>, filename: String },
    File { media: MediaRef, caption: Option<String>, caption_html: Option<String>, filename: String },
    Sticker { media: Option<MediaRef>, body: String, width: Option<u64>, height: Option<u64> },
    Location { body: String, geo_uri: String },
    Poll { question: String, disclosed: bool, max_selections: u64, answers: Vec<PollAnswer>, ended: bool, total_votes: u64 },
    Deleted,
    Undecryptable,
    /// Membership, profile and room changes, as one line.
    Info { text: String },
    Unsupported { text: String },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PollAnswer {
    pub id: String,
    pub text: String,
    pub votes: u64,
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplyTo {
    pub event_id: String,
    /// `None` while the message replied to is still loading or couldn't be found.
    pub sender_name: Option<String>,
    pub text: Option<String>,
    pub own: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reaction {
    pub key: String,
    pub count: usize,
    /// The user reacted with it.
    pub own: bool,
    /// Who reacted, oldest first (names, for the tooltip).
    pub senders: Vec<String>,
}

/// Who sent which emoji, and when (ms).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewestReaction {
    pub key: String,
    pub sender: String,
    pub timestamp: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub user_id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// Names and photos of people the timeline mentions without a profile of its own (readers, people who reacted).
#[derive(Default)]
pub struct Profiles {
    known: HashMap<OwnedUserId, (String, Option<String>)>,
    asked: HashSet<OwnedUserId>,
    /// Goes up when a profile is added, so cached entries that showed a user id are built again.
    pub version: u64,
}

impl Profiles {
    fn name(&self, user: &UserId, missing: &mut Vec<OwnedUserId>) -> (String, Option<String>) {
        match self.known.get(user) {
            Some(p) => p.clone(),
            None => {
                if !self.asked.contains(user) {
                    missing.push(user.to_owned());
                }
                (user.localpart().to_owned(), None)
            }
        }
    }

    fn learn(&mut self, user: &UserId, profile: &TimelineDetails<matrix_sdk_ui::timeline::Profile>) {
        if let TimelineDetails::Ready(p) = profile
            && !self.known.contains_key(user)
        {
            self.known.insert(user.to_owned(), (sender_name(user, profile), p.avatar_url.as_ref().map(|u| u.to_string())));
            self.version += 1;
        }
    }

    pub fn mark_asked(&mut self, users: &[OwnedUserId]) {
        self.asked.extend(users.iter().cloned());
    }

    pub fn insert(&mut self, user: OwnedUserId, name: String, avatar: Option<String>) {
        self.known.insert(user, (display_names::clean(&name), avatar));
        self.version += 1;
    }
}

/// Looks up the members `users` in `room` (from the local store; no requests).
pub async fn look_up(room: &Room, users: Vec<OwnedUserId>) -> Vec<(OwnedUserId, String, Option<String>)> {
    look_up_in(std::slice::from_ref(room), users).await
}

/// [`look_up`] in several rooms (a merged chat's): each person in the first room they're a member of.
pub async fn look_up_in(rooms: &[Room], users: Vec<OwnedUserId>) -> Vec<(OwnedUserId, String, Option<String>)> {
    let mut out = Vec::new();
    for user in users {
        for room in rooms {
            if let Ok(Some(member)) = room.get_member_no_sync(&user).await {
                let name = member.display_name().map(str::to_owned).unwrap_or_else(|| user.localpart().to_owned());
                out.push((user, name, member.avatar_url().map(|u| u.to_string())));
                break;
            }
        }
    }
    out
}

/// The open chat's timeline as last sent to the UI, and what's needed to build the next one.
pub struct TimelineView {
    pub items: Vector<Arc<TimelineItem>>,
    pub entries: Vec<TimelineEntry>,
    cache: HashMap<String, (Arc<TimelineItem>, u64, TimelineEntry)>,
    pub profiles: Profiles,
    media: Arc<MediaRegistry>,
    /// Replies whose original was asked for, so it's asked only once.
    fetched_replies: HashSet<OwnedEventId>,
    own_user: OwnedUserId,
    /// Keeps others' messages and draws deleted ones from their copies; none for chats that don't (tests).
    kept: Option<RoomKept>,
    /// The room `items` are from, given to each message.
    room_id: Option<String>,
    /// A merged chat's other rooms, interleaved with `items` ([`merge_timeline_items`]); and the main room's network.
    pub others: Vec<OtherRoom>,
    network: Option<Network>,
    /// The room whose latest loaded message is the newest, as of the last build (merged chats only).
    pub latest_message_room: Option<String>,
    /// The room of the newest message the other person sent, as of the last build (merged chats only).
    pub latest_incoming_room: Option<String>,
    /// [`message_visibility::shown`] as of the last build.
    show_all: bool,
}

/// One of a merged chat's rooms other than the one opened.
pub struct OtherRoom {
    pub room_id: String,
    pub network: Option<Network>,
    pub items: Vector<Arc<TimelineItem>>,
    kept: Option<RoomKept>,
}

impl OtherRoom {
    pub fn new(room_id: String, network: Option<Network>, items: Vector<Arc<TimelineItem>>, kept: RoomKept) -> Self {
        OtherRoom { room_id, network, items, kept: Some(kept) }
    }
}

/// The id of a room's "start of the chat" item, if it has loaded its whole history.
fn start_of(items: &Vector<Arc<TimelineItem>>) -> Option<String> {
    items
        .iter()
        .find(|i| matches!(i.kind(), TimelineItemKind::Virtual(VirtualTimelineItem::TimelineStart)))
        .map(|i| i.unique_id().0.clone())
}

/// Whether a room's timeline has loaded its whole history.
pub fn is_at_start(items: &Vector<Arc<TimelineItem>>) -> bool {
    start_of(items).is_some()
}

/// What building the entries found that needs async work.
#[derive(Default)]
pub struct Wanted {
    pub profiles: Vec<OwnedUserId>,
    pub replies: Vec<OwnedEventId>,
}

impl TimelineView {
    pub fn new(items: Vector<Arc<TimelineItem>>, media: Arc<MediaRegistry>, own_user: OwnedUserId) -> Self {
        TimelineView {
            items,
            entries: Vec::new(),
            cache: HashMap::new(),
            profiles: Profiles::default(),
            media,
            fetched_replies: HashSet::new(),
            own_user,
            kept: None,
            room_id: None,
            others: Vec::new(),
            network: None,
            latest_message_room: None,
            latest_incoming_room: None,
            show_all: false,
        }
    }

    /// Gives each message the room it's in.
    pub fn in_room(mut self, room_id: String) -> Self {
        self.room_id = Some(room_id);
        self
    }

    /// A merged chat: `others` interleaved with this room (whose network is `network`), each message marked with its
    /// network.
    pub fn merged_with(mut self, network: Option<Network>, others: Vec<OtherRoom>) -> Self {
        self.network = network;
        self.others = others;
        self
    }

    /// Keeps others' messages of this chat, and draws deleted ones from their copies.
    pub fn with_kept(mut self, kept: RoomKept) -> Self {
        self.kept = Some(kept);
        self
    }

    /// Changes when the server's copy of a deleted message arrives (never, for a view that keeps nothing).
    pub fn kept_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.kept.as_ref().map_or_else(|| tokio::sync::watch::channel(0).1, RoomKept::changes)
    }

    /// Builds the deleted messages without a copy again at the next [`build`](Self::build): the server's copy of one
    /// arrived.
    pub fn forget_deleted(&mut self) {
        self.cache.retain(|_, (_, _, entry)| !matches!(entry, TimelineEntry::Event(e) if e.content == Content::Deleted));
    }

    /// Builds the entries again from `items` and returns the new list (the caller diffs it against `entries`).
    pub fn build(&mut self, wanted: &mut Wanted) -> Vec<TimelineEntry> {
        // The deleted messages are built again when the choice changes.
        let show_all = message_visibility::shown();
        if show_all != self.show_all {
            self.show_all = show_all;
            self.cache.clear();
        }
        for item in self.items.iter().chain(self.others.iter().flat_map(|o| o.items.iter())) {
            if let Some(ev) = item.as_event() {
                self.profiles.learn(ev.sender(), ev.sender_profile());
            }
        }
        // Each item by its id in this list, with the merged chat's room it's from (`None`: the main room).
        let mut by_id: HashMap<String, (&Arc<TimelineItem>, Option<usize>)> =
            self.items.iter().map(|i| (i.unique_id().0.clone(), (i, None))).collect();
        let main_facts: Vec<timeline_order::TimelineItem> = self.items.iter().map(|i| order_facts(i)).collect();
        let facts = if self.others.is_empty() {
            main_facts
        } else {
            for (n, other) in self.others.iter().enumerate() {
                for item in &other.items {
                    by_id.insert(other_room_id(&other.room_id, &item.unique_id().0), (item, Some(n)));
                }
            }
            let main_room = self.room_id.as_deref().unwrap_or_default();
            let main = MemberItems { room_id: main_room, items: main_facts, start: start_of(&self.items) };
            let others: Vec<MemberItems<'_>> = self
                .others
                .iter()
                .map(|o| MemberItems { room_id: &o.room_id, items: o.items.iter().map(|i| order_facts(i)).collect(), start: start_of(&o.items) })
                .collect();
            let all: Vec<MemberItems<'_>> = std::iter::once(main.clone()).chain(others.iter().cloned()).collect();
            self.latest_message_room = merged_timeline::latest_message_room(&all).map(str::to_owned);
            self.latest_incoming_room = merged_timeline::latest_incoming_room(&all, self.own_user.as_str()).map(str::to_owned);
            merge_timeline_items(&main, &others)
        };
        let day_of = |t: i64| {
            let offset = Local.timestamp_millis_opt(t).single().map(|d| d.offset().fix().local_minus_utc()).unwrap_or(0);
            local_day(t, i64::from(offset) * 1000)
        };
        let arranged = arranged_for_omnia(&facts, Some(timeline_order::TIME_GAP_MS), show_all, day_of);
        let order = arranged.as_deref().unwrap_or(&facts);

        let version = self.profiles.version;
        let mut out = Vec::with_capacity(order.len());
        let mut cache = HashMap::with_capacity(order.len());
        for fact in order {
            let id = match fact {
                timeline_order::TimelineItem::DayDivider { id, timestamp, time_gap } => {
                    out.push(TimelineEntry::DayDivider {
                        id: id.clone(),
                        timestamp: (*timestamp).max(0) as u64,
                        time_gap: *time_gap,
                    });
                    continue;
                }
                timeline_order::TimelineItem::Event(e) => &e.unique_id,
                timeline_order::TimelineItem::Other { id } => id,
            };
            let Some(&(item, member)) = by_id.get(id.as_str()) else { continue };
            let entry = match self.cache.remove(id) {
                Some((old, v, entry)) if Arc::ptr_eq(&old, item) && v == version => entry,
                _ => {
                    let other = member.map(|n| &self.others[n]);
                    let kept = other.map_or(self.kept.as_ref(), |o| o.kept.as_ref());
                    let ctx = Ctx { profiles: &self.profiles, media: &self.media, own: &self.own_user, kept, show_deleted: show_all };
                    match entry(id.clone(), item, &ctx, wanted) {
                        Some(TimelineEntry::Event(mut e)) => {
                            e.room_id = other.map(|o| o.room_id.clone()).or_else(|| self.room_id.clone());
                            if !self.others.is_empty() {
                                e.network = other.map_or(self.network, |o| o.network);
                            }
                            TimelineEntry::Event(e)
                        }
                        Some(e) => e,
                        None => continue,
                    }
                }
            };
            if let TimelineEntry::Event(e) = &entry
                && let Some(reply) = &e.reply_to
                && reply.sender_name.is_none()
                && let Ok(event_id) = OwnedEventId::try_from(reply.event_id.as_str())
                && self.fetched_replies.insert(event_id.clone())
            {
                wanted.replies.push(event_id);
            }
            cache.insert(id.clone(), (item.clone(), version, entry.clone()));
            out.push(entry);
        }
        self.cache = cache;
        self.mark_delivery(&mut out);
        wanted.profiles.sort();
        wanted.profiles.dedup();
        self.profiles.mark_asked(&wanted.profiles);
        out
    }

    /// Sets `delivery` on the own messages from the bridge bots' receipts and error notices anywhere in the loaded
    /// items (they change without the message changing, and the notices are hidden, so this isn't cached).
    fn mark_delivery(&self, out: &mut [TimelineEntry]) {
        let main_room = self.room_id.clone().unwrap_or_default();
        let rooms = std::iter::once((main_room.as_str(), &self.items)).chain(self.others.iter().map(|o| (o.room_id.as_str(), &o.items)));
        let facts: Vec<DeliveryFact> = rooms
            .flat_map(|(room, items)| items.iter().filter_map(move |i| i.as_event().map(|ev| delivery_fact(room, ev))))
            .collect();
        if facts.iter().all(|f| !f.bridge_receipt && f.bridge_error_for.is_none()) {
            return;
        }
        // Each own message by its room and event id.
        let marks: HashMap<(&str, &str), Delivery> = facts
            .iter()
            .zip(delivery::delivery_marks(&facts))
            .filter_map(|(f, mark)| Some(((f.room.as_str(), f.event_id.as_deref()?), mark?)))
            .collect();
        for entry in out {
            if let TimelineEntry::Event(e) = entry
                && let Some(event_id) = &e.event_id
            {
                e.delivery = marks.get(&(e.room_id.as_deref().unwrap_or_default(), event_id.as_str())).copied();
            }
        }
    }

    pub fn event(&self, unique_id: &str) -> Option<EventTimelineItem> {
        self.items.iter().find(|i| i.unique_id().0 == unique_id).and_then(|i| i.as_event().cloned())
    }
}

fn delivery_fact(room: &str, ev: &EventTimelineItem) -> DeliveryFact {
    let notice = ev.content().as_message().filter(|_| Network::is_bridge_bot(ev.sender().as_str()));
    let error = notice
        .filter(|m| matches!(m.msgtype(), MessageType::Notice(_)) && delivery::is_bridge_error_notice(m.body()))
        .and_then(|_| ev.content().as_msglike()?.in_reply_to.as_ref())
        .map(|r| r.event_id.to_string());
    DeliveryFact {
        room: room.to_owned(),
        event_id: ev.event_id().map(|e| e.to_string()),
        own: ev.is_own(),
        timestamp: ev.timestamp().0.into(),
        bridge_receipt: ev.read_receipts().keys().any(|u| Network::is_bridge_bot(u.as_str())),
        bridge_error_for: error,
    }
}

fn order_facts(item: &TimelineItem) -> timeline_order::TimelineItem {
    let id = item.unique_id().0.clone();
    match item.kind() {
        TimelineItemKind::Virtual(VirtualTimelineItem::DateDivider(ts)) => {
            timeline_order::TimelineItem::DayDivider { id, timestamp: i64::from(ts.0), time_gap: false }
        }
        TimelineItemKind::Virtual(_) => timeline_order::TimelineItem::Other { id },
        TimelineItemKind::Event(ev) => timeline_order::TimelineItem::Event(TimelineEventFacts {
            unique_id: id,
            event_id: ev.event_id().map(|e| e.to_string()),
            sender: ev.sender().to_string(),
            sender_name: sender_name(ev.sender(), ev.sender_profile()),
            timestamp: i64::from(ev.timestamp().0),
            content: facts::content(ev.content()),
            pending: ev.send_state().is_some_and(|s| !matches!(s, EventSendState::Sent { .. })),
        }),
    }
}

struct Ctx<'a> {
    profiles: &'a Profiles,
    media: &'a MediaRegistry,
    own: &'a UserId,
    kept: Option<&'a RoomKept>,
    /// "Show deleted and hidden messages" is on: deleted messages are drawn from their copies.
    show_deleted: bool,
}

fn entry(id: String, item: &TimelineItem, ctx: &Ctx<'_>, wanted: &mut Wanted) -> Option<TimelineEntry> {
    Some(match item.kind() {
        TimelineItemKind::Virtual(VirtualTimelineItem::DateDivider(ts)) => {
            TimelineEntry::DayDivider { id, timestamp: ts.0.into(), time_gap: false }
        }
        TimelineItemKind::Virtual(VirtualTimelineItem::ReadMarker) => TimelineEntry::ReadMarker { id },
        TimelineItemKind::Virtual(VirtualTimelineItem::TimelineStart) => TimelineEntry::TimelineStart { id },
        TimelineItemKind::Event(ev) => TimelineEntry::Event(Box::new(event_entry(id, ev, ctx, wanted))),
    })
}

fn event_entry(id: String, ev: &EventTimelineItem, ctx: &Ctx<'_>, wanted: &mut Wanted) -> EventEntry {
    let profiles = ctx.profiles;
    let content = ev.content();
    let msg_like = content.as_msglike();
    let reactions = msg_like
        .map(|m| {
            m.reactions
                .iter()
                .map(|(key, by_sender)| {
                    let mut senders: Vec<_> = by_sender.iter().collect();
                    senders.sort_by_key(|(_, info)| info.timestamp);
                    Reaction {
                        key: key.clone(),
                        count: senders.len(),
                        own: senders.iter().any(|(user, _)| *user == ctx.own),
                        senders: senders.iter().map(|(user, _)| profiles.name(user, &mut wanted.profiles).0).collect(),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let newest_reaction = msg_like
        .and_then(|m| {
            m.reactions
                .iter()
                .flat_map(|(key, by_sender)| by_sender.iter().map(move |(user, info)| (key, user, info.timestamp.0.into())))
                .max_by_key(|(_, _, timestamp): &(&String, _, u64)| *timestamp)
        })
        .map(|(key, user, timestamp)| NewestReaction { key: key.clone(), sender: user.to_string(), timestamp });
    let read_by = ev
        .read_receipts()
        .keys()
        .filter(|user| *user != ctx.own && !Network::is_bridge_bot(user.as_str()))
        .map(|user| {
            let (name, avatar) = profiles.name(user, &mut wanted.profiles);
            Person { user_id: user.to_string(), name, avatar }
        })
        .collect();
    let avatar = match ev.sender_profile() {
        TimelineDetails::Ready(p) => p.avatar_url.as_ref().map(|u| u.to_string()),
        _ => None,
    };
    let edited = matches!(msg_like.map(|m| &m.kind), Some(MsgLikeKind::Message(m)) if m.is_edited())
        && !reels::hides_edit_mark(ev.latest_edit_json().map(|j| j.json().get()));
    if let (Some(kept), Some(MsgLikeKind::Message(m))) = (ctx.kept, msg_like.map(|m| &m.kind)) {
        kept.see(ev, m.msgtype());
    }
    let mut entry = EventEntry {
        id,
        event_id: ev.event_id().map(|e| e.to_string()),
        sender: ev.sender().to_string(),
        sender_name: sender_name(ev.sender(), ev.sender_profile()),
        sender_avatar: avatar,
        own: ev.is_own(),
        timestamp: ev.timestamp().0.into(),
        content: content_of(content, ctx),
        summary: describe(content),
        reply_to: msg_like.and_then(|m| reply_of(m, ctx.own)),
        reactions,
        newest_reaction,
        link_previews: link_previews_of(ev, ctx.media),
        link_preview_url: link_preview_url_of(ev),
        thread_replies: msg_like.and_then(|m| m.thread_summary.as_ref()).map_or(0, |t| t.num_replies),
        in_thread: msg_like.is_some_and(|m| m.thread_root.is_some()),
        edited,
        send_state: ev.send_state().map(|s| match s {
            EventSendState::NotSentYet { .. } => "sending",
            EventSendState::SendingFailed { .. } => "failed",
            EventSendState::Sent { .. } => "sent",
        }),
        read_by,
        delivery: None,
        highlighted: ev.is_highlighted(),
        only_emoji: ev.contains_only_emojis(),
        deleted: false,
        reel: reel_of(ev),
        call: ev.content().as_message().and_then(|m| {
            crate::omnia::call_logs::call_log_of(
                ev.original_json().map(|j| j.json().get()),
                ev.sender().as_str(),
                ev.is_own(),
                matches!(m.msgtype(), MessageType::Notice(_)),
                matches!(m.msgtype(), MessageType::Text(_)),
                m.body(),
            )
        }),
        shield: shield_of(ev),
        room_id: None,
        network: None,
    };
    // A deleted message is drawn from the copy omnia kept of it, if there is one.
    if let Some(copy) = ctx.kept.filter(|_| ctx.show_deleted).and_then(|k| k.deleted(ev)) {
        entry.content = message_content(&copy.message, ctx.media);
        entry.summary = describe_message(&copy.message);
        entry.reel = reel_from_msgtype(&copy.message, None);
        entry.reactions.clear();
        entry.newest_reaction = None;
        entry.link_previews = None;
        entry.link_preview_url = None;
        entry.reply_to = None;
        entry.only_emoji = false;
        entry.deleted = true;
    }
    entry
}

/// The link of a text message to ask the server a preview of, when its bridge sent no previews.
fn link_preview_url_of(ev: &EventTimelineItem) -> Option<String> {
    let MessageType::Text(text) = ev.content().as_message()?.msgtype() else { return None };
    if link_previews_in(ev.original_json().map(|j| j.json().get())).is_some() {
        return None;
    }
    preview_url_in(Some(&text.body))
}

/// A text message's previews from its bridge (`com.beeper.linkpreviews`), if it sent any.
fn link_previews_of(ev: &EventTimelineItem, media: &MediaRegistry) -> Option<Vec<super::links::LinkPreview>> {
    if !matches!(ev.content().as_message()?.msgtype(), MessageType::Text(_)) {
        return None;
    }
    let json = ev.original_json()?.json().get();
    let previews = link_previews_in(Some(json))?;
    Some(previews.into_iter().map(|p| super::links::preview_from_bridge(p, media)).collect())
}

fn reel_of(ev: &EventTimelineItem) -> Option<Reel> {
    let msgtype = ev.content().as_message()?.msgtype();
    reel_from_msgtype(msgtype, ev.original_json().map(|j| j.json().get()))
}

fn reel_from_msgtype(msgtype: &MessageType, original_json: Option<&str>) -> Option<Reel> {
    let text = super::reels::reel_text_of(msgtype)?;
    let url = text.reel_url()?;
    Some(Reel {
        url,
        // Once the bridge's edit has made it a video, the preview's mark no longer matters.
        unresolved: matches!(msgtype, MessageType::Image(_)) && reels::unresolved_media_in(original_json).is_some(),
        // A link in the file name isn't a caption, so there's none to show.
        hide_caption: !text.captioned || reels::caption_is_only_reel_link(Some(text.text), html(text.formatted).as_deref()),
    })
}

fn shield_of(ev: &EventTimelineItem) -> Option<MessageShield> {
    use matrix_sdk_ui::timeline::{TimelineEventShieldState as State, TimelineEventShieldStateCode as Code};
    let (red, code) = match ev.get_shield(false) {
        State::None => return None,
        State::Red { code } => (true, code),
        State::Grey { code } => (false, code),
    };
    let (shield, name) = match code {
        Code::SentInClear => (Shield::SentInClear, "sentInClear"),
        Code::MismatchedSender => (Shield::MismatchedSender, "mismatchedSender"),
        Code::UnknownDevice => (Shield::UnknownDevice, "unknownDevice"),
        Code::UnsignedDevice => (Shield::UnsignedDevice, "unsignedDevice"),
        Code::UnverifiedIdentity => (Shield::UnverifiedIdentity, "unverifiedIdentity"),
        Code::AuthenticityNotGuaranteed => (Shield::AuthenticityNotGuaranteed, "authenticityNotGuaranteed"),
        Code::VerificationViolation => (Shield::VerificationViolation, "verificationViolation"),
    };
    let json = || ev.original_json().map(|j| j.json().get().to_owned());
    keeps_shield(shield, ev.sender().as_str(), json).then_some(MessageShield { red, code: name })
}

fn reply_of(m: &MsgLikeContent, own: &UserId) -> Option<ReplyTo> {
    let reply = m.in_reply_to.as_ref()?;
    let (sender_name, text, own) = match &reply.event {
        TimelineDetails::Ready(embedded) => (
            Some(super::room_list::sender_name(&embedded.sender, &embedded.sender_profile)),
            Some(describe(&embedded.content)),
            embedded.sender == own,
        ),
        _ => (None, None, false),
    };
    Some(ReplyTo { event_id: reply.event_id.to_string(), sender_name, text, own })
}

fn html(formatted: Option<&FormattedBody>) -> Option<String> {
    let f = formatted?;
    (f.format == MessageFormat::Html).then(|| sanitize_html(&f.body, HtmlSanitizerMode::Strict, RemoveReplyFallback::Yes))
}

fn uint(v: Option<matrix_sdk::ruma::UInt>) -> Option<u64> {
    v.map(u64::from)
}

/// A message's content by kind: from the SDK's item, or from a deleted message's kept copy.
pub(super) fn message_content(msgtype: &MessageType, media: &MediaRegistry) -> Content {
    match msgtype {
        MessageType::Text(t) => Content::Text { body: t.body.clone(), html: html(t.formatted.as_ref()) },
        MessageType::Emote(t) => Content::Emote { body: t.body.clone(), html: html(t.formatted.as_ref()) },
        MessageType::Notice(t) => Content::Notice { body: t.body.clone(), html: html(t.formatted.as_ref()) },
        MessageType::Image(i) => {
            let info = i.info.as_deref();
            let mime = info.and_then(|i| i.mimetype.clone());
            Content::Image {
                media: media.register(&i.source, mime, uint(info.and_then(|i| i.size))),
                thumbnail: info.and_then(|i| i.thumbnail_source.as_ref()).map(|s| media.register(s, None, None)),
                width: uint(info.and_then(|i| i.width)),
                height: uint(info.and_then(|i| i.height)),
                caption: i.caption().map(str::to_owned),
                caption_html: i.caption().and(html(i.formatted.as_ref())),
                filename: i.filename().to_owned(),
            }
        }
        MessageType::Video(v) => {
            let info = v.info.as_deref();
            Content::Video {
                media: media.register(&v.source, info.and_then(|i| i.mimetype.clone()), uint(info.and_then(|i| i.size))),
                thumbnail: info.and_then(|i| i.thumbnail_source.as_ref()).map(|s| media.register(s, None, None)),
                width: uint(info.and_then(|i| i.width)),
                height: uint(info.and_then(|i| i.height)),
                duration_ms: info.and_then(|i| i.duration).map(|d| d.as_millis() as u64),
                caption: v.caption().map(str::to_owned),
                caption_html: v.caption().and(html(v.formatted.as_ref())),
                filename: v.filename().to_owned(),
            }
        }
        MessageType::Audio(a) => {
            let info = a.info.as_deref();
            let duration = a
                .audio
                .as_ref()
                .map(|d| d.duration)
                .or_else(|| info.and_then(|i| i.duration))
                .map(|d| d.as_millis() as u64);
            Content::Audio {
                media: media.register(&a.source, info.and_then(|i| i.mimetype.clone()), uint(info.and_then(|i| i.size))),
                duration_ms: duration,
                voice: a.voice.is_some(),
                waveform: a
                    .audio
                    .as_ref()
                    .map(|d| d.waveform.iter().map(|w| u16::try_from(u64::from(w.get())).unwrap_or(u16::MAX)).collect())
                    .unwrap_or_default(),
                caption: a.caption().map(str::to_owned),
                filename: a.filename().to_owned(),
            }
        }
        MessageType::File(f) => {
            let info = f.info.as_deref();
            Content::File {
                media: media.register(&f.source, info.and_then(|i| i.mimetype.clone()), uint(info.and_then(|i| i.size))),
                caption: f.caption().map(str::to_owned),
                caption_html: f.caption().and(html(f.formatted.as_ref())),
                filename: f.filename().to_owned(),
            }
        }
        MessageType::Location(l) => Content::Location { body: l.body.clone(), geo_uri: l.geo_uri.clone() },
        other => Content::Unsupported { text: other.body().to_owned() },
    }
}

fn content_of(content: &TimelineItemContent, ctx: &Ctx<'_>) -> Content {
    let media = ctx.media;
    let TimelineItemContent::MsgLike(m) = content else {
        return Content::Info { text: describe(content) };
    };
    match &m.kind {
        MsgLikeKind::Message(msg) => message_content(msg.msgtype(), media),
        MsgLikeKind::Sticker(s) => {
            use matrix_sdk::ruma::events::sticker::StickerMediaSource;
            let c = s.content();
            let source = match &c.source {
                StickerMediaSource::Plain(mxc) => Some(matrix_sdk::ruma::events::room::MediaSource::Plain(mxc.clone())),
                StickerMediaSource::Encrypted(file) => Some(matrix_sdk::ruma::events::room::MediaSource::Encrypted(file.clone())),
                _ => None,
            };
            Content::Sticker {
                media: source.map(|s| media.register(&s, c.info.mimetype.clone(), uint(c.info.size))),
                body: c.body.clone(),
                width: uint(c.info.width),
                height: uint(c.info.height),
            }
        }
        MsgLikeKind::Poll(poll) => {
            let results = poll.results();
            let own = ctx.own.to_string();
            let mut total = 0;
            let answers = results
                .answers
                .iter()
                .map(|a| {
                    let voters = results.votes.get(&a.id).map(Vec::as_slice).unwrap_or_default();
                    total += voters.len() as u64;
                    PollAnswer {
                        id: a.id.clone(),
                        text: a.text.clone(),
                        votes: voters.len() as u64,
                        own: voters.contains(&own),
                    }
                })
                .collect();
            Content::Poll {
                question: results.question.clone(),
                disclosed: results.kind == matrix_sdk::ruma::events::poll::start::PollKind::Disclosed,
                max_selections: results.max_selections,
                answers,
                ended: results.end_time.is_some(),
                total_votes: total,
            }
        }
        MsgLikeKind::Redacted => Content::Deleted,
        MsgLikeKind::UnableToDecrypt(_) => Content::Undecryptable,
        _ => Content::Unsupported { text: describe(content) },
    }
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::{ImageMessageEventContent, VideoMessageEventContent};
    use matrix_sdk::ruma::mxc_uri;

    use super::*;

    #[test]
    fn kept_deleted_reel_restores_reel_metadata_without_unresolved_flag() {
        let link = "https://www.instagram.com/reel/Deuz27hhTDV/";
        let mxc = mxc_uri!("mxc://x/y").to_owned();
        let mut image = ImageMessageEventContent::plain(link.to_owned(), mxc.clone());
        image.filename = Some("reel.jpg".to_owned());
        let reel = reel_from_msgtype(&MessageType::Image(image), None).unwrap();
        assert_eq!(reel.url, link);
        assert!(!reel.unresolved);
        assert!(reel.hide_caption);

        let video = VideoMessageEventContent::plain(link.to_owned(), mxc.clone());
        let reel = reel_from_msgtype(&MessageType::Video(video), None).unwrap();
        assert_eq!(reel.url, link);
        assert!(!reel.unresolved);
        assert!(reel.hide_caption);

        // A preview image whose reel link is only in its HTML caption still gets Reel metadata.
        let mut html_image = ImageMessageEventContent::plain("shared a reel".to_owned(), mxc);
        html_image.filename = Some("reel.jpg".to_owned());
        html_image.formatted = Some(FormattedBody::html(format!(r#"<a href="{link}">{link}</a>"#)));
        let reel = reel_from_msgtype(&MessageType::Image(html_image), None).unwrap();
        assert_eq!(reel.url, link);
        assert!(reel.hide_caption);
    }
}
