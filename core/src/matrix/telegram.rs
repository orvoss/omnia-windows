//! Telegram extras, top messages and WhatsApp links: calls to omnia-server's `telegram-reactions` service
//! (`<homeserver>/_omnia/telegram-reactions/...`) and the room facts the UI can't see. The parsing is in
//! `omnia/telegram_extras.rs`.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::ruma::{OwnedEventId, RoomId};
use matrix_sdk::{Room, RoomState};
use serde::Serialize;
use serde_json::{Value, json};
use tracing::debug;

use super::timeline::TimelineEntry;
use super::{Omnia, PAGINATION_EVENTS};
use crate::events::{CoreEvent, Sink};
use crate::omnia::telegram_extras::{self as extras, Asked, ByteCache, LinkedChat, MessageExtras, PressAnswer, Top};
use crate::server::{HttpStatus, ServerApi, segment};

/// Rooms the server said aren't Telegram chats: not asked about again this run, even after reopening them.
fn not_telegram_rooms() -> &'static Mutex<HashSet<String>> {
    static ROOMS: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    ROOMS.get_or_init(Default::default)
}

/// Small pictures asked for again as rows scroll back into view (comment photos, profile pictures), and the keys the
/// server had none for.
struct Pictures {
    cache: ByteCache<Arc<Vec<u8>>>,
    none: HashSet<String>,
}

fn pictures() -> &'static Mutex<Pictures> {
    static PICTURES: OnceLock<Mutex<Pictures>> = OnceLock::new();
    PICTURES.get_or_init(|| Mutex::new(Pictures { cache: ByteCache::new(extras::PICTURES_CACHE_BYTES), none: HashSet::new() }))
}

/// A comment's file kept for a while: a player asks for it in several parts.
type KeptFile = (Arc<Vec<u8>>, String);

fn files() -> &'static Mutex<ByteCache<KeptFile>> {
    static FILES: OnceLock<Mutex<ByteCache<KeptFile>>> = OnceLock::new();
    FILES.get_or_init(|| Mutex::new(ByteCache::new(extras::FILES_CACHE_BYTES)))
}

/// One comment file download at a time, so a player's parallel requests for the same file download it once.
fn file_downloads() -> &'static tokio::sync::Mutex<()> {
    static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(Default::default)
}

/// Linked chats by room: when they were asked for, and what the server said (none for a chat without one).
type LinkedChats = Mutex<HashMap<String, (u64, Option<LinkedChat>)>>;

fn linked_chats() -> &'static LinkedChats {
    static LINKED: OnceLock<LinkedChats> = OnceLock::new();
    LINKED.get_or_init(Default::default)
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Asks the server what the bridge dropped from the open chat's loaded messages, and tells the UI. The timeline task
/// calls [`Watcher::seen`] after each build; it asks only about events it hasn't (or not for five minutes).
pub struct Watcher {
    api: Option<ServerApi>,
    sink: Sink,
    room_id: String,
    generation: u64,
    asked: Arc<Mutex<Asked>>,
    /// One look-up at a time, so a long chat's history doesn't send a burst of requests.
    requests: Arc<tokio::sync::Mutex<()>>,
}

impl Watcher {
    pub fn new(room: &Room, sink: Sink, room_id: String, generation: u64) -> Self {
        let known = not_telegram_rooms().lock().unwrap_or_else(|e| e.into_inner()).contains(&room_id);
        Watcher {
            api: ServerApi::new(&room.client()).ok(),
            sink,
            room_id,
            generation,
            asked: Arc::new(Mutex::new(Asked::new(known))),
            requests: Arc::default(),
        }
    }

    /// The timeline was rebuilt as `entries`: look up whatever hasn't been.
    pub fn seen(&self, entries: &[TimelineEntry]) {
        let Some(api) = &self.api else { return };
        let batches = {
            let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
            if asked.is_not_telegram() {
                return;
            }
            let ids = entries.iter().filter_map(|e| match e {
                TimelineEntry::Event(e) if !e.own || e.send_state.is_none() => e.event_id.as_deref(),
                _ => None,
            });
            asked.wanted(ids, now_ms())
        };
        for batch in batches {
            let (api, sink, asked, requests) = (api.clone(), self.sink.clone(), self.asked.clone(), self.requests.clone());
            let (room_id, generation) = (self.room_id.clone(), self.generation);
            tokio::spawn(async move {
                let _one_at_a_time = requests.lock().await;
                if asked.lock().unwrap_or_else(|e| e.into_inner()).is_not_telegram() {
                    return;
                }
                match fetch(&api, &room_id, &batch).await {
                    Ok((telegram, messages)) => {
                        if !telegram {
                            asked.lock().unwrap_or_else(|e| e.into_inner()).set_not_telegram();
                            not_telegram_rooms().lock().unwrap_or_else(|e| e.into_inner()).insert(room_id);
                        } else if !messages.is_empty() {
                            sink(CoreEvent::TelegramExtras { room_id, generation, messages });
                        }
                    }
                    Err(e) => {
                        debug!("No Telegram buttons or albums for {room_id}: {e:#}");
                        asked.lock().unwrap_or_else(|e| e.into_inner()).failed(&batch, now_ms());
                    }
                }
            });
        }
    }
}

/// `/extras` for `event_ids`: whether the room is a Telegram chat, and what was found.
pub(super) async fn fetch(api: &ServerApi, room_id: &str, event_ids: &[String]) -> Result<(bool, HashMap<String, MessageExtras>)> {
    let answer: Value = tokio::time::timeout(
        Duration::from_secs(60),
        api.post_json("telegram-reactions/extras", &json!({"room": room_id, "event_ids": event_ids})),
    )
    .await
    .map_err(|_| anyhow!("Telegram took too long"))??;
    let telegram = answer.get("telegram").and_then(Value::as_bool) != Some(false);
    Ok((telegram, extras::parse_messages(&answer)))
}

/// POSTs `body` as JSON to a service path and reads the answer's bytes: `None` for a 404 (no picture).
async fn post_for_bytes(api: &ServerApi, path: &str, body: &Value, timeout: Duration) -> Result<Option<Vec<u8>>> {
    let (status, bytes, _) = post_raw(api, path, body, timeout).await?;
    match status {
        404 => Ok(None),
        200..=299 => Ok(Some(bytes)),
        code => bail!(HttpStatus(code, String::new())),
    }
}

/// POSTs `body` as JSON and reads whatever comes back: its status, bytes and content type.
async fn post_raw(api: &ServerApi, path: &str, body: &Value, timeout: Duration) -> Result<(u16, Vec<u8>, Option<String>)> {
    tokio::time::timeout(timeout, async {
        let response = api.request(reqwest::Method::POST, &api.url(path)).json(body).send().await.context("reaching omnia's server")?;
        let status = response.status().as_u16();
        let mime = response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let bytes = response.bytes().await.context("reading the server's answer")?.to_vec();
        Ok((status, bytes, mime))
    })
    .await
    .map_err(|_| anyhow!("Telegram took too long to answer"))?
}

/// Looks `event_id` up again soon (a comment changed its count and commenters) and tells the UI what is found.
pub(super) fn refresh_extras(api: ServerApi, sink: Sink, room_id: String, generation: u64, event_id: String) {
    tokio::spawn(async move {
        match fetch(&api, &room_id, std::slice::from_ref(&event_id)).await {
            Ok((true, messages)) if !messages.is_empty() => sink(CoreEvent::TelegramExtras { room_id, generation, messages }),
            Ok(_) => {}
            Err(e) => debug!("Couldn't look up {event_id} again after a comment: {e:#}"),
        }
    });
}

/// What the user is told when the server refuses (`what` is "Posting the comment", "Reacting to the comment"...).
fn refused(e: anyhow::Error, what: &str) -> anyhow::Error {
    match e.downcast_ref::<HttpStatus>().map(|s| s.0) {
        Some(503) => e.context("omnia's Telegram service isn't signed in to Telegram"),
        Some(404) => e.context("That isn't a bridged Telegram channel post"),
        Some(504) => e.context("Telegram took too long to answer"),
        Some(413) => e.context("Files over 20 MB can't be posted as comments"),
        _ => e.context(what.to_owned()),
    }
}

/// How far `paginate_until` got.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginateProgress {
    /// Reached the period's start or the chat's: nothing more to load for it.
    pub done: bool,
    pub at_start: bool,
}

/// Pages to load per `paginate_until` call; the UI calls again (and can stop between calls).
const PAGES_PER_CALL: usize = 10;

impl Omnia {
    /// Presses a Telegram bot's callback button on the message `event_id` of the open chat; the bot's answer comes
    /// back. The message is looked up again soon after, as bots often change it or its buttons.
    pub async fn press_telegram_button(&self, generation: u64, event_id: &str, data: &str) -> Result<PressAnswer> {
        // The room the message is in (a merged chat has several).
        let target = OwnedEventId::try_from(event_id).context("bad event id")?;
        let mut room_id = None;
        for timeline in self.open_timelines(generation).await? {
            if timeline.item_by_event_id(&target).await.is_some() {
                room_id = Some(timeline.room().room_id().to_string());
                break;
            }
        }
        let room_id = match room_id {
            Some(id) => id,
            None => self.open_timeline(generation).await?.room().room_id().to_string(),
        };
        let api = self.server_api()?;
        let answer: Value = tokio::time::timeout(
            Duration::from_secs(30),
            api.post_json("telegram-reactions/press", &json!({"room": room_id, "event_id": event_id, "data": data})),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .context("Pressing the button")?;
        let (sink, event_id) = (self.sink.clone(), event_id.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(extras::RELOAD_AFTER_PRESS_MS)).await;
            if let Ok((true, messages)) = fetch(&api, &room_id, std::slice::from_ref(&event_id)).await
                && !messages.is_empty()
            {
                sink(CoreEvent::TelegramExtras { room_id, generation, messages });
            }
        });
        Ok(extras::parse_press(&answer))
    }

    /// A Telegram channel post's comments (`event_id` in `room_id`), which the bridge doesn't bring over.
    pub async fn telegram_comments(&self, room_id: &str, event_id: &str) -> Result<extras::Comments> {
        let answer: Value = tokio::time::timeout(
            Duration::from_secs(60),
            self.server_api()?.post_json("telegram-reactions/comments", &json!({"room": room_id, "event_id": event_id})),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .context("Reading the comments")?;
        Ok(extras::parse_comments(&answer))
    }

    /// Posts the owner's comment under the channel post `event_id` of `room_id` (an answer to the comment `reply_to`,
    /// if given), then looks the post up again so its count and commenters show.
    pub async fn send_telegram_comment(&self, generation: u64, room_id: &str, event_id: &str, text: &str, reply_to: Option<i64>) -> Result<()> {
        if text.trim().is_empty() {
            bail!("Write a comment first");
        }
        if text.chars().count() > extras::COMMENT_MAX_LENGTH {
            bail!("That comment is too long (the most is {} characters)", extras::COMMENT_MAX_LENGTH);
        }
        // Comments read from the bridged discussion group are answered there.
        if let Some(session) = self.matrix_comments_for(room_id, event_id) {
            return self.send_matrix_comment(&session, text, reply_to).await;
        }
        let api = self.server_api()?;
        let _: Value = tokio::time::timeout(
            Duration::from_secs(30),
            api.post_json(
                "telegram-reactions/comment",
                &json!({"room": room_id, "event_id": event_id, "text": text, "reply_to": reply_to}),
            ),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .map_err(|e| refused(e, "Posting the comment"))?;
        refresh_extras(api, self.sink.clone(), room_id.to_owned(), generation, event_id.to_owned());
        Ok(())
    }

    /// Sets (or with `None` takes back) the owner's reaction to the comment `comment` under a channel post.
    pub async fn react_to_telegram_comment(&self, room_id: &str, event_id: &str, comment: i64, emoji: Option<String>) -> Result<()> {
        if let Some(session) = self.matrix_comments_for(room_id, event_id) {
            return self.react_in_matrix(&session, comment, emoji.as_deref()).await;
        }
        let _: Value = tokio::time::timeout(
            Duration::from_secs(30),
            self.server_api()?.post_json(
                "telegram-reactions/comment_react",
                &json!({"room": room_id, "event_id": event_id, "comment": comment, "emoji": emoji}),
            ),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .map_err(|e| refused(e, "Reacting to the comment"))?;
        Ok(())
    }

    /// Posts a photo, video or file (at most 20 MB) as a comment under a channel post, with `caption` and as an answer
    /// to the comment `reply_to` if given; then looks the post up again.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_telegram_comment_file(
        &self,
        generation: u64,
        room_id: &str,
        event_id: &str,
        bytes: Vec<u8>,
        filename: &str,
        mime: Option<&str>,
        caption: Option<&str>,
        reply_to: Option<i64>,
    ) -> Result<()> {
        if bytes.len() > extras::COMMENT_UPLOAD_MAX {
            bail!("Files over 20 MB can't be posted as comments");
        }
        if bytes.is_empty() {
            bail!("That file is empty");
        }
        let caption = caption.map(str::trim).filter(|c| !c.is_empty());
        if caption.is_some_and(|c| c.chars().count() > extras::COMMENT_CAPTION_MAX) {
            bail!("That caption is too long (the most is {} characters)", extras::COMMENT_CAPTION_MAX);
        }
        if let Some(session) = self.matrix_comments_for(room_id, event_id) {
            return self.send_matrix_comment_file(&session, bytes, filename, mime, caption, reply_to).await;
        }
        let api = self.server_api()?;
        let mut path = format!(
            "telegram-reactions/comment_upload?room={}&event_id={}&name={}",
            segment(room_id),
            segment(event_id),
            segment(filename)
        );
        if let Some(caption) = caption {
            path.push_str(&format!("&caption={}", segment(caption)));
        }
        if let Some(reply_to) = reply_to {
            path.push_str(&format!("&reply_to={reply_to}"));
        }
        let mime = mime.filter(|m| !m.trim().is_empty()).unwrap_or("application/octet-stream");
        let response = tokio::time::timeout(
            Duration::from_secs(180),
            api.request(reqwest::Method::POST, &api.url(&path)).header(reqwest::header::CONTENT_TYPE, mime).body(bytes).send(),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .context("reaching omnia's server")
        .map_err(|e| refused(e, "Posting the file"))?;
        crate::server::read_json::<Value>(response).await.map_err(|e| refused(e, "Posting the file"))?;
        refresh_extras(api, self.sink.clone(), room_id.to_owned(), generation, event_id.to_owned());
        Ok(())
    }

    /// A small picture of a comment's photo, video or sticker and its type (JPEG from the server; whatever the
    /// bridged group has), or `None` when it has none. The server's are kept in memory.
    pub async fn telegram_comment_media(&self, room_id: &str, event_id: &str, comment: i64) -> Option<(Vec<u8>, String)> {
        if let Some(session) = self.matrix_comments_for(room_id, event_id) {
            return self.matrix_comment_picture(&session, comment).await;
        }
        let key = format!("media:{room_id}:{event_id}:{comment}");
        let bytes = self.picture(&key, "telegram-reactions/comment_media", json!({"room": room_id, "event_id": event_id, "comment": comment})).await?;
        Some((bytes, "image/jpeg".to_owned()))
    }

    /// A Telegram profile's small picture (JPEG), or `None`. `peer` is `user:<id>`, `chat:<id>` or `channel:<id>`.
    pub async fn telegram_avatar(&self, peer: &str) -> Option<Vec<u8>> {
        if !extras::is_peer(peer) {
            return None;
        }
        self.picture(&format!("avatar:{peer}"), "telegram-reactions/avatar", json!({"peer": peer})).await
    }

    async fn picture(&self, key: &str, path: &str, body: Value) -> Option<Vec<u8>> {
        {
            let mut kept = pictures().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(bytes) = kept.cache.get(key) {
                return Some(bytes.to_vec());
            }
            if kept.none.contains(key) {
                return None;
            }
        }
        let api = self.server_api().ok()?;
        match post_for_bytes(&api, path, &body, Duration::from_secs(30)).await {
            Ok(Some(bytes)) if !bytes.is_empty() => {
                let size = bytes.len();
                let bytes = Arc::new(bytes);
                pictures().lock().unwrap_or_else(|e| e.into_inner()).cache.put(key, bytes.clone(), size);
                Some(bytes.to_vec())
            }
            // The server has none: not asked again this run.
            Ok(_) => {
                pictures().lock().unwrap_or_else(|e| e.into_inner()).none.insert(key.to_owned());
                None
            }
            // A failure may pass: asked again next time.
            Err(e) => {
                debug!("No Telegram picture: {e:#}");
                None
            }
        }
    }

    /// A comment's file (voice message, video, document) and its type. The last few are kept in memory.
    pub async fn telegram_comment_file(&self, room_id: &str, event_id: &str, comment: i64) -> Result<(Vec<u8>, String)> {
        let key = format!("{room_id}:{event_id}:{comment}");
        let kept = |key: &str| files().lock().unwrap_or_else(|e| e.into_inner()).get(key).map(|(bytes, mime)| (bytes.to_vec(), mime));
        if let Some(found) = kept(&key) {
            return Ok(found);
        }
        let _one_at_a_time = file_downloads().lock().await;
        // Another request for it may have finished while this one waited.
        if let Some(found) = kept(&key) {
            return Ok(found);
        }
        if let Some(session) = self.matrix_comments_for(room_id, event_id) {
            let (bytes, mime) = self.matrix_comment_file(&session, comment).await?;
            let size = bytes.len();
            let bytes = Arc::new(bytes);
            files().lock().unwrap_or_else(|e| e.into_inner()).put(&key, (bytes.clone(), mime.clone()), size);
            return Ok((bytes.to_vec(), mime));
        }
        let api = self.server_api()?;
        let (status, bytes, mime) = post_raw(
            &api,
            "telegram-reactions/comment_file",
            &json!({"room": room_id, "event_id": event_id, "comment": comment}),
            Duration::from_secs(180),
        )
        .await
        .context("Fetching the file")?;
        match status {
            200..=299 => {}
            413 => bail!("This file is over 50 MB: open it in Telegram"),
            404 => bail!("Telegram has no file for that comment"),
            code => return Err(refused(anyhow::Error::new(HttpStatus(code, String::new())), "Fetching the file")),
        }
        let mime = mime.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| "application/octet-stream".to_owned());
        let size = bytes.len();
        let bytes = Arc::new(bytes);
        files().lock().unwrap_or_else(|e| e.into_inner()).put(&key, (bytes.clone(), mime.clone()), size);
        Ok((bytes.to_vec(), mime))
    }

    /// The discussion group of the channel `room_id` is (or the channel of a discussion group), if it has one;
    /// `unread` is its room's unread notifications when that room is joined here. Asked again after 10 minutes. A
    /// room that isn't a Telegram chat, a failure, or no linked chat is `None`.
    pub async fn telegram_linked_chat(&self, room_id: &str) -> Option<LinkedChat> {
        if not_telegram_rooms().lock().unwrap_or_else(|e| e.into_inner()).contains(room_id) {
            return None;
        }
        let now = now_ms();
        let cached = linked_chats().lock().unwrap_or_else(|e| e.into_inner()).get(room_id).filter(|(at, _)| now.saturating_sub(*at) < extras::LINKED_REFRESH_MS).cloned();
        let chat = match cached {
            Some((_, chat)) => chat,
            None => {
                let answer: Result<Value> = tokio::time::timeout(
                    Duration::from_secs(30),
                    self.server_api().ok()?.post_json("telegram-reactions/linked", &json!({"room": room_id})),
                )
                .await
                .map_err(|_| anyhow!("Telegram took too long to answer"))
                .and_then(|r| r);
                let answer = match answer {
                    Ok(answer) => answer,
                    Err(e) => {
                        debug!("No linked Telegram chat for {room_id}: {e:#}");
                        return None;
                    }
                };
                if answer.get("telegram").and_then(Value::as_bool) == Some(false) {
                    not_telegram_rooms().lock().unwrap_or_else(|e| e.into_inner()).insert(room_id.to_owned());
                    return None;
                }
                let chat = extras::parse_linked(&answer);
                linked_chats().lock().unwrap_or_else(|e| e.into_inner()).insert(room_id.to_owned(), (now, chat.clone()));
                chat
            }
        };
        chat.map(|mut chat| {
            chat.unread = chat.room.as_deref().map_or(0, |room| self.unread_notifications(room));
            chat
        })
    }

    /// A joined room's unread notifications (what the chat list's count and the taskbar badge use), else 0.
    fn unread_notifications(&self, room_id: &str) -> u32 {
        let Ok(id) = RoomId::parse(room_id) else { return 0 };
        self.client
            .get_room(&id)
            .filter(|room| room.state() == RoomState::Joined)
            .map_or(0, |room| u32::try_from(room.num_unread_notifications()).unwrap_or(u32::MAX))
    }

    /// A `tg://` link that opens the Telegram message the bridge made `event_id` in `room_id` for, if known.
    pub async fn telegram_link(&self, room_id: &str, event_id: &str) -> Result<Option<String>> {
        let answer: Value = self
            .server_api()?
            .post_json("telegram-reactions/link", &json!({"room": room_id, "event_id": event_id}))
            .await
            .context("Asking for the Telegram link")?;
        Ok(answer.get("link").and_then(Value::as_str).filter(|l| l.starts_with("tg://")).map(str::to_owned))
    }

    /// Where a Telegram link (t.me, tg://) leads in omnia, from the server's `/resolve`. Never logs the link: it can
    /// name a private chat.
    pub async fn resolve_telegram_link(&self, url: &str) -> Result<extras::ResolvedLink> {
        let answer: Value = tokio::time::timeout(
            // Looking a username up asks Telegram; a link shouldn't hang for long.
            Duration::from_secs(15),
            self.server_api()?.post_json("telegram-reactions/resolve", &json!({"link": url})),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .context("Resolving a Telegram link")?;
        Ok(extras::parse_resolved_link(&answer))
    }

    /// The messages with the most reactions in `rooms` (those that are Telegram chats) since `since` (ms; `None` for
    /// all time), as Telegram counts them.
    pub async fn top_messages(&self, rooms: &[String], since: Option<u64>) -> Result<Top> {
        let answer: Value = tokio::time::timeout(
            // Reading a busy chat's history from Telegram takes a while.
            Duration::from_secs(180),
            self.server_api()?.post_json("telegram-reactions", &json!({"rooms": rooms, "since": since})),
        )
        .await
        .map_err(|_| anyhow!("Telegram took too long to answer"))?
        .context("Asking for Telegram's top messages")?;
        Ok(extras::parse_top(&answer))
    }

    /// The `wa.me` link of the person a WhatsApp DM is with (see `whatsapp_chat_link`).
    pub async fn whatsapp_link(&self, room_id: &str) -> Result<Option<String>> {
        let room = self.room(room_id)?;
        let heroes: Vec<String> = room.heroes().await.into_iter().map(|h| h.user_id.to_string()).collect();
        Ok(extras::whatsapp_chat_link(room.direct_targets_length() > 0, &heroes))
    }

    /// Loads older messages of the open chat until its oldest event is older than `since` (ms), the chat starts, or
    /// a few pages have been loaded (call again for more), for Top messages. A merged chat loads each of its rooms
    /// until that room is done.
    pub async fn paginate_until(&self, generation: u64, since: u64) -> Result<PaginateProgress> {
        let timelines = self.open_timelines(generation).await?;
        let (mut done, mut all_at_start) = (true, true);
        for timeline in &timelines {
            let progress = paginate_one_until(timeline, since).await?;
            done &= progress.done;
            all_at_start &= progress.at_start;
        }
        Ok(PaginateProgress { done, at_start: all_at_start })
    }
}

async fn paginate_one_until(timeline: &matrix_sdk_ui::timeline::Timeline, since: u64) -> Result<PaginateProgress> {
    if super::timeline::is_at_start(&timeline.items().await) {
        return Ok(PaginateProgress { done: true, at_start: true });
    }
    let mut at_start = false;
    for _ in 0..PAGES_PER_CALL {
        if oldest_event(timeline).await.is_some_and(|t| t < since) {
            return Ok(PaginateProgress { done: true, at_start });
        }
        at_start = timeline.paginate_backwards(PAGINATION_EVENTS).await.context("loading older messages")?;
        if at_start {
            return Ok(PaginateProgress { done: true, at_start });
        }
    }
    Ok(PaginateProgress { done: oldest_event(timeline).await.is_some_and(|t| t < since), at_start })
}

async fn oldest_event(timeline: &matrix_sdk_ui::timeline::Timeline) -> Option<u64> {
    timeline.items().await.iter().filter_map(|i| i.as_event()).map(|e| u64::from(e.timestamp().0)).min()
}
