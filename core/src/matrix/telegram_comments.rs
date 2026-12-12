//! A Telegram channel post's comments read and written directly in the bridged discussion group's Matrix room: the
//! group's room has an automatic copy of the post, and the comments are replies (or thread responses) to it. Used
//! whenever the group is bridged, the user has joined it and the copy is found; otherwise the comments come from the
//! server's `telegram-reactions` service as before (`telegram.rs`). Port of omnia-android's
//! `OmniaMatrixDiscussionSession`; the pure parts (finding the copy, collecting the replies) are in
//! `omnia/telegram_matrix_comments.rs`.
//!
//! One post's comments are open at a time ([`Omnia::open_telegram_comments`]): the group's timeline is watched, and each
//! change in the comments arrives as [`CoreEvent::TelegramComments`] until [`Omnia::close_telegram_comments`] (or
//! another post's comments, or signing out).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use eyeball_im::Vector;
use futures_util::{Stream, StreamExt};
use matrix_sdk::RoomState;
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::message::{FormattedBody, MessageType, TextMessageEventContent};
use matrix_sdk::ruma::{OwnedEventId, RoomId};
use matrix_sdk_ui::timeline::{
    AttachmentConfig, AttachmentSource, EventTimelineItem, MsgLikeKind, RoomExt, Timeline, TimelineItem,
};
use tokio::task::JoinHandle;
use tracing::{debug, info};

use super::composer::{self, ComposerMentions};
use super::media::MediaRegistry;
use super::room_list::sender_name;
use super::telegram::{fetch, refresh_extras};
use super::{Omnia, PAGINATION_EVENTS, facts};
use crate::events::{CoreEvent, Sink};
use crate::omnia::telegram_extras::{self as extras, Comments, MessageExtras};
use crate::omnia::telegram_matrix_comments::{
    self as matrix_comments, CommentMedia, GroupEvent, GroupMedia, GroupMessage, GroupReaction, MatrixCommentsSnapshot, MediaKind,
};

/// Pages of the group's history to load looking for the post's copy.
const MAX_GROUP_PAGES: usize = 8;
/// The longest the group's room may take to give up its copy of the post, before the server's comments are used.
const OPEN_BUDGET: Duration = Duration::from_secs(20);
const PAGE_BUDGET: Duration = Duration::from_secs(10);
const LOOK_UP_BUDGET: Duration = Duration::from_secs(8);
/// Changes arriving together (a page of history, a burst of replies) are shown as one.
const SETTLE: Duration = Duration::from_millis(100);
/// A comment's picture is asked for at this size.
const PICTURE_SIZE: u32 = 800;

/// The comments of one post, as last collected: what's needed to answer, react to and show them.
#[derive(Default)]
struct Shared {
    events: HashMap<i64, String>,
    /// Each comment's registered media keys (see [`MediaRegistry`]).
    media: HashMap<i64, KeptMedia>,
    chosen: HashMap<i64, Vec<String>>,
}

struct KeptMedia {
    thumbnail: Option<String>,
    file: Option<String>,
    mime: Option<String>,
}

/// An open bridged discussion group: its timeline, watched while a post's comments are shown.
pub(super) struct CommentsSession {
    channel_room: String,
    channel_event: String,
    root: String,
    timeline: Arc<Timeline>,
    shared: Arc<std::sync::Mutex<Shared>>,
    task: JoinHandle<()>,
}

impl Drop for CommentsSession {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl CommentsSession {
    fn shared(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The event a new comment goes to: the comment it answers, else the post's copy.
    fn target(&self, reply_to: Option<i64>) -> Result<OwnedEventId> {
        let id = reply_to.and_then(|c| self.shared().events.get(&c).cloned()).unwrap_or_else(|| self.root.clone());
        OwnedEventId::try_from(id).context("bad event id")
    }

    pub(super) fn matches(&self, room_id: &str, event_id: &str) -> bool {
        self.channel_room == room_id && self.channel_event == event_id
    }

    pub(super) fn thumbnail_key(&self, comment: i64) -> Option<String> {
        self.shared().media.get(&comment)?.thumbnail.clone()
    }

    /// A comment's file key and type.
    pub(super) fn file_key(&self, comment: i64) -> Option<(String, Option<String>)> {
        let shared = self.shared();
        let media = shared.media.get(&comment)?;
        Some((media.file.clone()?, media.mime.clone()))
    }
}

/// A timeline event as the pure comment logic reads it.
fn group_event_of(ev: &EventTimelineItem) -> GroupEvent<MediaSource> {
    let msg_like = ev.content().as_msglike();
    let message = msg_like.and_then(|m| match &m.kind {
        MsgLikeKind::Message(msg) => Some(message_of(msg.msgtype())),
        MsgLikeKind::Sticker(s) => {
            use matrix_sdk::ruma::events::sticker::StickerMediaSource;
            let c = s.content();
            let source = match &c.source {
                StickerMediaSource::Plain(mxc) => Some(MediaSource::Plain(mxc.clone())),
                StickerMediaSource::Encrypted(file) => Some(MediaSource::Encrypted(file.clone())),
                _ => None,
            };
            Some(GroupMessage {
                text: c.body.clone(),
                html: None,
                media: Some(GroupMedia {
                    kind: MediaKind::Sticker,
                    source,
                    thumbnail: c.info.thumbnail_source.clone(),
                    mime: c.info.mimetype.clone(),
                    size: c.info.size.map(u64::from),
                    file_name: None,
                    duration: None,
                }),
            })
        }
        _ => None,
    });
    let reactions = msg_like
        .map(|m| {
            m.reactions
                .iter()
                .map(|(key, by_sender)| GroupReaction { key: key.clone(), senders: by_sender.keys().map(|u| u.to_string()).collect() })
                .collect()
        })
        .unwrap_or_default();
    let avatar = match ev.sender_profile() {
        matrix_sdk_ui::timeline::TimelineDetails::Ready(p) => p.avatar_url.as_ref().map(|u| u.to_string()),
        _ => None,
    };
    GroupEvent {
        event_id: ev.event_id().map(|e| e.to_string()),
        sender: ev.sender().to_string(),
        sender_name: sender_name(ev.sender(), ev.sender_profile()),
        sender_avatar: avatar,
        timestamp: i64::try_from(u64::from(ev.timestamp().0)).unwrap_or(0),
        facts: facts::content(ev.content()),
        message,
        in_reply_to: msg_like.and_then(|m| m.in_reply_to.as_ref()).map(|r| r.event_id.to_string()),
        thread_root: msg_like.and_then(|m| m.thread_root.as_ref()).map(|r| r.to_string()),
        reactions,
    }
}

fn html_of(formatted: Option<&FormattedBody>) -> Option<String> {
    formatted.map(|f| f.body.clone())
}

fn message_of(msgtype: &MessageType) -> GroupMessage<MediaSource> {
    let secs = |d: Option<Duration>| d.and_then(|d| u32::try_from(d.as_secs()).ok());
    match msgtype {
        MessageType::Text(t) => GroupMessage { text: t.body.clone(), html: html_of(t.formatted.as_ref()), media: None },
        MessageType::Emote(t) => GroupMessage { text: t.body.clone(), html: html_of(t.formatted.as_ref()), media: None },
        MessageType::Notice(t) => GroupMessage { text: t.body.clone(), html: html_of(t.formatted.as_ref()), media: None },
        MessageType::Image(i) => {
            let info = i.info.as_deref();
            GroupMessage {
                text: i.caption().unwrap_or_default().to_owned(),
                html: i.caption().and(html_of(i.formatted.as_ref())),
                media: Some(GroupMedia {
                    kind: MediaKind::Photo,
                    source: Some(i.source.clone()),
                    thumbnail: info.and_then(|i| i.thumbnail_source.clone()),
                    mime: info.and_then(|i| i.mimetype.clone()),
                    size: info.and_then(|i| i.size).map(u64::from),
                    file_name: Some(i.filename().to_owned()),
                    duration: None,
                }),
            }
        }
        MessageType::Video(v) => {
            let info = v.info.as_deref();
            GroupMessage {
                text: v.caption().unwrap_or_default().to_owned(),
                html: v.caption().and(html_of(v.formatted.as_ref())),
                media: Some(GroupMedia {
                    kind: MediaKind::Video,
                    source: Some(v.source.clone()),
                    thumbnail: info.and_then(|i| i.thumbnail_source.clone()),
                    mime: info.and_then(|i| i.mimetype.clone()),
                    size: info.and_then(|i| i.size).map(u64::from),
                    file_name: Some(v.filename().to_owned()),
                    duration: secs(info.and_then(|i| i.duration)),
                }),
            }
        }
        MessageType::Audio(a) => {
            let info = a.info.as_deref();
            GroupMessage {
                text: a.caption().unwrap_or_default().to_owned(),
                html: a.caption().and(html_of(a.formatted.as_ref())),
                media: Some(GroupMedia {
                    kind: MediaKind::Voice,
                    source: Some(a.source.clone()),
                    thumbnail: None,
                    mime: info.and_then(|i| i.mimetype.clone()),
                    size: info.and_then(|i| i.size).map(u64::from),
                    file_name: Some(a.filename().to_owned()),
                    duration: secs(a.audio.as_ref().map(|d| d.duration).or_else(|| info.and_then(|i| i.duration))),
                }),
            }
        }
        MessageType::File(f) => {
            let info = f.info.as_deref();
            GroupMessage {
                text: f.caption().unwrap_or_default().to_owned(),
                html: f.caption().and(html_of(f.formatted.as_ref())),
                media: Some(GroupMedia {
                    kind: MediaKind::File,
                    source: Some(f.source.clone()),
                    thumbnail: None,
                    mime: info.and_then(|i| i.mimetype.clone()),
                    size: info.and_then(|i| i.size).map(u64::from),
                    file_name: Some(f.filename().to_owned()),
                    duration: None,
                }),
            }
        }
        other => GroupMessage { text: other.body().to_owned(), html: None, media: None },
    }
}

fn events_of(items: &Vector<Arc<TimelineItem>>) -> Vec<GroupEvent<MediaSource>> {
    items.iter().filter_map(|i| i.as_event()).map(group_event_of).collect()
}

/// The timeline's comments of the post whose copy is `root`, with their media registered for the `omnia-media`
/// protocol (so encrypted files can be decrypted) and `shared` brought up to date.
fn collect(items: &Vector<Arc<TimelineItem>>, root: &str, me: &str, link: Option<&str>, registry: &MediaRegistry, shared: &std::sync::Mutex<Shared>) -> Comments {
    let MatrixCommentsSnapshot { comments, event_by_id, media_by_id } =
        matrix_comments::collect_matrix_comments(&events_of(items), root, me, link);
    let media = media_by_id
        .into_iter()
        .map(|(id, m): (i64, CommentMedia<MediaSource>)| {
            let key = |source: &MediaSource| registry.register(source, m.mime.clone(), None).key;
            (id, KeptMedia { thumbnail: m.thumbnail.as_ref().map(key), file: m.file.as_ref().map(key), mime: m.mime.clone() })
        })
        .collect();
    let chosen = comments.comments.iter().map(|c| (c.id, c.chosen.clone())).collect();
    *shared.lock().unwrap_or_else(|e| e.into_inner()) = Shared { events: event_by_id, media, chosen };
    comments
}

/// Tells the UI whenever the watched group's timeline changes the post's comments.
#[allow(clippy::too_many_arguments)]
async fn run_live(
    stream: impl Stream<Item = Vec<eyeball_im::VectorDiff<Arc<TimelineItem>>>> + Send + 'static,
    timeline: Arc<Timeline>,
    shared: Arc<std::sync::Mutex<Shared>>,
    registry: Arc<MediaRegistry>,
    sink: Sink,
    channel_room: String,
    channel_event: String,
    root: String,
    me: String,
    link: Option<String>,
    mut last: Comments,
) {
    futures_util::pin_mut!(stream);
    while stream.next().await.is_some() {
        // A burst of changes is shown once.
        tokio::time::sleep(SETTLE).await;
        while futures_util::FutureExt::now_or_never(stream.next()).is_some_and(|n| n.is_some()) {}
        let comments = collect(&timeline.items().await, &root, &me, link.as_deref(), &registry, &shared);
        if comments != last {
            last = comments.clone();
            sink(CoreEvent::TelegramComments { room_id: channel_room.clone(), event_id: channel_event.clone(), comments });
        }
    }
}

impl Omnia {
    /// The open comments session, if it's for the post `event_id` of `room_id`.
    pub(super) fn matrix_comments_for(&self, room_id: &str, event_id: &str) -> Option<Arc<CommentsSession>> {
        self.comments.lock().unwrap_or_else(|e| e.into_inner()).clone().filter(|s| s.matches(room_id, event_id))
    }

    /// Opens a channel post's comments. When the post's discussion group is bridged, joined here and has the post's
    /// copy, they are read from its Matrix room: `live` is set and every change arrives as
    /// [`CoreEvent::TelegramComments`] until [`Omnia::close_telegram_comments`]. Otherwise it's
    /// [`Omnia::telegram_comments`]'s answer (the UI asks again every 15 s). Posting, files and reactions
    /// ([`Omnia::send_telegram_comment`]...) go the same way the comments came.
    pub async fn open_telegram_comments(&self, room_id: &str, event_id: &str) -> Result<Comments> {
        let seq = self.comments_seq.fetch_add(1, Ordering::SeqCst) + 1;
        *self.comments.lock().unwrap_or_else(|e| e.into_inner()) = None;
        match self.open_matrix_comments(seq, room_id, event_id).await {
            Ok(Some(comments)) => return Ok(comments),
            Ok(None) => {}
            Err(e) => debug!("No comments from a bridged discussion group for {event_id}: {e:#}"),
        }
        self.telegram_comments(room_id, event_id).await
    }

    /// Stops watching the open post's comments (the pane closed, or showed another post).
    pub fn close_telegram_comments(&self) {
        self.comments_seq.fetch_add(1, Ordering::SeqCst);
        *self.comments.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    /// The post's comments from its bridged discussion group, and the session that keeps them current; `None` when the
    /// group isn't bridged or joined, the post's copy isn't found in it, or Telegram has comments the bridge hasn't
    /// brought over (the server's are used then).
    async fn open_matrix_comments(&self, seq: u64, room_id: &str, event_id: &str) -> Result<Option<Comments>> {
        let api = self.server_api()?;
        // What the server knows about the post (its copy in the group, how many comments it has, its link) and about
        // the channel's linked chat, asked together.
        let ask = async {
            tokio::time::timeout(LOOK_UP_BUDGET, fetch(&api, room_id, &[event_id.to_owned()])).await.ok().and_then(Result::ok)
        };
        let (post, linked) = tokio::join!(ask, self.telegram_linked_chat(room_id));
        let post_extras: Option<MessageExtras> = post.and_then(|(_, mut messages)| messages.remove(event_id));
        let discussion = post_extras.as_ref().and_then(|e| e.discussion_post.clone());
        let group_id = discussion
            .as_ref()
            .and_then(|d| d.room.clone())
            .or_else(|| linked.and_then(|l| l.is_group.then_some(l.room).flatten()));
        let Some(group_id) = group_id else { return Ok(None) };
        let group_room_id = RoomId::parse(&group_id).context("bad room id")?;
        let Some(group) = self.client.get_room(&group_room_id).filter(|r| r.state() == RoomState::Joined) else { return Ok(None) };

        let (post_timestamp, post_text) = self.post_facts(room_id, event_id).await;
        let timeline = Arc::new(group.timeline_builder().build().await.context("opening the discussion group")?);
        // Watched from here, so nothing the history brings in is missed.
        let (_, stream) = timeline.subscribe().await;
        let explicit = discussion.as_ref().and_then(|d| d.event_id.clone());
        let found = find_post_copy(&api, &group_id, &timeline, event_id, post_timestamp, post_text.as_deref(), explicit.as_deref()).await;
        let Some((root, items)) = found else {
            info!("The post {event_id} isn't in its bridged discussion group {group_id}; using the server's comments");
            return Ok(None);
        };

        let me = self.user_id();
        let link = post_extras.as_ref().and_then(|e| e.link.clone());
        let shared = Arc::new(std::sync::Mutex::new(Shared::default()));
        let comments = collect(&items, &root, &me, link.as_deref(), &self.media, &shared);
        // Telegram counts comments the bridge hasn't brought over: the server has those.
        if post_extras.as_ref().and_then(|e| e.comments).is_some_and(|n| n > 0) && comments.comments.is_empty() {
            return Ok(None);
        }

        let task = tokio::spawn(run_live(
            stream,
            timeline.clone(),
            shared.clone(),
            self.media.clone(),
            self.sink.clone(),
            room_id.to_owned(),
            event_id.to_owned(),
            root.clone(),
            me,
            link.clone(),
            comments.clone(),
        ));
        let session = Arc::new(CommentsSession {
            channel_room: room_id.to_owned(),
            channel_event: event_id.to_owned(),
            root,
            timeline,
            shared,
            task,
        });
        // Another post was opened (or this one closed) while this was loading: drop it.
        let mut open = self.comments.lock().unwrap_or_else(|e| e.into_inner());
        if self.comments_seq.load(Ordering::SeqCst) != seq {
            bail!("another post's comments were opened");
        }
        *open = Some(session);
        Ok(Some(comments))
    }

    /// The channel post's time (ms) and text, for finding its copy: from the open chat's timelines, else the event
    /// itself.
    async fn post_facts(&self, room_id: &str, event_id: &str) -> (Option<i64>, Option<String>) {
        let Ok(target) = OwnedEventId::try_from(event_id) else { return (None, None) };
        let timelines = {
            let open = self.open.lock().await;
            open.as_ref()
                .map(|o| std::iter::once(o.timeline.clone()).chain(o.others.iter().map(|m| m.timeline.clone())).collect::<Vec<_>>())
                .unwrap_or_default()
        };
        for timeline in timelines.iter().filter(|t| t.room().room_id().as_str() == room_id) {
            if let Some(item) = timeline.item_by_event_id(&target).await {
                let ev = group_event_of(&item);
                return (Some(ev.timestamp), ev.message.map(|m| m.text));
            }
        }
        let Ok(room) = self.room(room_id) else { return (None, None) };
        let Ok(event) = room.load_or_fetch_event(&target, None).await else { return (None, None) };
        let timestamp = event.raw().get_field::<u64>("origin_server_ts").ok().flatten().and_then(|t| i64::try_from(t).ok());
        let text = event
            .raw()
            .get_field::<serde_json::Value>("content")
            .ok()
            .flatten()
            .and_then(|c| c.get("body").and_then(|b| b.as_str()).map(str::to_owned));
        (timestamp, text)
    }

    pub(super) async fn send_matrix_comment(&self, session: &CommentsSession, text: &str, reply_to: Option<i64>) -> Result<()> {
        let target = session.target(reply_to)?;
        let content = composer::text_content(text.trim(), &ComposerMentions::default(), false);
        session.timeline.send_reply(content, target).await.context("sending the comment")?;
        self.refresh_post_soon(session);
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) async fn send_matrix_comment_file(
        &self,
        session: &CommentsSession,
        bytes: Vec<u8>,
        filename: &str,
        mime: Option<&str>,
        caption: Option<&str>,
        reply_to: Option<i64>,
    ) -> Result<()> {
        let target = session.target(reply_to)?;
        let given = mime.and_then(|m| m.parse::<mime::Mime>().ok()).filter(|m| *m != mime::APPLICATION_OCTET_STREAM);
        let mime = given.unwrap_or_else(|| super::chat::mime_of(filename, &bytes));
        let config = AttachmentConfig {
            in_reply_to: Some(target),
            caption: caption.map(|c| TextMessageEventContent::markdown(c.to_owned())),
            ..Default::default()
        };
        session
            .timeline
            .send_attachment(AttachmentSource::Data { bytes, filename: filename.to_owned() }, mime, config)
            .await
            .context("sending the file")?;
        self.refresh_post_soon(session);
        Ok(())
    }

    /// Sets (or with `None` takes back) the user's reaction to a comment: one at a time, like Telegram.
    pub(super) async fn react_in_matrix(&self, session: &CommentsSession, comment: i64, emoji: Option<&str>) -> Result<()> {
        let (target, chosen) = {
            let shared = session.shared();
            (shared.events.get(&comment).cloned(), shared.chosen.get(&comment).cloned().unwrap_or_default())
        };
        let target = OwnedEventId::try_from(target.ok_or_else(|| anyhow!("That comment is gone"))?).context("bad event id")?;
        let item = session.timeline.item_by_event_id(&target).await.ok_or_else(|| anyhow!("That comment is gone"))?;
        let id = item.identifier();
        for old in chosen.iter().filter(|c| Some(c.as_str()) != emoji) {
            session.timeline.toggle_reaction(&id, old).await.context("reacting")?;
        }
        if let Some(emoji) = emoji
            && !chosen.iter().any(|c| c == emoji)
        {
            session.timeline.toggle_reaction(&id, emoji).await.context("reacting")?;
        }
        Ok(())
    }

    /// The post's count and commenters change when a comment is posted: looked up again once Telegram has it.
    fn refresh_post_soon(&self, session: &CommentsSession) {
        let Ok(api) = self.server_api() else { return };
        let (sink, room, event) = (self.sink.clone(), session.channel_room.clone(), session.channel_event.clone());
        let generation = self.generation.load(Ordering::Relaxed);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs(3)).await;
            refresh_extras(api, sink, room, generation, event);
        });
    }

    /// A comment's picture from the bridged group, or `None` when it has none or it can't be loaded.
    pub(super) async fn matrix_comment_picture(&self, session: &CommentsSession, comment: i64) -> Option<(Vec<u8>, String)> {
        let key = session.thumbnail_key(comment)?;
        self.media(&key, Some(PICTURE_SIZE)).await.map_err(|e| debug!("No comment picture: {e:#}")).ok()
    }

    /// A comment's file (voice message, video, document) from the bridged group, and its type.
    pub(super) async fn matrix_comment_file(&self, session: &CommentsSession, comment: i64) -> Result<(Vec<u8>, String)> {
        let (key, mime) = session.file_key(comment).ok_or_else(|| anyhow!("That comment has no file"))?;
        let (bytes, found) = self.media(&key, None).await?;
        let mime = mime.filter(|m| !m.trim().is_empty()).unwrap_or(found);
        Ok((bytes, mime))
    }
}

/// Looks for the post's copy in the group's timeline, loading older messages (a few pages, within a time budget) until
/// it's found. Returns its event id and the timeline's items then.
async fn find_post_copy(
    api: &crate::server::ServerApi,
    group_id: &str,
    timeline: &Timeline,
    channel_event: &str,
    post_timestamp: Option<i64>,
    post_text: Option<&str>,
    explicit: Option<&str>,
) -> Option<(String, Vector<Arc<TimelineItem>>)> {
    let deadline = tokio::time::Instant::now() + OPEN_BUDGET;
    let mut known: HashMap<String, MessageExtras> = HashMap::new();
    let mut asked: HashSet<String> = HashSet::new();
    let mut at_start = false;
    for page in 0..=MAX_GROUP_PAGES {
        let items = timeline.items().await;
        let events = events_of(&items);
        let find = |known: &HashMap<String, MessageExtras>| {
            matrix_comments::find_discussion_post_event_id(&events, channel_event, post_timestamp, post_text, known, explicit)
        };
        let mut found = find(&known);
        if found.is_none() {
            // The server knows which messages are posts' copies; asked about the newest it hasn't been asked about.
            let ids: Vec<String> = events
                .iter()
                .rev()
                .filter_map(|e| e.event_id.clone())
                .filter(|id| !asked.contains(id))
                .take(extras::MAX_EVENTS)
                .collect();
            if !ids.is_empty() {
                asked.extend(ids.iter().cloned());
                if let Ok(Ok((true, messages))) = tokio::time::timeout(LOOK_UP_BUDGET, fetch(api, group_id, &ids)).await {
                    known.extend(messages);
                    found = find(&known);
                }
            }
        }
        if let Some(root) = found {
            return Some((root, items));
        }
        if page == MAX_GROUP_PAGES || at_start || super::timeline::is_at_start(&items) || tokio::time::Instant::now() >= deadline {
            return None;
        }
        // Older than the post's copy can be: no use going further back.
        let oldest = items.iter().filter_map(|i| i.as_event()).map(|e| i64::try_from(u64::from(e.timestamp().0)).unwrap_or(0)).min();
        if let (Some(post), Some(oldest)) = (post_timestamp, oldest)
            && oldest < post - matrix_comments::SEARCH_BACK_MS
        {
            return None;
        }
        match tokio::time::timeout(PAGE_BUDGET, timeline.paginate_backwards(PAGINATION_EVENTS)).await {
            Ok(Ok(reached_start)) => at_start = reached_start,
            _ => return None,
        }
    }
    None
}
