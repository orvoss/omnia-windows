//! The open chat: its timeline, typing, and everything done to its messages.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings};
use matrix_sdk::room::edit::EditedContent;
use matrix_sdk::ruma::events::poll::unstable_end::UnstablePollEndEventContent;
use matrix_sdk::ruma::events::poll::unstable_response::UnstablePollResponseEventContent;
use matrix_sdk::ruma::events::StateEventType;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::message::{
    MessageType, TextMessageEventContent,
};
use matrix_sdk::ruma::{OwnedEventId, UInt, api::client::receipt::create_receipt::v3::ReceiptType};
use matrix_sdk_ui::timeline::{
    TimelineEventFocusThreadMode, TimelineFocus,
    AttachmentConfig, AttachmentSource, EventSendState, EventTimelineItem, MsgLikeKind, RoomExt, Timeline,
    TimelineItemContent,
};
use serde::Serialize;
use tracing::debug;

use super::cache_warm;
use super::composer::{self, ComposerMentions};
use super::kept::RoomKept;
use super::media::{self, MediaRegistry};
use super::merged;
use super::timeline::{self, OtherRoom, TimelineEntry, TimelineView, Wanted};
use super::{Omnia, OpenRoom, PAGINATION_EVENTS};
use crate::diff::{self, ListDiff};
use crate::events::{CoreEvent, Sink};
use crate::omnia::hidden::HiddenIndex;
use crate::omnia::network::Network;
use crate::omnia::room_features::{ChatFeatures, FileProblem};

/// What can be done to a message, for its menu and hover bar: the user's rights in the room, the SDK's rules (only
/// the user's own text can be edited) and the network's limits (`room_features`, including time limits).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageActions {
    pub reply: bool,
    pub thread: bool,
    pub edit: bool,
    pub remove: bool,
    pub react: bool,
    /// The only reactions the network takes, if it limits them.
    pub allowed_reactions: Option<Vec<String>>,
    pub copy: bool,
    pub copy_link: bool,
    pub end_poll: bool,
    /// A message that failed to send: send it again, or give up on it.
    pub retry: bool,
    pub cancel: bool,
    pub view_source: bool,
    /// The user may pin it (and it isn't pinned), or unpin it (and it is): the power level for `m.room.pinned_events`.
    pub pin: bool,
    pub unpin: bool,
    /// Send a copy to other chats (messages, not polls or stickers).
    pub forward: bool,
    /// Report it to the server's admins (someone else's message).
    pub report: bool,
    /// "Report as ad": a bridged person's message (not a bridge bot's, nor the user's own).
    pub report_ad: bool,
}

/// What "Report as ad" offers for a message: its text or caption, and the links in it the user can hide too (all
/// ticked to start with: an ad's text changes, its link rarely does).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdReport {
    pub text: Option<String>,
    pub links: Vec<String>,
    pub event_id: Option<String>,
}

/// "Report as ad" offers at most this many links.
const MAX_AD_LINKS: usize = 5;

/// Messages loaded on each side of a message a chat is opened at.
const FOCUS_CONTEXT_EVENTS: u16 = 20;
/// Maximum time a pagination or focused-timeline network request may wait before failing cleanly.
const PAGINATION_TIMEOUT: Duration = Duration::from_secs(20);
/// If a cold room opens with fewer than this many items on disk, give the room subscription sync a brief head start
/// before firing a competing `/messages` request so they don't race and discard each other's responses.
const COLD_SYNC_MIN_EVENTS: usize = 15;
const COLD_SYNC_WAIT: Duration = Duration::from_millis(400);

/// What a file sent to the open chat comes from: a path (picked or dropped) or bytes (pasted).
pub enum FileSource {
    Path(PathBuf),
    Bytes { bytes: Vec<u8>, filename: String },
}

impl Omnia {
    /// Opens a chat: its timeline arrives as [`CoreEvent::Timeline`] diffs, starting with a reset. Returns the
    /// generation those events carry.
    pub async fn open_room(&self, room_id: &str) -> Result<u64> {
        self.open_room_at(room_id, None).await
    }

    /// Opens a chat around one of its messages (a reply's original, a pinned or top message, a permalink) when
    /// `focus` is an event id: a focused timeline, loaded from the server around it, that pages both ways
    /// ([`Omnia::paginate_forward`]) and gets no new messages; the UI goes back to the live chat to send. Otherwise
    /// like [`Omnia::open_room`].
    pub async fn open_room_at(&self, room_id: &str, focus: Option<&str>) -> Result<u64> {
        let seq = self.open_seq.fetch_add(1, Ordering::AcqRel) + 1;
        let merged_with = self.data.merged.get().rooms_merged_with(room_id);
        // Park the currently open room right away under a brief lock so reopening the same live room can reuse its
        // warm timeline, without holding `self.open` across any async setup below.
        {
            let mut open = self.open.lock().await;
            self.park(open.take());
        }
        let live = focus.is_none();
        let (room, timeline) = match focus {
            None => {
                let room = self.room(room_id)?;
                // A chat closed a moment ago still has its live timeline.
                let warm = self.warm.lock().unwrap_or_else(|e| e.into_inner()).take(room.room_id());
                let timeline = match warm {
                    Some(timeline) => timeline,
                    None => {
                        // Pre-hydrate contiguous cached chunks from SQLite (no network) before building the timeline
                        // so previously-visited or pre-warmed chats render a full screen in one shot.
                        cache_warm::hydrate_room_cache(&self.client, &room, cache_warm::INITIAL_CACHE_EVENTS).await;
                        Arc::new(room.timeline().await.context("opening the chat")?)
                    }
                };
                (room, timeline)
            }
            // A merged chat's message may be in any of its rooms: it's shown in its own room's timeline.
            Some(event_id) => {
                let candidates = std::iter::once(room_id.to_owned()).chain(merged_with.iter().filter(|r| *r != room_id).cloned());
                let mut found = None;
                for candidate in candidates {
                    if self.open_seq.load(Ordering::Acquire) != seq {
                        return Ok(0);
                    }
                    let Ok(room) = self.room(&candidate) else { continue };
                    if let Ok(Ok(timeline)) = tokio::time::timeout(PAGINATION_TIMEOUT, focused_timeline(&room, event_id)).await {
                        found = Some((room, Arc::new(timeline)));
                        break;
                    }
                }
                found.ok_or_else(|| anyhow!("That message couldn't be found. It may have been deleted."))?
            }
        };
        if self.open_seq.load(Ordering::Acquire) != seq {
            if live {
                self.park_timelines(std::iter::once(&timeline));
            }
            return Ok(0);
        }

        let (items, stream) = timeline.subscribe().await;
        let own = self.client.user_id().ok_or_else(|| anyhow!("Not signed in"))?.to_owned();
        let room_id = room.room_id().to_owned();
        let rid = room_id.to_string();

        // A merged chat's other rooms (live timelines only), loaded together.
        let other_rooms: Vec<matrix_sdk::Room> = if live {
            merged_with.iter().filter(|r| **r != rid).filter_map(|r| self.room(r).inspect_err(|e| debug!("Merged chat room {r}: {e}")).ok()).collect()
        } else {
            Vec::new()
        };
        // Built together, those that aren't warm (pre-hydrating each cold room from SQLite first).
        let other_timelines = futures_util::future::join_all(other_rooms.iter().map(|r| async {
            let warm = self.warm.lock().unwrap_or_else(|e| e.into_inner()).take(r.room_id());
            match warm {
                Some(timeline) => Ok(timeline),
                None => {
                    cache_warm::hydrate_room_cache(&self.client, r, cache_warm::INITIAL_CACHE_EVENTS).await;
                    r.timeline().await.map(Arc::new)
                }
            }
        }))
        .await;
        let mut others = Vec::new();
        let mut other_views = Vec::new();
        let mut streams: Vec<TimelineStream> = vec![Box::pin(stream.map(|d| (0, d)))];
        let mut options = vec![merged::SendViaOption { room_id: rid.clone(), network: merged::network_of(&room).await, name: merged::name_of(&room) }];
        for (other, made) in other_rooms.iter().zip(other_timelines) {
            let other_id = other.room_id().to_string();
            let timeline = match made {
                Ok(t) => t,
                Err(e) => {
                    debug!("No timeline for merged chat room {other_id}: {e}");
                    continue;
                }
            };
            let (items, stream) = timeline.subscribe().await;
            let n = streams.len();
            streams.push(Box::pin(stream.map(move |d| (n, d))));
            let network = merged::network_of(other).await;
            options.push(merged::SendViaOption { room_id: other_id.clone(), network, name: merged::name_of(other) });
            other_views.push(OtherRoom::new(other_id.clone(), network, items, self.room_kept(other, &other_id).await));
            others.push(merged::OpenMember { room_id: other_id, timeline });
        }

        let initial_item_count = items.len();
        let mut view = TimelineView::new(items, self.media.clone(), own).with_kept(self.room_kept(&room, &rid).await).in_room(rid.clone());
        if !other_views.is_empty() {
            view = view.merged_with(options[0].network, other_views);
        }
        let mut wanted = Wanted::default();
        let entries = view.build(&mut wanted);
        let rooms: Vec<matrix_sdk::Room> = std::iter::once(room.clone()).chain(other_rooms.iter().filter(|r| others.iter().any(|o| o.room_id == r.room_id().as_str())).cloned()).collect();
        let timelines: Vec<Arc<Timeline>> = std::iter::once(timeline.clone()).chain(others.iter().map(|o| o.timeline.clone())).collect();

        // Commit under a brief lock only if no newer `open_room_at` superseded this one while we were preparing.
        let generation = {
            let mut open = self.open.lock().await;
            if self.open_seq.load(Ordering::Acquire) != seq {
                if live {
                    self.park_timelines(timelines.iter());
                }
                return Ok(0);
            }
            self.park(open.take());
            let generation = self.generation.fetch_add(1, Ordering::Relaxed) + 1;
            (self.sink)(CoreEvent::Timeline { room_id: rid.clone(), generation, diffs: vec![ListDiff::Reset { values: entries.clone() }] });
            view.entries = entries;
            let send_via = Arc::new(std::sync::Mutex::new(merged::SendVia::new(rid.clone(), generation, options)));
            if !others.is_empty() {
                send_via.lock().unwrap_or_else(|e| e.into_inner()).set_latest(view.latest_message_room.clone(), view.latest_incoming_room.clone(), &self.sink);
            }
            let task = tokio::spawn(run_timeline(
                view,
                wanted,
                futures_util::stream::select_all(streams),
                timelines,
                rooms.clone(),
                send_via.clone(),
                self.rebuild_rows.clone(),
                self.sink.clone(),
                rid.clone(),
                generation,
            ));
            let typing = tokio::spawn(merged::run_typing(rooms.clone(), self.sink.clone(), rid, generation));
            let cold_wait_until = (live && initial_item_count < COLD_SYNC_MIN_EVENTS)
                .then(|| tokio::time::Instant::now() + COLD_SYNC_WAIT);
            *open = Some(OpenRoom { generation, live, cold_wait_until, timeline, others, send_via, task, typing });
            // Its toasts go, and it doesn't notify while it's on screen.
            let main = super::notifications::with_rules(&self.data, |rules| rules.notification_room(room_id.as_str()));
            self.notifier.set_open_room(Some(room_id.to_string()));
            self.notifier.clear(&self.sink, &main);
            generation
        };

        // Update sliding-sync room subscriptions asynchronously outside `self.open`, serialized so rapid room
        // switches skip intermediate rooms and only subscribe to the final open chat.
        let sync = self.sync.clone();
        let open_seq = self.open_seq.clone();
        let sub_lock = self.subscriptions_lock.clone();
        let subscribed: Vec<matrix_sdk::ruma::OwnedRoomId> = rooms.iter().map(|r| r.room_id().to_owned()).collect();
        self.spawn(async move {
            let _guard = sub_lock.lock().await;
            if open_seq.load(Ordering::Acquire) != seq {
                return;
            }
            let refs: Vec<&matrix_sdk::ruma::RoomId> = subscribed.iter().map(|r| r.as_ref()).collect();
            sync.room_list_service().set_room_subscriptions(&refs).await;
        });

        Ok(generation)
    }

    /// Keeps others' messages of `room` for when they're deleted; a hidden chat's media and a group's aren't.
    async fn room_kept(&self, room: &matrix_sdk::Room, room_id: &str) -> RoomKept {
        let hidden = {
            let (hidden, folders) = (self.data.hidden.get(), self.data.folders.get());
            HiddenIndex::new(&hidden, &folders.folders).is_hidden(&[room_id.to_owned()])
        };
        let group = !room.is_direct().await.unwrap_or(false);
        RoomKept::new(self.kept.clone(), room_id.to_owned(), hidden, group)
    }

    /// Closes the open chat, if it's still `generation`.
    pub async fn close_room(&self, generation: u64) {
        let mut open = self.open.lock().await;
        if open.as_ref().is_some_and(|o| o.generation == generation) {
            self.park(open.take());
            self.notifier.set_open_room(None);
        }
    }

    /// Keeps a closed chat's live timelines warm (every room of a merged chat), so reopening it is instant.
    fn park(&self, closed: Option<OpenRoom>) {
        let Some(closed) = closed.filter(|c| c.live) else { return };
        self.park_timelines(std::iter::once(&closed.timeline).chain(closed.others.iter().map(|o| &o.timeline)));
    }

    fn park_timelines<'a>(&self, timelines: impl IntoIterator<Item = &'a Arc<Timeline>>) {
        let mut warm = self.warm.lock().unwrap_or_else(|e| e.into_inner());
        for timeline in timelines {
            warm.park(timeline.room().room_id().to_owned(), timeline.clone());
        }
    }

    /// Drops the warm timelines of chats that were left or hidden.
    pub(super) fn forget_warm(&self, rooms: &[String]) {
        let ids: Vec<matrix_sdk::ruma::OwnedRoomId> = rooms.iter().filter_map(|r| matrix_sdk::ruma::RoomId::parse(r).ok()).collect();
        self.warm.lock().unwrap_or_else(|e| e.into_inner()).invalidate(ids.iter().map(|r| r.as_ref()));
    }

    pub(super) async fn open_timeline(&self, generation: u64) -> Result<Arc<Timeline>> {
        {
            let open = self.open.lock().await;
            if let Some(o) = open.as_ref().filter(|o| o.generation == generation) {
                return Ok(o.timeline.clone());
            }
        }
        // The thread pane's timeline takes the same commands (reply, react, edit, ...) with its own generation.
        match self.thread_timeline(generation).await {
            Some(timeline) => Ok(timeline),
            None => bail!("That chat is no longer open"),
        }
    }

    pub(super) async fn open_item(&self, generation: u64, id: &str) -> Result<(Arc<Timeline>, EventTimelineItem)> {
        // A merged chat's other rooms' messages have ids starting with their room id.
        let (timeline, id) = match self.member_item_timeline(generation, id).await? {
            Some((timeline, own_id)) => (timeline, own_id),
            None => (self.open_timeline(generation).await?, id.to_owned()),
        };
        let item = timeline
            .items()
            .await
            .iter()
            .find(|i| i.unique_id().0 == id)
            .and_then(|i| i.as_event().cloned())
            .ok_or_else(|| anyhow!("That message is no longer in the chat"))?;
        Ok((timeline, item))
    }

    /// Loads newer messages of a chat opened at a message; returns whether it reached the newest one (the UI then
    /// goes back to the live chat).
    pub async fn paginate_forward(&self, generation: u64) -> Result<bool> {
        let timeline = self.open_timeline(generation).await?;
        tokio::time::timeout(PAGINATION_TIMEOUT, timeline.paginate_forwards(PAGINATION_EVENTS))
            .await
            .map_err(|_| anyhow!("Loading newer messages timed out. Check your connection and try again."))?
            .context("loading newer messages")
    }

    /// A merged chat loads older messages of each of its rooms that has more, and is at its start once all are.
    pub async fn paginate_back(&self, generation: u64) -> Result<()> {
        let cold_wait_until = {
            let mut open = self.open.lock().await;
            open.as_mut()
                .filter(|o| o.generation == generation)
                .and_then(|o| o.cold_wait_until.take())
        };
        let timelines = self.open_timelines(generation).await?;
        let primary_room_id = timelines[0].room().room_id().to_owned();
        let room_id = primary_room_id.to_string();
        (self.sink)(CoreEvent::Paginating { room_id: room_id.clone(), generation, running: true, at_start: false });

        // For a cold room that just subscribed via `set_room_subscriptions`, give sliding sync a brief head start
        // (up to 400 ms, waking as soon as sync delivers events) so `/messages` doesn't race the subscription sync.
        if let Some(deadline) = cold_wait_until
            && matches!(self.sync.state().get(), matrix_sdk_ui::sync_service::State::Running)
            && self.wait_for_cold_subscription(&primary_room_id, deadline).await
        {
            (self.sink)(CoreEvent::Paginating { room_id, generation, running: false, at_start: false });
            return Ok(());
        }

        let mut loading = Vec::new();
        for timeline in &timelines {
            if timelines.len() == 1 || !timeline::is_at_start(&timeline.items().await) {
                loading.push(timeline.paginate_backwards(PAGINATION_EVENTS));
            }
        }
        let Ok(results) = tokio::time::timeout(PAGINATION_TIMEOUT, futures_util::future::join_all(loading)).await else {
            (self.sink)(CoreEvent::Paginating { room_id, generation, running: false, at_start: false });
            bail!("Loading older messages timed out. Check your connection and try again.");
        };
        let at_start = results.iter().all(|r| *r.as_ref().unwrap_or(&false));
        (self.sink)(CoreEvent::Paginating { room_id, generation, running: false, at_start });
        results.into_iter().find(Result::is_err).unwrap_or(Ok(true)).map(|_| ()).context("loading older messages")
    }

    /// Waits briefly until `deadline` for a cold room's initial subscription sync to land in the event cache.
    /// Returns `true` if sync already delivered enough events (`>= COLD_SYNC_MIN_EVENTS`) to skip `/messages`.
    async fn wait_for_cold_subscription(
        &self,
        room_id: &matrix_sdk::ruma::RoomId,
        deadline: tokio::time::Instant,
    ) -> bool {
        let mut updates = self.client.event_cache().subscribe_to_room_generic_updates();
        let cached_len = || async {
            self.client
                .event_cache()
                .room(room_id)
                .await
                .ok()
                .map(|(cache, _)| cache)
                .map(|cache| async move { cache.events().await.map(|e| e.len()).unwrap_or(0) })
        };
        if let Some(fut) = cached_len().await
            && fut.await >= COLD_SYNC_MIN_EVENTS
        {
            return true;
        }
        loop {
            match tokio::time::timeout_at(deadline, updates.recv()).await {
                Ok(Ok(update)) if update.room_id == room_id => {
                    if let Some(fut) = cached_len().await
                        && fut.await >= COLD_SYNC_MIN_EVENTS
                    {
                        return true;
                    }
                    // Sync updated this room (likely delivering a fresh prev_batch token); proceed to paginate now.
                    return false;
                }
                Ok(Ok(_)) => continue,
                Ok(Err(tokio::sync::broadcast::error::RecvError::Lagged(_))) => continue,
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) | Err(_) => return false,
            }
        }
    }

    /// Sends a Markdown message to the open chat, as a reply to `reply_to` (an event id) if given. Picked
    /// `mentions` become pills in its HTML and `m.mentions`.
    pub async fn send_text(&self, generation: u64, body: &str, reply_to: Option<&str>, mentions: &ComposerMentions) -> Result<()> {
        self.send_text_in(generation, body, reply_to, mentions, None).await
    }

    /// [`Omnia::send_text`], translated into `translate_to` first when that's set (the chat's outgoing translation,
    /// like the phone's `OmniaTranslatingTimeline`): sent as plain text, as written if it couldn't be translated.
    pub async fn send_text_in(
        &self,
        generation: u64,
        body: &str,
        reply_to: Option<&str>,
        mentions: &ComposerMentions,
        translate_to: Option<&str>,
    ) -> Result<()> {
        let body = body.trim();
        if body.is_empty() {
            return Ok(());
        }
        let translated = self.outgoing_text(body, translate_to).await;
        let timeline = self.send_timeline(generation, reply_to).await?;
        if let Some(max) = self.features(&timeline).and_then(|f| f.max_text_length)
            && body.chars().count() > max as usize
        {
            bail!("That message is too long for this network (the most is {max} characters)");
        }
        let content = match &translated {
            Some(text) => composer::plain_content(text, mentions),
            None => composer::text_content(body, mentions, self.can_mention_room(&timeline).await),
        };
        match reply_to {
            Some(event_id) => {
                let event_id = OwnedEventId::try_from(event_id).context("bad event id")?;
                timeline.send_reply(content, event_id).await.context("sending")?;
            }
            None => {
                timeline.send(content.with_relation(None).into()).await.context("sending")?;
            }
        }
        Ok(())
    }

    /// Changes a message's text (a file's caption).
    pub async fn edit(&self, generation: u64, id: &str, body: &str, mentions: &ComposerMentions) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        let content = composer::text_content(body.trim(), mentions, self.can_mention_room(&timeline).await);
        let body = body.trim();
        let is_media = matches!(
            item.content().as_message().map(|m| m.msgtype()),
            Some(MessageType::Image(_) | MessageType::Video(_) | MessageType::Audio(_) | MessageType::File(_))
        );
        let edited = if is_media {
            let MessageType::Text(text) = content.msgtype else { bail!("That caption can't be edited") };
            EditedContent::MediaCaption {
                caption: (!body.is_empty()).then_some(text.body),
                formatted_caption: text.formatted.filter(|_| !body.is_empty()),
                mentions: content.mentions,
            }
        } else {
            if body.is_empty() {
                bail!("A message can't be empty. Remove it instead.");
            }
            EditedContent::RoomMessage(content)
        };
        timeline.edit(&item.identifier(), edited).await.context("editing the message")
    }

    /// Removes a message (for everyone).
    pub async fn remove(&self, generation: u64, id: &str) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        timeline.redact(&item.identifier(), None).await.context("removing the message")
    }

    /// Adds the reaction `key`, or takes it back if the user already reacted with it.
    pub async fn toggle_reaction(&self, generation: u64, id: &str, key: &str) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        if let Some(allowed) = self.features(&timeline).and_then(|f| f.allowed_reactions.clone())
            && !allowed.iter().any(|a| a == key)
        {
            bail!("This network doesn't take that reaction");
        }
        timeline.toggle_reaction(&item.identifier(), key).await.context("reacting")?;
        Ok(())
    }

    /// Votes in a poll (replacing the user's earlier vote).
    pub async fn vote(&self, generation: u64, id: &str, answers: Vec<String>) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        let event_id = item.event_id().ok_or_else(|| anyhow!("That poll isn't sent yet"))?.to_owned();
        timeline.send(UnstablePollResponseEventContent::new(answers, event_id).into()).await.context("voting")?;
        Ok(())
    }

    pub async fn end_poll(&self, generation: u64, id: &str) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        let event_id = item.event_id().ok_or_else(|| anyhow!("That poll isn't sent yet"))?.to_owned();
        let text = "The poll has ended";
        timeline.send(UnstablePollEndEventContent::new(text, event_id).into()).await.context("ending the poll")?;
        Ok(())
    }

    /// Sends a message that failed again.
    pub async fn retry_send(&self, generation: u64, id: &str) -> Result<()> {
        let (_, item) = self.open_item(generation, id).await?;
        let handle = item.local_echo_send_handle().ok_or_else(|| anyhow!("That message was sent"))?;
        handle.unwedge().await.context("sending again")?;
        Ok(())
    }

    /// Gives up on a message that hasn't been sent.
    pub async fn cancel_send(&self, generation: u64, id: &str) -> Result<()> {
        let (_, item) = self.open_item(generation, id).await?;
        let handle = item.local_echo_send_handle().ok_or_else(|| anyhow!("That message was sent"))?;
        handle.abort().await.context("cancelling")?;
        Ok(())
    }

    /// What can be done to a message right now.
    pub async fn message_actions(&self, generation: u64, id: &str) -> Result<MessageActions> {
        let (timeline, item) = self.open_item(generation, id).await?;
        // A deleted message drawn from its kept copy: copy it or look at its source, nothing else.
        if let Some(copy) = self.kept_copy(&item) {
            return Ok(MessageActions { copy: !copy_text_of(&copy.message).is_empty(), view_source: true, ..Default::default() });
        }
        let room = timeline.room();
        let own = room.own_user_id().to_owned();
        let levels = room.power_levels().await.ok();
        let features = self.features(&timeline);
        let now = chrono::Utc::now().timestamp_millis();
        let sent_at = i64::from(item.timestamp().0);
        let failed = matches!(item.send_state(), Some(EventSendState::SendingFailed { .. }));
        let sent = item.event_id().is_some();
        let can_pin = levels.as_ref().is_some_and(|l| l.user_can_send_state(&own, StateEventType::RoomPinnedEvents));
        let pinned = item.event_id().is_some_and(|id| room.pinned_event_ids().is_some_and(|p| p.iter().any(|p| p == id)));
        let content = item.content();
        let is_poll = content.is_poll();
        let removable = !matches!(content.as_msglike().map(|m| &m.kind), Some(MsgLikeKind::Redacted)) && content.as_msglike().is_some();
        let can_remove_room = levels.as_ref().is_some_and(|l| {
            if item.is_own() { l.user_can_redact_own_event(&own) } else { l.user_can_redact_event_of_other(&own) }
        });
        let ok = |f: fn(&ChatFeatures) -> bool| features.as_ref().is_none_or(f);
        Ok(MessageActions {
            reply: sent && item.can_be_replied_to() && ok(ChatFeatures::can_reply),
            thread: sent && item.can_be_replied_to() && ok(ChatFeatures::can_thread),
            edit: sent && item.is_editable() && features.as_ref().is_none_or(|f| f.can_edit(sent_at, now)),
            remove: sent
                && removable
                && can_remove_room
                // A network's delete limits are for the user's own messages; removing someone else's is the room's
                // moderation, which the bridge doesn't carry over anyway.
                && (!item.is_own() || features.as_ref().is_none_or(|f| f.can_delete(sent_at, now))),
            react: sent && removable && ok(ChatFeatures::can_react),
            allowed_reactions: features.as_ref().and_then(|f| f.allowed_reactions.clone()),
            copy: !copy_text(content).is_empty(),
            copy_link: sent,
            end_poll: sent && is_poll && item.is_own() && !poll_ended(content) && ok(ChatFeatures::can_poll),
            retry: failed,
            cancel: !sent,
            view_source: item.original_json().is_some(),
            pin: can_pin && sent && !pinned,
            unpin: can_pin && sent && pinned,
            forward: sent && content.as_message().is_some(),
            // A report goes to omnia's own single-user server, which means nothing for a bridged person's message.
            report: sent
                && !item.is_own()
                && Network::of_user(item.sender().as_str()).is_none()
                && !Network::is_bridge_bot(item.sender().as_str()),
            report_ad: sent
                && !item.is_own()
                && Network::of_user(item.sender().as_str()).is_some()
                && Network::is_reportable_ad_sender(item.sender().as_str()),
        })
    }

    /// What "Report as ad" offers for a message ([`AdReport`]).
    pub async fn ad_report(&self, generation: u64, id: &str) -> Result<AdReport> {
        let (_, item) = self.open_item(generation, id).await?;
        let text = match super::facts::content(item.content()) {
            crate::omnia::event_facts::EventContent::Message(message) => {
                crate::omnia::telegram_ads::texts(&message).into_iter().next().map(str::to_owned).filter(|t| !t.trim().is_empty())
            }
            _ => None,
        };
        let links = text.as_deref().map(crate::omnia::reported_ads::links_in).unwrap_or_default();
        Ok(AdReport {
            text,
            links: links.into_iter().take(MAX_AD_LINKS).collect(),
            event_id: item.event_id().map(|e| e.to_string()),
        })
    }

    /// The copy omnia kept of `item`, if it is deleted (the timeline draws it from that copy).
    fn kept_copy(&self, item: &EventTimelineItem) -> Option<crate::omnia::kept_messages::KeptMessage> {
        if !matches!(item.content().as_msglike().map(|m| &m.kind), Some(MsgLikeKind::Redacted)) {
            return None;
        }
        self.kept.copy_of(item.event_id()?.as_str())
    }

    /// A message's text, for Copy.
    pub async fn message_text(&self, generation: u64, id: &str) -> Result<String> {
        let (_, item) = self.open_item(generation, id).await?;
        if let Some(copy) = self.kept_copy(&item) {
            return Ok(copy_text_of(&copy.message));
        }
        Ok(copy_text(item.content()))
    }

    /// A message's event as the server sent it, pretty-printed, for View source.
    pub async fn message_source(&self, generation: u64, id: &str) -> Result<String> {
        let (_, item) = self.open_item(generation, id).await?;
        if let Some(copy) = self.kept_copy(&item) {
            return Ok(serde_json::to_string_pretty(&copy.as_event())?);
        }
        let raw = item.original_json().ok_or_else(|| anyhow!("That message has no source yet"))?;
        let value: serde_json::Value = raw.deserialize_as().context("reading the event")?;
        Ok(serde_json::to_string_pretty(&value)?)
    }

    /// Sends a file to the open chat, with a caption and as a reply if given. A network that drops captions gets
    /// the caption as its own message after the file (like the phone).
    pub async fn send_file(
        &self,
        generation: u64,
        file: FileSource,
        caption: Option<String>,
        reply_to: Option<&str>,
        translate_to: Option<&str>,
    ) -> Result<()> {
        let timeline = self.send_timeline(generation, reply_to).await?;
        let (bytes, filename) = match file {
            FileSource::Path(path) => {
                let filename = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
                (tokio::fs::read(&path).await.context("reading the file")?, filename)
            }
            FileSource::Bytes { bytes, filename } => (bytes, filename),
        };
        let mime = mime_of(&filename, &bytes);
        let msg_type = msg_type_of(&mime);
        let features = self.features(&timeline);
        if let Some(features) = &features
            && let Some(problem) = features.file_problem(msg_type, Some(mime.essence_str()), Some(bytes.len() as i64))
        {
            bail!(match problem {
                FileProblem::UnsupportedType => "This network doesn't take that kind of file".to_owned(),
                FileProblem::TooLarge { max_size } => format!("That file is too big for this network (the most is {})", human_size(max_size)),
            });
        }
        let caption = caption.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
        // The chat's outgoing translation covers captions too.
        let caption = match caption {
            Some(c) => Some(self.outgoing_text(&c, translate_to).await.unwrap_or(c)),
            None => None,
        };
        let separate_caption = caption.is_some() && features.as_ref().is_some_and(|f| f.drops_caption(msg_type));
        let config = AttachmentConfig {
            in_reply_to: reply_to.map(OwnedEventId::try_from).transpose().context("bad event id")?,
            caption: if separate_caption { None } else { caption.clone().map(TextMessageEventContent::markdown) },
            ..Default::default()
        };
        timeline
            .send_attachment(AttachmentSource::Data { bytes, filename }, mime, config)
            .await
            .context("sending the file")?;
        if separate_caption && let Some(caption) = caption {
            self.send_text(generation, &caption, None, &ComposerMentions::default()).await?;
        }
        Ok(())
    }

    /// Tells the chat whether the user is typing.
    pub async fn set_typing(&self, generation: u64, typing: bool) -> Result<()> {
        let timeline = self.send_timeline(generation, None).await?;
        timeline.room().typing_notice(typing).await.context("sending typing")?;
        Ok(())
    }

    /// Marks the open chat read up to its newest message (every room of a merged chat).
    pub async fn mark_read(&self, generation: u64) -> Result<()> {
        for timeline in self.open_timelines(generation).await? {
            timeline.mark_as_read(ReceiptType::Read).await.context("marking the chat read")?;
        }
        Ok(())
    }

    /// A message's file (`key` from its [`media::MediaRef`]), decrypted, with its MIME type; a thumbnail of about
    /// `size` px if asked and the file isn't encrypted (the server can't make thumbnails of those).
    pub async fn media(&self, key: &str, size: Option<u32>) -> Result<(Vec<u8>, String)> {
        let (source, mime) = self.media.source(key);
        let format = match (&source, size) {
            (MediaSource::Plain(_), Some(size)) => {
                MediaFormat::Thumbnail(MediaThumbnailSettings::new(UInt::from(size), UInt::from(size)))
            }
            _ => MediaFormat::File,
        };
        let is_thumbnail = matches!(format, MediaFormat::Thumbnail(_));
        // A copy kept for a deleted message is read before anything is downloaded.
        let kept_source = source.clone();
        let request = MediaRequestParameters { source: source.clone(), format };
        let bytes = match self.kept.read_media(&kept_source) {
            Some(bytes) => bytes,
            None => {
                let bytes = match self.client.media().get_media_content(&request, true).await {
                    Ok(bytes) => bytes,
                    Err(thumb_err) if is_thumbnail && super::thumbnail_should_fall_back(&thumb_err) => {
                        let full = MediaRequestParameters { source, format: MediaFormat::File };
                        self.client
                            .media()
                            .get_media_content(&full, true)
                            .await
                            .map_err(|_| thumb_err)
                            .context("downloading the file")?
                    }
                    Err(e) => return Err(e).context("downloading the file"),
                };
                if !is_thumbnail {
                    // Kept too if a kept message wants it (one download serves both).
                    self.kept.save_downloaded(&kept_source, &bytes);
                }
                bytes
            }
        };
        let sniffed = media::sniff_image(&bytes);
        let mime = if is_thumbnail || sniffed != media::UNKNOWN {
            sniffed.to_owned()
        } else {
            mime.unwrap_or_else(|| media::UNKNOWN.to_owned())
        };
        Ok((bytes, mime))
    }

    pub fn media_registry(&self) -> &MediaRegistry {
        &self.media
    }

    /// Whether the user's power level lets `@room` notify the open chat.
    async fn can_mention_room(&self, timeline: &Timeline) -> bool {
        let room = timeline.room();
        room.power_levels().await.is_ok_and(|l| l.user_can_trigger_room_notification(room.own_user_id()))
    }

    pub(super) fn features(&self, timeline: &Timeline) -> Option<ChatFeatures> {
        self.data.room_features.get().get(timeline.room().room_id().as_str()).cloned()
    }
}

/// Each room's timeline diffs, tagged with the room's place in the open chat (0: the opened room).
type TimelineStream = std::pin::Pin<Box<dyn futures_util::Stream<Item = (usize, Vec<eyeball_im::VectorDiff<Arc<matrix_sdk_ui::timeline::TimelineItem>>>)> + Send>>;

/// A focused timeline of `room` around `event_id`.
async fn focused_timeline(room: &matrix_sdk::Room, event_id: &str) -> Result<Timeline> {
    let target = OwnedEventId::try_from(event_id).context("bad event id")?;
    room.timeline_builder()
        .with_focus(TimelineFocus::Event {
            target,
            num_context_events: FOCUS_CONTEXT_EVENTS,
            thread_mode: TimelineEventFocusThreadMode::Automatic { hide_threaded_events: false },
        })
        .build()
        .await
        .map_err(|e| {
            debug!("No focused timeline at {event_id} in {}: {e}", room.room_id());
            anyhow!("That message couldn't be found. It may have been deleted.")
        })
}

#[allow(clippy::too_many_arguments)]
async fn run_timeline(
    mut view: TimelineView,
    mut wanted: Wanted,
    mut stream: futures_util::stream::SelectAll<TimelineStream>,
    timelines: Vec<Arc<Timeline>>,
    rooms: Vec<matrix_sdk::Room>,
    send_via: merged::SharedSendVia,
    rebuild_rows: tokio::sync::mpsc::UnboundedSender<Vec<matrix_sdk::ruma::OwnedRoomId>>,
    sink: Sink,
    room_id: String,
    generation: u64,
) {
    let (profiles_tx, mut profiles_rx) = tokio::sync::mpsc::unbounded_channel();
    let mut kept_changes = view.kept_changes();
    let mut ad_changes = crate::omnia::reported_ads::AdFilter::changes();
    let mut visibility_changes = crate::omnia::message_visibility::changes();
    // Each room's Telegram extras (only a Telegram room has any).
    let telegram: Vec<(String, super::telegram::Watcher)> = rooms
        .iter()
        .map(|r| (r.room_id().to_string(), super::telegram::Watcher::new(r, sink.clone(), r.room_id().to_string(), generation)))
        .collect();
    let merged = rooms.len() > 1;
    loop {
        // Async work the last build asked for: names of readers and reactors, messages replied to.
        let found = std::mem::take(&mut wanted);
        if !found.profiles.is_empty() {
            let (rooms, tx) = (rooms.clone(), profiles_tx.clone());
            tokio::spawn(async move {
                let _ = tx.send(timeline::look_up_in(&rooms, found.profiles).await);
            });
        }
        for event_id in found.replies {
            let timelines = timelines.clone();
            tokio::spawn(async move {
                // A reply's original is in the reply's room, which only a merged chat has to look for.
                for timeline in &timelines {
                    match timeline.fetch_details_for_event(&event_id).await {
                        Ok(()) => return,
                        Err(e) => debug!("No details for the reply to {event_id}: {e}"),
                    }
                }
            });
        }
        tokio::select! {
            diffs = stream.next() => {
                let Some((n, diffs)) = diffs else { break };
                let items = if n == 0 { &mut view.items } else { &mut view.others[n - 1].items };
                for d in diffs {
                    d.apply(items);
                }
            }
            Some(people) = profiles_rx.recv() => {
                let any_avatar = people.iter().any(|(_, _, avatar)| avatar.is_some());
                for (user, name, avatar) in people {
                    view.profiles.insert(user, name, avatar);
                }
                // Fetched member profiles are now in the SDK's store: rebuild the chat list row in case a bridged DM
                // was missing its partner's picture.
                if any_avatar {
                    let _ = rebuild_rows.send(rooms.iter().map(|r| r.room_id().to_owned()).collect());
                }
            }
            // The server's copy of a deleted message arrived.
            Ok(()) = kept_changes.changed() => view.forget_deleted(),
            // The ad settings changed: arranged again below, hiding or showing ads.
            Ok(()) = ad_changes.changed() => {}
            // "Show deleted and hidden messages" was turned on or off.
            Ok(()) = visibility_changes.changed() => {}
        }
        let entries = view.build(&mut wanted);
        let diffs = diff::keyed(&view.entries, &entries, |e| e.id().to_owned());
        for (telegram_room, watcher) in &telegram {
            if merged {
                let own: Vec<TimelineEntry> = entries
                    .iter()
                    .filter(|e| matches!(e, TimelineEntry::Event(ev) if ev.room_id.as_deref() == Some(telegram_room.as_str())))
                    .cloned()
                    .collect();
                watcher.seen(&own);
            } else {
                watcher.seen(&entries);
            }
        }
        view.entries = entries;
        if merged {
            send_via.lock().unwrap_or_else(|e| e.into_inner()).set_latest(view.latest_message_room.clone(), view.latest_incoming_room.clone(), &sink);
        }
        if !diffs.is_empty() {
            sink(CoreEvent::Timeline { room_id: room_id.clone(), generation, diffs });
        }
    }
}

fn copy_text(content: &TimelineItemContent) -> String {
    content.as_message().map(|m| copy_text_of(m.msgtype())).unwrap_or_default()
}

fn copy_text_of(msgtype: &MessageType) -> String {
    match msgtype {
        MessageType::Text(t) => t.body.clone(),
        MessageType::Emote(t) => t.body.clone(),
        MessageType::Notice(t) => t.body.clone(),
        MessageType::Image(i) => i.caption().unwrap_or_default().to_owned(),
        MessageType::Video(i) => i.caption().unwrap_or_default().to_owned(),
        MessageType::File(i) => i.caption().unwrap_or_default().to_owned(),
        MessageType::Location(l) => l.geo_uri.clone(),
        _ => String::new(),
    }
}

fn poll_ended(content: &TimelineItemContent) -> bool {
    content.as_poll().is_some_and(|p| p.results().end_time.is_some())
}

/// A file's MIME type, from its name, else its first bytes.
pub(super) fn mime_of(filename: &str, bytes: &[u8]) -> mime::Mime {
    let ext = filename.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let by_ext = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "heic" => "image/heic",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "wav" => "audio/wav",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "txt" => "text/plain",
        _ => "",
    };
    let found = if by_ext.is_empty() { media::sniff_image(bytes) } else { by_ext };
    found.parse().unwrap_or(mime::APPLICATION_OCTET_STREAM)
}

/// The message type a file is sent as (what `room_features` limits).
fn msg_type_of(mime: &mime::Mime) -> &'static str {
    match mime.type_() {
        mime::IMAGE => "m.image",
        mime::VIDEO => "m.video",
        mime::AUDIO => "m.audio",
        _ => "m.file",
    }
}

pub fn human_size(bytes: i64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= MB * 1024.0 {
        format!("{:.1} GB", b / MB / 1024.0)
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else {
        format!("{:.0} KB", (b / 1024.0).max(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_typed_by_name_then_bytes() {
        assert_eq!(mime_of("a.JPG", b""), "image/jpeg");
        assert_eq!(mime_of("clip.mov", b""), "video/quicktime");
        assert_eq!(mime_of("pasted", b"\x89PNG...."), "image/png");
        assert_eq!(mime_of("notes.xyz", b"hello"), mime::APPLICATION_OCTET_STREAM);
        assert_eq!(msg_type_of(&mime_of("a.mp4", b"")), "m.video");
        assert_eq!(msg_type_of(&mime_of("a.pdf", b"")), "m.file");
    }

    #[test]
    fn sizes_read_like_people_write_them() {
        assert_eq!(human_size(500), "1 KB");
        assert_eq!(human_size(2048), "2 KB");
        assert_eq!(human_size(16 * 1024 * 1024), "16 MB");
        assert_eq!(human_size(2 * 1024 * 1024 * 1024), "2.0 GB");
    }
}
