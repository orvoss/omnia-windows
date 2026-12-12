//! The chat's third pane: room details and settings, members, pinned messages, the threads list and the open thread,
//! and NSFW mode. Everything here works on a room by id (the pane may show a chat other than the open timeline's
//! only in the sense that it is the one open), except the thread pane, which has a timeline of its own.

use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use matrix_sdk::Room;
use matrix_sdk::notification_settings::RoomNotificationMode;
use matrix_sdk::RoomMemberships;
use matrix_sdk::room::ListThreadsOptions;
use matrix_sdk::ruma::api::client::room::create_room::v3::{Request as CreateRoom, RoomPreset};
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::media_preview_config::MediaPreviews;
use matrix_sdk::ruma::{OwnedEventId, OwnedMxcUri, OwnedUserId, UInt, UserId};
use matrix_sdk::ruma::events::room::power_levels::UserPowerLevel;
use matrix_sdk_ui::timeline::{RoomExt, Timeline, TimelineFocus};
use serde::Serialize;
use serde_json::Value;
use tokio::task::JoinHandle;
use tracing::warn;

use super::Omnia;
use super::timeline::{TimelineEntry, TimelineView, Wanted};
use crate::diff::{self, ListDiff};
use crate::events::{CoreEvent, Sink};
use crate::omnia::chat_info::{self, OpenInApp};
use crate::omnia::display_names;
use crate::omnia::network::Network;
use crate::omnia::reels;

/// How many threads the list asks the server for.
const THREADS_PER_PAGE: u32 = 50;
/// Events asked for per back pagination of a thread.
const THREAD_PAGE: u16 = 40;

/// What the chat's details pane shows about a room, and what the user may change.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomDetails {
    pub room_id: String,
    /// The room's own `m.room.name`, not omnia's override (the settings edit this one).
    pub room_name: Option<String>,
    pub topic: Option<String>,
    pub avatar: Option<String>,
    /// The people in the room: the bridge bot isn't one.
    pub member_count: u64,
    pub encrypted: bool,
    /// Who a bridged DM is with on its network where that means something to the user (a WhatsApp phone number).
    pub identifier: Option<String>,
    /// Where this room's chat opens in its network's app (its page in the browser), for a bridged room.
    pub open_in: Option<OpenInApp>,
    /// `default`, `all`, `mentions` or `mute`.
    pub notifications: &'static str,
    pub can_set_name: bool,
    pub can_set_topic: bool,
    pub can_set_avatar: bool,
    pub can_pin: bool,
}

/// One person in the member list.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberInfo {
    pub user_id: String,
    /// Without "(WA)" and the like.
    pub name: String,
    pub avatar: Option<String>,
    /// `admin`, `moderator` or `member`.
    pub role: &'static str,
    pub power_level: i64,
    pub bridge_bot: bool,
    pub invited: bool,
}

/// A pinned message, as the pinned list and the banner show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PinnedMessage {
    /// The message's room: in a merged chat, one of its rooms.
    pub room_id: String,
    pub event_id: String,
    pub sender: String,
    pub sender_name: String,
    pub text: String,
    pub timestamp: u64,
}

/// A thread in the threads list: its root and the latest reply.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    /// The thread's room: in a merged chat, one of its rooms.
    pub room_id: String,
    pub root_event_id: String,
    pub sender: String,
    pub sender_name: String,
    pub text: String,
    pub timestamp: u64,
    pub replies: u64,
    pub latest: Option<ThreadReply>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThreadReply {
    pub sender_name: String,
    pub text: String,
    pub timestamp: u64,
}

/// The open thread: its own timeline and the task that sends its diffs.
pub struct OpenThread {
    pub generation: u64,
    pub timeline: Arc<Timeline>,
    task: JoinHandle<()>,
}

impl Drop for OpenThread {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// What the pane keeps between calls.
#[derive(Default)]
pub struct Extras {
    pub thread: tokio::sync::Mutex<Option<OpenThread>>,
    /// Pinned messages already fetched, so the banner can ask often.
    pinned: std::sync::Mutex<HashMap<OwnedEventId, PinnedMessage>>,
}

fn role_of(level: i64) -> &'static str {
    if level >= 100 {
        "admin"
    } else if level >= 50 {
        "moderator"
    } else {
        "member"
    }
}

fn notification_name(mode: Option<RoomNotificationMode>) -> &'static str {
    match mode {
        None => "default",
        Some(RoomNotificationMode::AllMessages) => "all",
        Some(RoomNotificationMode::MentionsAndKeywordsOnly) => "mentions",
        Some(RoomNotificationMode::Mute) => "mute",
    }
}

impl Omnia {
    /// The details pane's facts about a room.
    pub async fn room_details(&self, room_id: &str) -> Result<RoomDetails> {
        let room = self.room(room_id)?;
        let own = room.own_user_id().to_owned();
        let levels = room.power_levels().await.ok();
        let can = |t: StateEventType| levels.as_ref().is_some_and(|l| l.user_can_send_state(&own, t));
        // The room's cached mode (what its chat list row shows): a change here sets or clears it at once
        // (`refresh_notification_mode`), and the SDK and the room list task keep it in step with sync. The push rules
        // in the local store only catch up with the next sync, so they'd show the old setting for a moment.
        let mode = room.cached_user_defined_notification_mode();
        let encrypted = room.latest_encryption_state().await.map(|s| s.is_encrypted()).unwrap_or(false);
        // The bridge bot is in every bridged room but isn't one of the people; its network is the room's.
        let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
        let creators: Vec<String> = room.creators().unwrap_or_default().iter().map(|u| u.to_string()).collect();
        let network = Network::of_room(&creators, &heroes);
        let joined = room.joined_members_count();
        let joined_bots = room
            .members_no_sync(RoomMemberships::JOIN)
            .await
            .map(|members| members.iter().filter(|m| Network::is_bridge_bot(m.user_id().as_str())).count() as u64)
            .unwrap_or(0);
        let is_direct = room.direct_targets_length() > 0;
        Ok(RoomDetails {
            room_id: room.room_id().to_string(),
            room_name: room.name(),
            topic: room.topic().filter(|t| !t.is_empty()),
            avatar: room.avatar_url().map(|u| u.to_string()),
            member_count: chat_info::people_count(joined, joined_bots),
            encrypted,
            identifier: chat_info::identifier_of(network, is_direct, joined, &heroes),
            open_in: network.and_then(|n| chat_info::open_in_app(n, is_direct, &heroes)),
            notifications: notification_name(mode),
            can_set_name: can(StateEventType::RoomName),
            can_set_topic: can(StateEventType::RoomTopic),
            can_set_avatar: can(StateEventType::RoomAvatar),
            can_pin: can(StateEventType::RoomPinnedEvents),
        })
    }

    /// Sets a room's notifications: `default`, `all`, `mentions` or `mute`. The chat list's row follows.
    pub async fn set_notification_mode(&self, room_id: &str, mode: &str) -> Result<()> {
        let room = self.room(room_id)?;
        let settings = self.client.notification_settings().await;
        match mode {
            "default" => settings.delete_user_defined_room_rules(room.room_id()).await,
            "all" => settings.set_room_notification_mode(room.room_id(), RoomNotificationMode::AllMessages).await,
            "mentions" => {
                settings.set_room_notification_mode(room.room_id(), RoomNotificationMode::MentionsAndKeywordsOnly).await
            }
            "mute" => settings.set_room_notification_mode(room.room_id(), RoomNotificationMode::Mute).await,
            _ => bail!("Unknown notification setting"),
        }
        .map_err(|e| anyhow!("Couldn't change the chat's notifications: {e}"))?;
        super::refresh_notification_mode(&settings, &room).await;
        let _ = self.rebuild_rows.send(vec![room.room_id().to_owned()]);
        Ok(())
    }

    /// The room's joined and invited members: the people first (admins, moderators, then the rest by name), bridge
    /// bots last.
    pub async fn members(&self, room_id: &str) -> Result<Vec<MemberInfo>> {
        let room = self.room(room_id)?;
        let members = room.members(RoomMemberships::ACTIVE).await.context("loading the members")?;
        // Syncing members can populate a bridged DM partner's avatar that wasn't cached in the room list yet.
        let _ = self.rebuild_rows.send(vec![room.room_id().to_owned()]);
        let mut out: Vec<MemberInfo> = members
            .iter()
            .map(|m| {
                let level = match m.power_level() {
                    UserPowerLevel::Infinite => i64::MAX,
                    UserPowerLevel::Int(i) => i64::from(i),
                    _ => 0,
                };
                MemberInfo {
                    user_id: m.user_id().to_string(),
                    name: display_names::clean(m.display_name().unwrap_or_else(|| m.user_id().localpart())),
                    avatar: m.avatar_url().map(|u| u.to_string()),
                    role: role_of(level),
                    power_level: level,
                    bridge_bot: Network::is_bridge_bot(m.user_id().as_str()),
                    invited: matches!(m.membership(), matrix_sdk::ruma::events::room::member::MembershipState::Invite),
                }
            })
            .collect();
        out.sort_by(|a, b| {
            (a.bridge_bot, a.invited, std::cmp::Reverse(a.power_level), a.name.to_lowercase())
                .cmp(&(b.bridge_bot, b.invited, std::cmp::Reverse(b.power_level), b.name.to_lowercase()))
        });
        Ok(out)
    }

    /// The direct chat with `user_id`: the existing one, else a new one, unencrypted like omnia's other new chats.
    /// Returns its room id.
    pub async fn start_dm(&self, user_id: &str) -> Result<String> {
        let user = UserId::parse(user_id).context("bad user id")?;
        if let Some(room) = self.client.get_dm_room(&user) {
            return Ok(room.room_id().to_string());
        }
        let mut request = CreateRoom::new();
        request.is_direct = true;
        request.invite = vec![user];
        request.preset = Some(RoomPreset::TrustedPrivateChat);
        let room = self.client.create_room(request).await.context("starting the chat")?;
        Ok(room.room_id().to_string())
    }

    /// People to start a chat with: the members of the user's rooms whose names or IDs match (the bridges' people,
    /// whom Synapse's directory leaves out), then the server's user directory; never the user or bridge bots. A full
    /// Matrix ID typed in is offered even if it isn't found.
    pub async fn search_people(&self, query: &str) -> Result<Vec<Person>> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let lower = query.to_lowercase();
        let mut found: Vec<Person> = Vec::new();
        'rooms: for room in self.client.joined_rooms() {
            let Ok(members) = room.members_no_sync(RoomMemberships::JOIN).await else { continue };
            for m in members {
                let name = m.display_name().map(display_names::clean).filter(|n| !n.trim().is_empty());
                let matches = m.user_id().as_str().to_lowercase().contains(&lower)
                    || name.as_deref().is_some_and(|n| n.to_lowercase().contains(&lower));
                if matches && found.iter().all(|p| p.user_id != m.user_id().as_str()) {
                    found.push(Person {
                        user_id: m.user_id().to_string(),
                        name,
                        avatar: m.avatar_url().map(|a| a.to_string()),
                    });
                    if found.len() >= PEOPLE_LIMIT {
                        break 'rooms;
                    }
                }
            }
        }
        match self.client.search_users(query, PEOPLE_LIMIT as u64).await {
            Ok(response) => {
                for u in response.results {
                    if found.iter().all(|p| p.user_id != u.user_id.as_str()) {
                        found.push(Person {
                            user_id: u.user_id.to_string(),
                            name: u.display_name.map(|n| display_names::clean(&n)).filter(|n| !n.trim().is_empty()),
                            avatar: u.avatar_url.map(|a| a.to_string()),
                        });
                    }
                }
            }
            Err(e) => warn!("The user directory didn't answer: {e}"),
        }
        let own = self.client.user_id().map(|u| u.to_string()).unwrap_or_default();
        Ok(people_results(&own, query, found))
    }

    /// Makes a new room (unencrypted, like every room omnia makes) and invites `invite`; returns its ID.
    pub async fn create_room(&self, name: &str, topic: &str, invite: &[String]) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Give the room a name");
        }
        let mut request = CreateRoom::new();
        request.name = Some(name.to_owned());
        request.topic = Some(topic.trim().to_owned()).filter(|t| !t.is_empty());
        request.preset = Some(RoomPreset::PrivateChat);
        request.invite = invite.iter().filter_map(|u| UserId::parse(u).ok()).collect();
        let room = self.client.create_room(request).await.context("Couldn't make the room")?;
        Ok(room.room_id().to_string())
    }

    /// Changes the room's name. Rooms that are bridged keep their network's name on the network; this is Matrix's.
    pub async fn set_room_name(&self, room_id: &str, name: &str) -> Result<()> {
        self.room(room_id)?.set_name(name.trim().to_owned()).await.map_err(|e| anyhow!("Couldn't change the name: {e}"))?;
        Ok(())
    }

    pub async fn set_room_topic(&self, room_id: &str, topic: &str) -> Result<()> {
        self.room(room_id)?.set_room_topic(topic.trim()).await.map_err(|e| anyhow!("Couldn't change the topic: {e}"))?;
        Ok(())
    }

    /// Sets the room's photo to a picture already uploaded (`upload_picture`'s URL), or removes it.
    pub async fn set_room_avatar(&self, room_id: &str, mxc: Option<&str>) -> Result<()> {
        let room = self.room(room_id)?;
        match mxc {
            Some(url) => {
                let url = OwnedMxcUri::from(url);
                if !url.is_valid() {
                    bail!("That isn't a picture on the server");
                }
                room.set_avatar_url(&url, None).await
            }
            None => room.remove_avatar().await,
        }
        .map_err(|e| anyhow!("Couldn't change the photo: {e}"))?;
        Ok(())
    }

    /// Pins or unpins a message (`m.room.pinned_events`).
    pub async fn pin_event(&self, room_id: &str, event_id: &str, pinned: bool) -> Result<()> {
        let room = self.room(room_id)?;
        let id = OwnedEventId::try_from(event_id).context("bad event id")?;
        let result = if pinned { room.pin_event(&id).await } else { room.unpin_event(&id).await };
        result.map_err(|e| anyhow!("Couldn't {} the message: {e}", if pinned { "pin" } else { "unpin" }))?;
        Ok(())
    }

    /// The rooms a chat's lists cover: a merged chat's every room (main room first), else just `room_id`.
    fn chat_rooms(&self, room_id: &str) -> Result<Vec<Room>> {
        let merged = self.data.merged.get().rooms_merged_with(room_id);
        if merged.is_empty() {
            return Ok(vec![self.room(room_id)?]);
        }
        // A room of the merged chat that was left is skipped, not an error.
        let rooms: Vec<Room> = merged.iter().filter_map(|id| self.room(id).ok()).collect();
        if rooms.is_empty() { Ok(vec![self.room(room_id)?]) } else { Ok(rooms) }
    }

    /// The chat's pinned messages, newest pin last (the order of the state event); a merged chat's from all its
    /// rooms, by the messages' times. Messages are fetched once and kept, so asking again after every new message is
    /// cheap.
    pub async fn pinned_messages(&self, room_id: &str) -> Result<Vec<PinnedMessage>> {
        let rooms = self.chat_rooms(room_id)?;
        let pinned: Vec<(Room, Vec<OwnedEventId>)> =
            rooms.into_iter().map(|room| { let ids = room.pinned_event_ids().unwrap_or_default(); (room, ids) }).collect();
        let merged = pinned.len() > 1;
        let missing: Vec<(Room, OwnedEventId)> = {
            let mut cache = self.details.pinned.lock().unwrap_or_else(|e| e.into_inner());
            if !merged {
                // Pins of other chats are dropped when the next chat is opened (a merged chat keeps all its own).
                cache.retain(|id, _| pinned.iter().any(|(_, ids)| ids.contains(id)));
            }
            pinned
                .iter()
                .flat_map(|(room, ids)| ids.iter().filter(|id| !cache.contains_key(*id)).map(|id| (room.clone(), id.clone())))
                .collect()
        };
        let fetched = futures_util::future::join_all(missing.iter().map(|(room, id)| async move {
            let event = room.load_or_fetch_event(id, None).await.ok()?;
            let json: Value = event.raw().deserialize_as().ok()?;
            Some((id.clone(), summarize(room, &json, id.as_str()).await))
        }))
        .await;
        let mut cache = self.details.pinned.lock().unwrap_or_else(|e| e.into_inner());
        for (id, message) in fetched.into_iter().flatten() {
            cache.insert(id, message);
        }
        let mut out: Vec<PinnedMessage> =
            pinned.iter().flat_map(|(_, ids)| ids.iter().filter_map(|id| cache.get(id).cloned())).collect();
        if merged {
            // When each was pinned isn't known across rooms; the messages' own times are the next best order.
            out.sort_by_key(|p| p.timestamp);
        }
        Ok(out)
    }

    /// The chat's threads, most recently active first; a merged chat's from all its rooms.
    pub async fn threads(&self, room_id: &str) -> Result<Vec<ThreadSummary>> {
        let rooms = self.chat_rooms(room_id)?;
        let lists = futures_util::future::join_all(rooms.iter().map(room_threads)).await;
        let mut out = Vec::new();
        let mut first_error = None;
        for list in lists {
            match list {
                Ok(list) => out.extend(list),
                Err(e) => first_error = first_error.or(Some(e)),
            }
        }
        // One room failing (a merged chat's) still shows the others' threads.
        if out.is_empty()
            && let Some(e) = first_error
        {
            return Err(e);
        }
        out.sort_by_key(|t| std::cmp::Reverse(t.latest.as_ref().map_or(t.timestamp, |l| l.timestamp)));
        Ok(out)
    }

    /// Opens a thread: its timeline arrives as [`CoreEvent::Thread`] diffs starting with a reset. Returns the
    /// generation they carry. Commands that take a generation (reply, react, edit, remove, ...) take this one too.
    pub async fn open_thread(&self, room_id: &str, root_event_id: &str) -> Result<u64> {
        let room = self.room(room_id)?;
        let root = OwnedEventId::try_from(root_event_id).context("bad event id")?;
        let mut open = self.details.thread.lock().await;
        *open = None;
        let timeline = Arc::new(
            room.timeline_builder()
                .with_focus(TimelineFocus::Thread { root_event_id: root.clone() })
                .build()
                .await
                .context("opening the thread")?,
        );
        let generation = self.generation.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        let (items, stream) = timeline.subscribe().await;
        let own = self.client.user_id().ok_or_else(|| anyhow!("Not signed in"))?.to_owned();
        let mut view = TimelineView::new(items, self.media.clone(), own);
        let mut wanted = Wanted::default();
        let entries = view.build(&mut wanted);
        let target = ThreadTarget { room_id: room.room_id().to_string(), root: root.to_string(), generation };
        (self.sink)(CoreEvent::Thread {
            room_id: target.room_id.clone(),
            root_event_id: target.root.clone(),
            generation,
            diffs: vec![ListDiff::Reset { values: entries.clone() }],
        });
        view.entries = entries;
        let task = tokio::spawn(run_thread(view, wanted, stream, timeline.clone(), room, self.sink.clone(), target));
        *open = Some(OpenThread { generation, timeline, task });
        Ok(generation)
    }

    /// Closes the open thread, if it's still `generation`.
    pub async fn close_thread(&self, generation: u64) {
        let mut open = self.details.thread.lock().await;
        if open.as_ref().is_some_and(|t| t.generation == generation) {
            *open = None;
        }
    }

    /// The open thread's timeline, if `generation` is its.
    pub(super) async fn thread_timeline(&self, generation: u64) -> Option<Arc<Timeline>> {
        let open = self.details.thread.lock().await;
        open.as_ref().filter(|t| t.generation == generation).map(|t| t.timeline.clone())
    }

    /// Loads older messages of the open thread (the chat's `paginate_back` does the same for a thread generation, and
    /// tells the UI when the start is reached through [`CoreEvent::Paginating`]).
    pub async fn paginate_thread(&self, generation: u64) -> Result<bool> {
        let timeline = self.thread_timeline(generation).await.ok_or_else(|| anyhow!("That thread is no longer open"))?;
        timeline.paginate_backwards(THREAD_PAGE).await.context("loading the thread")
    }

    /// Whether NSFW mode is on: Element's "show media in timeline" set to off (`m.media_preview_config`, MSC4278),
    /// which every device of the account shares.
    pub async fn nsfw_mode(&self) -> Result<bool> {
        let config = self.client.account().get_media_preview_config_event_content().await.context("reading the setting")?;
        Ok(config.and_then(|c| c.media_previews) == Some(MediaPreviews::Off))
    }

    /// Turns NSFW mode on (previews off) or off (previews on, which is Element's default).
    pub async fn set_nsfw_mode(&self, on: bool) -> Result<()> {
        let policy = if on { MediaPreviews::Off } else { MediaPreviews::On };
        self.client.account().set_media_previews_display_policy(policy).await.context("saving the setting")?;
        (self.sink)(CoreEvent::Nsfw { on });
        Ok(())
    }

    /// Tells the UI whenever the setting changes (here, or on another device).
    pub(super) fn spawn_nsfw_watcher(&self) {
        let (client, sink) = (self.client.clone(), self.sink.clone());
        self.spawn(async move {
            let (initial, stream) = match client.account().observe_media_preview_config().await {
                Ok(pair) => pair,
                Err(e) => {
                    warn!("Can't watch the media preview setting: {e}");
                    return;
                }
            };
            let off = |c: Option<&matrix_sdk::ruma::events::media_preview_config::MediaPreviewConfigEventContent>| {
                c.and_then(|c| c.media_previews.clone()) == Some(MediaPreviews::Off)
            };
            sink(CoreEvent::Nsfw { on: off(initial.as_ref()) });
            futures_util::pin_mut!(stream);
            while let Some(config) = stream.next().await {
                sink(CoreEvent::Nsfw { on: off(Some(&config)) });
            }
        });
    }
}

struct ThreadTarget {
    room_id: String,
    root: String,
    generation: u64,
}

/// Sends the thread's diffs: the same loop as the chat's `run_timeline`, on its own event.
async fn run_thread(
    mut view: TimelineView,
    mut wanted: Wanted,
    mut stream: impl futures_util::Stream<Item = Vec<eyeball_im::VectorDiff<Arc<matrix_sdk_ui::timeline::TimelineItem>>>> + Unpin,
    timeline: Arc<Timeline>,
    room: Room,
    sink: Sink,
    target: ThreadTarget,
) {
    let (profiles_tx, mut profiles_rx) = tokio::sync::mpsc::unbounded_channel();
    loop {
        let found = std::mem::take(&mut wanted);
        if !found.profiles.is_empty() {
            let (room, tx) = (room.clone(), profiles_tx.clone());
            tokio::spawn(async move {
                let _ = tx.send(super::timeline::look_up(&room, found.profiles).await);
            });
        }
        for event_id in found.replies {
            let timeline = timeline.clone();
            tokio::spawn(async move {
                let _ = timeline.fetch_details_for_event(&event_id).await;
            });
        }
        tokio::select! {
            diffs = stream.next() => {
                let Some(diffs) = diffs else { break };
                for d in diffs {
                    d.apply(&mut view.items);
                }
            }
            Some(people) = profiles_rx.recv() => {
                for (user, name, avatar) in people {
                    view.profiles.insert(user, name, avatar);
                }
            }
        }
        let entries: Vec<TimelineEntry> = view.build(&mut wanted);
        let diffs = diff::keyed(&view.entries, &entries, |e| e.id().to_owned());
        view.entries = entries;
        if !diffs.is_empty() {
            sink(CoreEvent::Thread {
                room_id: target.room_id.clone(),
                root_event_id: target.root.clone(),
                generation: target.generation,
                diffs,
            });
        }
    }
}

/// One room's threads (the first page of them).
async fn room_threads(room: &Room) -> Result<Vec<ThreadSummary>> {
    let options = ListThreadsOptions { limit: Some(UInt::from(THREADS_PER_PAGE)), ..Default::default() };
    let roots = room.list_threads(options).await.context("loading the threads")?;
    let mut out = Vec::new();
    for event in roots.chunk {
        let Ok(json) = event.raw().deserialize_as::<Value>() else { continue };
        let Some(id) = json["event_id"].as_str() else { continue };
        let root = summarize(room, &json, id).await;
        let summary = &json["unsigned"]["m.relations"]["m.thread"];
        let latest = if summary["latest_event"].is_object() {
            let latest = summarize(room, &summary["latest_event"], "").await;
            Some(ThreadReply { sender_name: latest.sender_name, text: latest.text, timestamp: latest.timestamp })
        } else {
            None
        };
        out.push(ThreadSummary {
            room_id: root.room_id,
            root_event_id: root.event_id,
            sender: root.sender,
            sender_name: root.sender_name,
            text: root.text,
            timestamp: root.timestamp,
            replies: summary["count"].as_u64().unwrap_or(0),
            latest,
        });
    }
    Ok(out)
}

/// A raw event as one line: who sent it, when, and what it says (a photo is "Photo", ...). `fallback_id` is used when
/// the event carries no id (a thread's bundled latest reply has one, but be safe).
async fn summarize(room: &Room, json: &Value, fallback_id: &str) -> PinnedMessage {
    let sender: Option<OwnedUserId> = json["sender"].as_str().and_then(|s| s.parse().ok());
    let sender_name = match &sender {
        Some(user) => match room.get_member_no_sync(user).await {
            Ok(Some(m)) => display_names::clean(m.display_name().unwrap_or_else(|| user.localpart())),
            _ => user.localpart().to_owned(),
        },
        None => String::new(),
    };
    PinnedMessage {
        room_id: room.room_id().to_string(),
        event_id: json["event_id"].as_str().unwrap_or(fallback_id).to_owned(),
        sender: sender.map(|s| s.to_string()).unwrap_or_default(),
        sender_name,
        text: event_text(json),
        timestamp: json["origin_server_ts"].as_u64().unwrap_or(0),
    }
}

/// One line for a raw event.
fn event_text(json: &Value) -> String {
    let raw_content = &json["content"];
    // An edited message shows its newest text: homeserver /event and /threads responses bundle edits under
    // `unsigned.m.relations.m.replace`, while a raw replacement event carries `content.m.new_content`.
    let edited = json
        .pointer("/unsigned/m.relations/m.replace/content/m.new_content")
        .filter(|c| c.is_object())
        .or_else(|| raw_content.get("m.new_content").filter(|c| c.is_object()));
    let content = edited.unwrap_or(raw_content);
    let kind = json["type"].as_str().unwrap_or("");
    match kind {
        "m.room.encrypted" => return "Encrypted message".to_owned(),
        "m.sticker" => return "Sticker".to_owned(),
        "m.poll.start" | "org.matrix.msc3381.poll.start" => {
            let poll = content.get("m.poll").or_else(|| content.get("org.matrix.msc3381.poll.start")).unwrap_or(content);
            let question = poll["question"]["m.text"].as_str().or_else(|| poll["question"]["body"].as_str()).unwrap_or("");
            return format!("Poll: {question}");
        }
        _ => {}
    }
    if content.as_object().is_none_or(|c| c.is_empty()) {
        return "Deleted message".to_owned();
    }
    let is_reply = edited.is_none() && raw_content.pointer("/m.relates_to/m.in_reply_to").is_some_and(Value::is_object);
    let raw_body = content["body"].as_str().unwrap_or("");
    let body = if is_reply { reels::strip_reply_fallback(raw_body) } else { raw_body };
    let msgtype = content["msgtype"].as_str();
    if is_shared_reel(msgtype, content, body) {
        return "Reel".to_owned();
    }
    match msgtype {
        Some("m.image") => caption_or("Photo", content, body),
        Some("m.video") => caption_or("Video", content, body),
        Some("m.audio") if content.get("org.matrix.msc3245.voice").is_some() => "Voice message".to_owned(),
        Some("m.audio") => caption_or("Audio", content, body),
        Some("m.file") => caption_or("File", content, body),
        Some("m.location") => "Location".to_owned(),
        _ => body.to_owned(),
    }
}

/// Whether a message is nothing but a reel's link: its text, or the caption (else file name) of the bridge's preview
/// image or fetched video, as `describe_message` reads them.
fn is_shared_reel(msgtype: Option<&str>, content: &Value, body: &str) -> bool {
    if !matches!(msgtype, Some("m.text" | "m.notice" | "m.image" | "m.video")) {
        return false;
    }
    let has_html = match msgtype {
        Some("m.image" | "m.video") => has_caption(content),
        _ => true,
    };
    let html = has_html
        .then(|| (content["format"].as_str() == Some("org.matrix.custom.html")).then(|| content["formatted_body"].as_str()).flatten())
        .flatten();
    reels::caption_is_only_reel_link((!body.is_empty()).then_some(body), html)
}

fn has_caption(content: &Value) -> bool {
    matches!((content["body"].as_str(), content["filename"].as_str()), (Some(body), Some(filename)) if body != filename && !body.is_empty())
}

/// "Photo", or its caption when it has one (a caption is a `filename` different from the `body`).
fn caption_or(label: &str, content: &Value, body: &str) -> String {
    if has_caption(content) && !body.is_empty() { format!("{label}: {body}") } else { label.to_owned() }
}

/// At most this many people from each place a search looks.
const PEOPLE_LIMIT: usize = 30;

/// Someone to start a chat with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub user_id: String,
    pub name: Option<String>,
    pub avatar: Option<String>,
}

/// The directory's `found` people for `query`, without the user (`own`) and bridge bots; a full Matrix ID typed in
/// comes first even when the directory doesn't know it.
fn people_results(own: &str, query: &str, found: Vec<Person>) -> Vec<Person> {
    let mut people: Vec<Person> = found.into_iter().filter(|p| p.user_id != own && !Network::is_bridge_bot(&p.user_id)).collect();
    if UserId::parse(query).is_ok() && query != own && !Network::is_bridge_bot(query) && people.iter().all(|p| p.user_id != query) {
        people.insert(0, Person { user_id: query.to_owned(), name: None, avatar: None });
    }
    people
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn roles_follow_power_levels() {
        assert_eq!(role_of(100), "admin");
        assert_eq!(role_of(50), "moderator");
        assert_eq!(role_of(0), "member");
    }

    #[test]
    fn events_become_one_line() {
        let text = |v: Value| event_text(&v);
        assert_eq!(text(json!({"type": "m.room.message", "content": {"msgtype": "m.text", "body": "hi"}})), "hi");
        assert_eq!(
            text(json!({"type": "m.room.message", "content": {"msgtype": "m.text", "body": "* hey", "m.new_content": {"msgtype": "m.text", "body": "hey"}}})),
            "hey"
        );
        assert_eq!(text(json!({"type": "m.room.message", "content": {"msgtype": "m.image", "body": "a.jpg", "filename": "a.jpg"}})), "Photo");
        assert_eq!(
            text(json!({"type": "m.room.message", "content": {"msgtype": "m.image", "body": "Look!", "filename": "a.jpg"}})),
            "Photo: Look!"
        );
        assert_eq!(text(json!({"type": "m.room.message", "content": {}})), "Deleted message");
        // Shared reels: a link (or the bridge's Markdown and HTML forms), and the preview image or fetched video.
        let link = "https://www.instagram.com/reel/Deuz27hhTDV/";
        let message = |content: Value| json!({"type": "m.room.message", "content": content});
        assert_eq!(text(message(json!({"msgtype": "m.text", "body": link}))), "Reel");
        assert_eq!(text(message(json!({"msgtype": "m.notice", "body": format!("[{link}]({link}?igsh=1)")}))), "Reel");
        let html = format!(r#"<a href="{link}?igsh=1">{link}</a>"#);
        let shared = json!({"msgtype": "m.text", "body": format!("{link} shared a reel"), "format": "org.matrix.custom.html", "formatted_body": html});
        assert_eq!(text(message(shared)), "Reel");
        assert_eq!(text(message(json!({"msgtype": "m.image", "body": link, "filename": "reel.jpg"}))), "Reel");
        assert_eq!(text(message(json!({"msgtype": "m.video", "body": link}))), "Reel");
        assert_eq!(
            text(message(json!({"msgtype": "m.image", "body": link, "m.new_content": {"msgtype": "m.video", "body": link}}))),
            "Reel"
        );
        // Homeserver-bundled replacement (how /event and /threads return edited messages).
        assert_eq!(
            text(json!({
                "type": "m.room.message",
                "content": {"msgtype": "m.image", "body": "reel.jpg"},
                "unsigned": {"m.relations": {"m.replace": {"content": {"m.new_content": {"msgtype": "m.video", "body": link}}}}}
            })),
            "Reel"
        );
        // Thread/pinned reply with Matrix reply fallback around a reel link.
        let reply = json!({
            "msgtype": "m.text",
            "body": format!("> <@a:s> earlier\n\n{link}"),
            "format": "org.matrix.custom.html",
            "formatted_body": format!(r#"<mx-reply><blockquote>earlier</blockquote></mx-reply><a href="{link}">{link}</a>"#),
            "m.relates_to": {"m.in_reply_to": {"event_id": "$root"}}
        });
        assert_eq!(text(message(reply)), "Reel");
        // More than the link keeps its text.
        assert_eq!(text(message(json!({"msgtype": "m.text", "body": format!("{link} so good")}))), format!("{link} so good"));
        assert_eq!(text(message(json!({"msgtype": "m.file", "body": link, "filename": "x.bin"}))), format!("File: {link}"));
        assert_eq!(text(json!({"type": "m.room.encrypted", "content": {"algorithm": "x"}})), "Encrypted message");
    }

    #[test]
    fn people_leave_out_the_user_and_bridge_bots_and_offer_a_typed_id() {
        let person = |id: &str| Person { user_id: id.to_owned(), name: Some(id.to_owned()), avatar: None };
        let own = "@me:example.com";
        let found = vec![person(own), person("@whatsappbot:example.com"), person("@ana:example.com")];
        let ids = |people: Vec<Person>| people.into_iter().map(|p| p.user_id).collect::<Vec<_>>();
        assert_eq!(ids(people_results(own, "ana", found.clone())), vec!["@ana:example.com"]);
        assert_eq!(
            ids(people_results(own, "@bob:matrix.org", found.clone())),
            vec!["@bob:matrix.org", "@ana:example.com"]
        );
        // Not twice, and never yourself or a bot.
        assert_eq!(ids(people_results(own, "@ana:example.com", found.clone())), vec!["@ana:example.com"]);
        assert_eq!(ids(people_results(own, own, vec![])), Vec::<String>::new());
        assert_eq!(ids(people_results(own, "@telegrambot:example.com", vec![])), Vec::<String>::new());
    }
}
