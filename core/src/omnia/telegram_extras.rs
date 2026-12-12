//! Port of omnia-android's `OmniaTelegramExtras` and `OmniaTelegramReactions` (their parsing, and the rules for when to
//! ask again) and `OmniaWhatsApp`. The Telegram bridge drops a message's album, its bot buttons and (in channels) its
//! reactions, so omnia's server (`telegram-reactions`) reads them from Telegram; this reads its answers. The calls
//! themselves are in `matrix/telegram.rs`.

use std::collections::{HashMap, VecDeque};

use serde::Serialize;
use serde_json::Value;

use super::network::Network;

/// What the server does with a message: at most this many event ids per `/extras` request.
pub const MAX_EVENTS: usize = 100;
/// A look-up is repeated after this long, as reaction counts and bots' buttons change.
pub const REFRESH_AFTER_MS: u64 = 5 * 60_000;
/// A room whose look-up failed (the service not set up, Telegram not answering) isn't asked again until then.
pub const RETRY_AFTER_MS: u64 = 5 * 60_000;
/// A bot usually edits its message after a press: look the message up again once that has happened.
pub const RELOAD_AFTER_PRESS_MS: u64 = 2_000;

/// The largest file the server posts as a comment (its `UPLOAD_MAX`).
pub const COMMENT_UPLOAD_MAX: usize = 20 * 1024 * 1024;
/// The longest caption Telegram allows (without Premium), and the longest comment the server takes.
pub const COMMENT_CAPTION_MAX: usize = 1024;
pub const COMMENT_MAX_LENGTH: usize = 4096;
/// A linked chat is asked about again after this long.
pub const LINKED_REFRESH_MS: u64 = 10 * 60_000;
/// Small pictures (comment photos, profile pictures) kept in memory.
pub const PICTURES_CACHE_BYTES: usize = 16 * 1024 * 1024;
/// Comment files (voice, video) kept in memory, as a player asks for them in several parts.
pub const FILES_CACHE_BYTES: usize = 120 * 1024 * 1024;

/// What a button does, as the server names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ButtonKind {
    /// Opens `url`.
    Url,
    /// Pressed on Telegram through omnia's server; the bot may answer.
    Callback,
    /// Copies `copy`.
    Copy,
    /// A bot's reply keyboard: sends the button's text as a message.
    Text,
    /// Anything else (payments, games, inline queries...): opens the message in Telegram.
    Other,
}

/// A Telegram bot's button under a message.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Button {
    pub text: String,
    #[serde(rename = "type")]
    pub kind: ButtonKind,
    pub url: Option<String>,
    /// For callbacks: the button's data, base64, sent back with the press.
    pub data: Option<String>,
    pub copy: Option<String>,
}

/// Someone on Telegram, for their picture ([`crate::matrix::telegram`]'s `telegram_avatar`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Peer {
    /// `user:<id>`, `chat:<id>` or `channel:<id>`.
    pub id: String,
    pub name: String,
}

/// In a discussion group: the channel post a message is Telegram's automatic copy of.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelPost {
    /// The channel's Matrix room, when it's bridged.
    pub room: Option<String>,
    /// The event the bridge made for the post, when it has.
    pub event_id: Option<String>,
    /// Opens the post in Telegram's app.
    pub link: Option<String>,
}

/// What the Telegram bridge drops from a message.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageExtras {
    /// Telegram's album (`grouped_id`) the message is part of.
    pub album: Option<String>,
    /// Rows of buttons.
    pub buttons: Vec<Vec<Button>>,
    /// Opens the message in Telegram's app (`tg://`).
    pub link: Option<String>,
    /// Telegram's reaction counts (emoji and count, most first).
    pub reactions: Vec<(String, u32)>,
    /// How many comments a channel post has (its discussion group's replies), or `None` if it has no comment section.
    pub comments: Option<u32>,
    /// The latest few commenters, whose pictures Telegram shows on the post.
    pub commenters: Vec<Peer>,
    /// There are comments the user hasn't read.
    pub comments_unread: bool,
    /// In a discussion group: the channel post this message is the automatic copy of.
    pub channel_post: Option<ChannelPost>,
    /// In a channel: the discussion group's automatic copy of this post, when the server reports it (its room and
    /// event are those of the copy).
    pub discussion_post: Option<DiscussionPost>,
}

/// A channel post's automatic copy in its discussion group: its Matrix room and event, each when it's bridged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscussionPost {
    pub room: Option<String>,
    pub event_id: Option<String>,
}

/// A comment under a Telegram channel post.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: i64,
    pub sender: String,
    pub text: String,
    /// ms.
    pub timestamp: i64,
    /// The comment's links, those hidden behind text included: (text, URL).
    pub links: Vec<(String, String)>,
    /// "photo", "video", "sticker", "voice" or "file" when the comment has media (shown in Telegram).
    pub media: Option<String>,
    /// Opens the comment in Telegram's app.
    pub link: Option<String>,
    /// Who wrote it (`user:<id>`...), for their picture.
    pub sender_peer: Option<String>,
    /// The comment this one answers, or `None` when it answers the post.
    pub reply_to: Option<i64>,
    /// `/comment_media` has a picture of its photo, video or sticker.
    pub has_thumb: bool,
    /// Its reactions as Telegram counts them (emoji and count, most first).
    pub reactions: Vec<(String, u32)>,
    /// A voice message's or video's length in seconds.
    pub duration: Option<u32>,
    /// Its file's type, size in bytes and name, for `/comment_file`.
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub file_name: Option<String>,
    /// The user's own reactions to it.
    pub chosen: Vec<String>,
}

/// The chat a channel is linked to: its discussion group, or (for a group) its channel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedChat {
    /// The linked chat is the discussion group (this chat is the channel), not the channel.
    pub is_group: bool,
    pub title: String,
    /// Its Matrix room, when it's bridged.
    pub room: Option<String>,
    /// Opens it in Telegram's app.
    pub link: Option<String>,
    /// Its unread notifications, when its room is joined here (else 0). The server doesn't know; the core fills it in.
    pub unread: u32,
}

/// A `/linked` answer's chat (`unread` is 0: the caller fills it in), or `None` when the chat has none.
pub fn parse_linked(answer: &Value) -> Option<LinkedChat> {
    let linked = answer.get("linked").filter(|l| l.is_object())?;
    let text = |key: &str| linked.get(key).and_then(Value::as_str).map(str::to_owned);
    Some(LinkedChat {
        is_group: text("kind").as_deref() != Some("channel"),
        title: text("title").unwrap_or_default(),
        room: text("room"),
        link: telegram_link(linked.get("link")),
        unread: 0,
    })
}

/// Where a Telegram link leads in omnia (`/resolve`): the bridged chat and, for a post's link, its event. Both `None`
/// when the chat isn't bridged (or the link isn't to a Telegram chat).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedLink {
    pub room: Option<String>,
    pub event_id: Option<String>,
}

/// A `/resolve` answer (`{"telegram": true, "room": "!a:b.c", "event_id": "$e"}`).
pub fn parse_resolved_link(answer: &Value) -> ResolvedLink {
    let text = |key: &str| answer.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
    ResolvedLink { room: text("room"), event_id: text("event_id") }
}

/// A `/linked_pairs` answer: each bridged discussion group's room to its channel's room. Malformed pairs are skipped.
pub fn parse_linked_pairs(answer: &Value) -> HashMap<String, String> {
    answer
        .get("pairs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| {
            let room = |key: &str| pair.get(key).and_then(Value::as_str).filter(|r| !r.is_empty()).map(str::to_owned);
            Some((room("group")?, room("channel")?))
        })
        .collect()
}

/// A Telegram channel post's comments (the server's `/comments` answer), oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comments {
    pub total: u32,
    /// Opens the post's comments in Telegram's app.
    pub link: Option<String>,
    pub comments: Vec<Comment>,
    /// Read from the bridged discussion group's Matrix room, which keeps them current (they arrive as
    /// [`crate::events::CoreEvent::TelegramComments`]), rather than from the server, which the UI asks again every 15 s.
    pub live: bool,
}

/// A `/comments` answer. Malformed comments are skipped.
pub fn parse_comments(answer: &Value) -> Comments {
    let text = |item: &Value, key: &str| item.get(key).and_then(string_of);
    let comments: Vec<Comment> = answer
        .get("comments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
        .filter_map(|item| {
            let links = item
                .get("links")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|link| {
                    let url = text(link, "url").filter(|u| !u.trim().is_empty())?;
                    let label = text(link, "text").filter(|t| !t.trim().is_empty()).unwrap_or_else(|| url.clone());
                    Some((label, url))
                })
                .collect();
            Some(Comment {
                id: item.get("id").and_then(Value::as_i64)?,
                sender: text(item, "sender").unwrap_or_default(),
                text: text(item, "text").unwrap_or_default(),
                timestamp: item.get("timestamp").and_then(Value::as_i64).unwrap_or(0),
                links,
                media: item.get("media").and_then(Value::as_str).map(str::to_owned),
                link: telegram_link(item.get("link")),
                sender_peer: text(item, "sender_peer"),
                reply_to: item.get("reply_to").and_then(Value::as_i64),
                has_thumb: item.get("has_thumb").and_then(Value::as_bool) == Some(true),
                reactions: parse_reactions(item.get("reactions")),
                duration: item.get("duration").and_then(Value::as_u64).and_then(|d| u32::try_from(d).ok()),
                mime: text(item, "mime"),
                size: item.get("size").and_then(Value::as_u64),
                file_name: text(item, "file_name"),
                chosen: item
                    .get("chosen")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|e| e.as_str().filter(|e| !e.is_empty()).map(str::to_owned))
                    .collect(),
            })
        })
        .collect();
    Comments {
        total: answer.get("total").and_then(Value::as_u64).and_then(|t| u32::try_from(t).ok()).unwrap_or(comments.len() as u32),
        link: telegram_link(answer.get("link")),
        comments,
        live: false,
    }
}

/// The `messages` of an `/extras` answer, by event id. Malformed messages and buttons are skipped.
pub fn parse_messages(answer: &Value) -> HashMap<String, MessageExtras> {
    let Some(messages) = answer.get("messages").and_then(Value::as_object) else { return HashMap::new() };
    messages
        .iter()
        .filter(|(id, _)| id.starts_with('$'))
        .filter_map(|(id, item)| {
            let item = item.as_object()?;
            let buttons = item
                .get("buttons")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| {
                            let row: Vec<Button> = row.as_array()?.iter().filter_map(parse_button).collect();
                            (!row.is_empty()).then_some(row)
                        })
                        .collect()
                })
                .unwrap_or_default();
            let extras = MessageExtras {
                album: item.get("album").and_then(string_of),
                buttons,
                link: telegram_link(item.get("link")),
                reactions: parse_reactions(item.get("reactions")),
                comments: item.get("comments").and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()),
                commenters: item
                    .get("commenters")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|c| {
                        let id = c.get("peer").and_then(string_of).filter(|p| !p.is_empty())?;
                        Some(Peer { id, name: c.get("name").and_then(string_of).unwrap_or_default() })
                    })
                    .collect(),
                comments_unread: item.get("comments_unread").and_then(Value::as_bool) == Some(true),
                channel_post: item.get("channel_post").filter(|p| p.is_object()).map(|post| {
                    let text = |key: &str| post.get(key).and_then(Value::as_str).map(str::to_owned);
                    ChannelPost { room: text("room"), event_id: text("event_id"), link: telegram_link(post.get("link")) }
                }),
                discussion_post: item.get("discussion_post").filter(|p| p.is_object()).map(|post| {
                    let text = |key: &str| post.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned);
                    DiscussionPost { room: text("room"), event_id: text("event_id") }
                }),
            };
            Some((id.clone(), extras))
        })
        .collect()
}

fn string_of(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// A `tg://` link; anything else is dropped (the app opens it, so it must not be some other scheme).
fn telegram_link(value: Option<&Value>) -> Option<String> {
    value?.as_str().filter(|l| l.starts_with("tg://")).map(str::to_owned)
}

fn parse_reactions(value: Option<&Value>) -> Vec<(String, u32)> {
    value
        .and_then(Value::as_array)
        .map(|pairs| {
            pairs
                .iter()
                .filter_map(|pair| {
                    let pair = pair.as_array()?;
                    let emoji = pair.first()?.as_str().filter(|e| !e.is_empty())?;
                    let count = u32::try_from(pair.get(1)?.as_u64()?).ok().filter(|c| *c > 0)?;
                    Some((emoji.to_owned(), count))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parse_button(button: &Value) -> Option<Button> {
    let button = button.as_object()?;
    let text = |key: &str| button.get(key).and_then(Value::as_str).map(str::to_owned);
    let (label, url, data, copy) = (text("text")?, text("url"), text("data"), text("copy"));
    let kind = match text("type").as_deref() {
        Some("url") if url.is_some() => ButtonKind::Url,
        Some("callback") if data.is_some() => ButtonKind::Callback,
        Some("copy") if copy.is_some() => ButtonKind::Copy,
        Some("text") => ButtonKind::Text,
        _ => ButtonKind::Other,
    };
    Some(Button { text: label, kind, url, data, copy })
}

/// A bot's answer to a pressed button.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct PressAnswer {
    pub message: Option<String>,
    /// Show `message` as a dialog rather than briefly.
    pub alert: bool,
    pub url: Option<String>,
}

pub fn parse_press(answer: &Value) -> PressAnswer {
    let text = |key: &str| answer.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty()).map(str::to_owned);
    PressAnswer { message: text("message"), alert: answer.get("alert").and_then(Value::as_bool) == Some(true), url: text("url") }
}

/// A Telegram message with reactions, as Telegram counts them (the server's `/` answer).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TopMessage {
    pub room: String,
    /// Telegram's id for the message (unique within its chat).
    pub telegram_id: i64,
    /// The message's Matrix event, or `None` when the bridge never imported it.
    pub event_id: Option<String>,
    pub sender: String,
    pub link: Option<String>,
    pub text: String,
    pub has_media: bool,
    pub timestamp: u64,
    pub reactions: Vec<(String, u32)>,
    pub total: u32,
}

/// The server's answer for a chat: which of its rooms are Telegram chats, and their messages with the most reactions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Top {
    pub telegram_rooms: Vec<String>,
    pub messages: Vec<TopMessage>,
}

pub fn parse_top(answer: &Value) -> Top {
    let telegram_rooms = answer
        .get("rooms")
        .and_then(Value::as_array)
        .map(|r| r.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
        .unwrap_or_default();
    let messages = answer
        .get("messages")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let text = |key: &str| item.get(key).and_then(Value::as_str).map(str::to_owned);
                    let reactions = parse_reactions(item.get("reactions"));
                    let total = item
                        .get("total")
                        .and_then(Value::as_u64)
                        .and_then(|t| u32::try_from(t).ok())
                        .unwrap_or_else(|| reactions.iter().map(|(_, c)| c).sum());
                    Some(TopMessage {
                        room: text("room")?,
                        telegram_id: item.get("message_id")?.as_i64()?,
                        event_id: text("event_id"),
                        sender: text("sender").unwrap_or_default(),
                        link: telegram_link(item.get("link")),
                        text: text("text").unwrap_or_default(),
                        has_media: item.get("media").and_then(Value::as_bool) == Some(true),
                        timestamp: item.get("timestamp")?.as_u64()?,
                        reactions,
                        total,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Top { telegram_rooms, messages }
}

/// Whether `peer` is `user:<digits>`, `chat:<digits>` or `channel:<digits>`: what `/avatar` takes.
pub fn is_peer(peer: &str) -> bool {
    peer.split_once(':').is_some_and(|(kind, id)| {
        matches!(kind, "user" | "chat" | "channel") && !id.is_empty() && id.len() <= 20 && id.bytes().all(|b| b.is_ascii_digit())
    })
}

/// Values kept in memory up to a total size, the least recently used dropped first.
pub struct ByteCache<T> {
    entries: HashMap<String, (T, usize)>,
    /// Keys, least recently used first.
    order: VecDeque<String>,
    bytes: usize,
    limit: usize,
}

impl<T: Clone> ByteCache<T> {
    pub fn new(limit: usize) -> Self {
        ByteCache { entries: HashMap::new(), order: VecDeque::new(), bytes: 0, limit }
    }

    pub fn get(&mut self, key: &str) -> Option<T> {
        let (value, _) = self.entries.get(key)?;
        let value = value.clone();
        self.order.retain(|k| k != key);
        self.order.push_back(key.to_owned());
        Some(value)
    }

    /// Keeps `value` (`size` bytes). One bigger than the whole cache isn't kept.
    pub fn put(&mut self, key: &str, value: T, size: usize) {
        self.remove(key);
        if size > self.limit {
            return;
        }
        while self.bytes + size > self.limit {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some((_, old)) = self.entries.remove(&oldest) {
                self.bytes -= old;
            }
        }
        self.entries.insert(key.to_owned(), (value, size));
        self.order.push_back(key.to_owned());
        self.bytes += size;
    }

    pub fn remove(&mut self, key: &str) {
        if let Some((_, size)) = self.entries.remove(key) {
            self.bytes -= size;
            self.order.retain(|k| k != key);
        }
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

/// Which events of a chat to ask `/extras` about: those not asked about in the last [`REFRESH_AFTER_MS`], unless the
/// room isn't a Telegram chat or a recent look-up failed.
#[derive(Default)]
pub struct Asked {
    asked: HashMap<String, u64>,
    not_telegram: bool,
    retry_at: u64,
}

impl Asked {
    pub fn new(not_telegram: bool) -> Self {
        Asked { not_telegram, ..Asked::default() }
    }

    /// The ones of `ids` to ask about now (marking them asked), at most [`MAX_EVENTS`] per batch.
    pub fn wanted<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>, now: u64) -> Vec<Vec<String>> {
        if self.not_telegram || self.retry_at > now {
            return Vec::new();
        }
        let wanted: Vec<String> = ids
            .into_iter()
            .filter(|id| match self.asked.get(*id) {
                Some(at) => now.saturating_sub(*at) >= REFRESH_AFTER_MS,
                None => true,
            })
            .map(str::to_owned)
            .collect();
        for id in &wanted {
            self.asked.insert(id.clone(), now);
        }
        wanted.chunks(MAX_EVENTS).map(<[String]>::to_vec).collect()
    }

    /// A look-up failed: ask again (after a pause) rather than waiting out the refresh time.
    pub fn failed(&mut self, ids: &[String], now: u64) {
        for id in ids {
            self.asked.remove(id);
        }
        self.retry_at = now + RETRY_AFTER_MS;
    }

    pub fn set_not_telegram(&mut self) {
        self.not_telegram = true;
    }

    pub fn is_not_telegram(&self) -> bool {
        self.not_telegram
    }
}

/// Telegram's notices left where a file the bridge couldn't bring over was: "Too large file <name> (<size> MiB)",
/// "Failed to transfer media. Check Telegram app." and "Unsupported media message. Check Telegram app.". The bridge
/// doesn't fetch old messages again, so these open the message in Telegram instead. (`sender` is the bridge's ghost.)
pub fn is_too_large_notice(body: &str, sender: &str) -> bool {
    (body.starts_with("Too large file ") || body.ends_with("Check Telegram app.")) && Network::of_user(sender) == Some(Network::Telegram)
}

const POLL_NOTE: &str = "This message is a poll. Please open WhatsApp to vote.";

/// The WhatsApp bridge brings a poll over as a text message (question, options and this note), as votes can't be
/// sent back from Matrix.
pub fn is_whatsapp_poll(body: &str) -> bool {
    body.contains(POLL_NOTE)
}

/// The `wa.me` link of the person a WhatsApp DM is with, or `None` for a group or someone known only by their LID.
/// WhatsApp has no link to one message or to a group.
pub fn whatsapp_chat_link<S: AsRef<str>>(is_direct: bool, heroes: &[S]) -> Option<String> {
    if !is_direct {
        return None;
    }
    let mut ghosts: Vec<&str> = heroes
        .iter()
        .map(AsRef::as_ref)
        .filter(|u| Network::of_user(u) == Some(Network::WhatsApp) && !Network::is_bridge_bot(u))
        .collect();
    ghosts.sort_unstable();
    ghosts.dedup();
    match ghosts.as_slice() {
        [one] => phone_of(one).map(|p| format!("https://wa.me/{p}")),
        _ => None,
    }
}

/// Ghosts are `@whatsapp_<phone number>` (`@whatsapp_lid-<id>` when WhatsApp only gave a LID).
fn phone_of(user_id: &str) -> Option<&str> {
    let digits = user_id.strip_prefix("@whatsapp_")?.split(':').next()?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_servers_answer_gives_the_room_and_post_of_a_link() {
        assert_eq!(
            parse_resolved_link(&json!({"telegram": true, "room": "!a:b.c", "event_id": "$e"})),
            ResolvedLink { room: Some("!a:b.c".into()), event_id: Some("$e".into()) }
        );
        assert_eq!(parse_resolved_link(&json!({"telegram": true, "room": null, "event_id": null})), ResolvedLink::default());
        assert_eq!(parse_resolved_link(&json!({"telegram": false})), ResolvedLink::default());
    }

    #[test]
    fn the_servers_answer_gives_each_messages_album_buttons_and_link() {
        let answer = json!({"telegram": true, "messages": {
            "$a": {"album": "123", "buttons": null, "link": "tg://openmessage?user_id=1&message_id=2"},
            "$b": {"album": null, "link": "https://not-telegram", "buttons": [
                [{"text": "Site", "type": "url", "url": "https://x"}, {"text": "Yes", "type": "callback", "data": "eTE="}],
                [{"text": "Code", "type": "copy", "copy": "123"}, {"text": "Buy", "type": "other"}, {"text": "Bad", "type": "url"}],
                [],
                [{"text": "Menu", "type": "text"}]
            ]},
            "not an event": {"album": "1"}
        }});
        let messages = parse_messages(&answer);
        let mut keys: Vec<_> = messages.keys().cloned().collect();
        keys.sort();
        assert_eq!(keys, ["$a", "$b"]);
        let a = &messages["$a"];
        assert_eq!(a.album.as_deref(), Some("123"));
        assert!(a.buttons.is_empty());
        assert!(a.link.as_deref().unwrap().starts_with("tg://"));
        let b = &messages["$b"];
        assert_eq!(b.album, None);
        assert_eq!(b.link, None);
        let kinds: Vec<Vec<ButtonKind>> = b.buttons.iter().map(|r| r.iter().map(|x| x.kind).collect()).collect();
        assert_eq!(
            kinds,
            vec![
                vec![ButtonKind::Url, ButtonKind::Callback],
                vec![ButtonKind::Copy, ButtonKind::Other, ButtonKind::Other],
                vec![ButtonKind::Text],
            ]
        );
        assert_eq!(b.buttons[0][1].data.as_deref(), Some("eTE="));
        assert_eq!(b.buttons[1][0].copy.as_deref(), Some("123"));
    }

    #[test]
    fn the_servers_answer_gives_each_messages_telegram_reaction_counts() {
        let answer = json!({"telegram": true, "messages": {
            "$a": {"album": null, "buttons": null, "link": null, "reactions": [["👍", 12], ["❤", 3], ["", 1], ["🔥", 0], "bad"]},
            "$b": {"album": null, "buttons": null, "link": null}
        }});
        let messages = parse_messages(&answer);
        assert_eq!(messages["$a"].reactions, vec![("👍".to_owned(), 12), ("❤".to_owned(), 3)]);
        assert!(messages["$b"].reactions.is_empty());
        assert_eq!(messages["$a"].comments, None);
    }

    #[test]
    fn an_answer_without_messages_is_empty() {
        assert!(parse_messages(&json!({"telegram": false})).is_empty());
        assert!(parse_messages(&json!("nonsense")).is_empty());
    }

    #[test]
    fn a_presses_answer_is_read() {
        let a = parse_press(&json!({"message": "Done", "alert": true, "url": null}));
        assert_eq!(a, PressAnswer { message: Some("Done".into()), alert: true, url: None });
        let b = parse_press(&json!({"message": " ", "url": "https://x"}));
        assert_eq!(b, PressAnswer { message: None, alert: false, url: Some("https://x".into()) });
    }

    #[test]
    fn the_top_answer_is_read_skipping_malformed_messages() {
        let top = parse_top(&json!({"rooms": ["!tg:server"], "messages": [
            {"room": "!tg:server", "message_id": 12, "event_id": "$e1", "link": "tg://privatepost?channel=5&post=12", "sender": "News",
             "text": "hello", "media": true, "timestamp": 1000, "reactions": [["👍", 30], ["❤", 4]], "total": 34},
            {"room": "!tg:server", "message_id": 13, "event_id": null, "sender": "", "text": "", "media": false,
             "timestamp": 900, "reactions": [["🔥", 2]], "total": 2},
            {"room": "!tg:server", "text": "no id or time"}
        ]}));
        assert_eq!(top.telegram_rooms, ["!tg:server"]);
        assert_eq!(top.messages.len(), 2);
        let first = &top.messages[0];
        assert_eq!(first.event_id.as_deref(), Some("$e1"));
        assert_eq!(first.telegram_id, 12);
        assert!(first.has_media);
        assert_eq!(first.reactions, vec![("👍".to_owned(), 30), ("❤".to_owned(), 4)]);
        assert_eq!(first.total, 34);
        assert_eq!(first.link.as_deref(), Some("tg://privatepost?channel=5&post=12"));
        assert_eq!(top.messages[1].event_id, None);
        assert_eq!(top.messages[1].link, None);
    }

    #[test]
    fn events_are_asked_about_in_batches_and_again_after_five_minutes() {
        let mut asked = Asked::default();
        let ids: Vec<String> = (0..250).map(|i| format!("$e{i}")).collect();
        let batches = asked.wanted(ids.iter().map(String::as_str), 0);
        assert_eq!(batches.iter().map(Vec::len).collect::<Vec<_>>(), [100, 100, 50]);
        assert!(asked.wanted(ids.iter().map(String::as_str), 1_000).is_empty());
        assert_eq!(asked.wanted(["$e1", "$new"], 1_000), vec![vec!["$new".to_owned()]]);
        assert_eq!(asked.wanted(["$e1"], REFRESH_AFTER_MS).len(), 1);
    }

    #[test]
    fn a_failed_look_up_pauses_the_room_and_a_non_telegram_room_stops() {
        let mut asked = Asked::default();
        let batches = asked.wanted(["$a"], 0);
        asked.failed(&batches[0], 10);
        assert!(asked.wanted(["$a"], 20).is_empty());
        assert_eq!(asked.wanted(["$a"], 10 + RETRY_AFTER_MS), vec![vec!["$a".to_owned()]]);
        asked.set_not_telegram();
        assert!(asked.wanted(["$b"], 10 * RETRY_AFTER_MS).is_empty());
    }

    #[test]
    fn too_large_file_notices_are_telegrams() {
        let ghost = "@telegram_123:example.com";
        assert!(is_too_large_notice("Too large file cat.mp4 (80 MiB)", ghost));
        assert!(is_too_large_notice("Failed to transfer media. Check Telegram app.", ghost));
        assert!(is_too_large_notice("Unsupported media message. Check Telegram app.", ghost));
        assert!(!is_too_large_notice("Hello", ghost));
        assert!(!is_too_large_notice("Too large file cat.mp4", "@whatsapp_61400000000:example.com"));
    }

    #[test]
    fn whatsapp_polls_and_dm_links() {
        assert!(is_whatsapp_poll("Lunch?\n1. Pizza\n2. Sushi\nThis message is a poll. Please open WhatsApp to vote."));
        assert!(!is_whatsapp_poll("a poll about lunch"));
        let heroes = ["@whatsappbot:example.com", "@whatsapp_61400000000:example.com", "@whatsapp_61400000000:example.com"];
        assert_eq!(whatsapp_chat_link(true, &heroes).as_deref(), Some("https://wa.me/61400000000"));
        assert_eq!(whatsapp_chat_link(false, &heroes), None);
        assert_eq!(whatsapp_chat_link(true, &["@whatsapp_lid-1234:example.com"]), None);
        assert_eq!(whatsapp_chat_link(true, &["@whatsapp_61400000000:x", "@whatsapp_61411111111:x"]), None);
        assert_eq!(whatsapp_chat_link(true, &["@telegram_5:x"]), None);
    }

    #[test]
    fn reads_a_posts_commenters_unread_comments_and_its_channel_post() {
        let messages = parse_messages(&json!({"messages": {
            "$p": {"comments": 4, "comments_unread": true, "commenters": [
                {"peer": "user:1", "name": "Ana"}, {"peer": "channel:7", "name": ""}, {"name": "no peer"}, {"peer": "user:2"}, "bad"]},
            "$c": {"channel_post": {"room": "!chan:x", "event_id": "$post", "link": "tg://privatepost?channel=5&post=9"}},
            "$d": {"channel_post": {"room": null, "event_id": null, "link": "https://evil"}},
            "$e": {"channel_post": "bad", "comments_unread": "yes"}
        }}));
        let p = &messages["$p"];
        assert!(p.comments_unread);
        assert_eq!(
            p.commenters,
            vec![
                Peer { id: "user:1".into(), name: "Ana".into() },
                Peer { id: "channel:7".into(), name: String::new() },
                Peer { id: "user:2".into(), name: String::new() },
            ]
        );
        assert_eq!(p.channel_post, None);
        let c = &messages["$c"];
        assert!(!c.comments_unread && c.commenters.is_empty());
        assert_eq!(
            c.channel_post,
            Some(ChannelPost {
                room: Some("!chan:x".into()),
                event_id: Some("$post".into()),
                link: Some("tg://privatepost?channel=5&post=9".into())
            })
        );
        assert_eq!(messages["$d"].channel_post, Some(ChannelPost { room: None, event_id: None, link: None }));
        assert_eq!(messages["$e"].channel_post, None);
        assert!(!messages["$e"].comments_unread);
    }

    #[test]
    fn reads_a_channel_posts_discussion_copy() {
        let messages = parse_messages(&json!({"messages": {
            "$p": {"discussion_post": {"room": "!g:x", "event_id": "$copy", "link": "tg://x"}},
            "$q": {"discussion_post": {"room": null, "event_id": ""}},
            "$r": {"discussion_post": "bad"},
            "$s": {}
        }}));
        assert_eq!(messages["$p"].discussion_post, Some(DiscussionPost { room: Some("!g:x".into()), event_id: Some("$copy".into()) }));
        assert_eq!(messages["$q"].discussion_post, Some(DiscussionPost { room: None, event_id: None }));
        assert_eq!(messages["$r"].discussion_post, None);
        assert_eq!(messages["$s"].discussion_post, None);
        assert!(!parse_comments(&json!({"comments": []})).live);
    }

    #[test]
    fn reads_a_comments_peer_reply_media_reactions_and_file() {
        let comments = parse_comments(&json!({"total": 2, "comments": [
            {"id": 5, "sender": "Ana", "sender_peer": "user:1", "text": "hi", "timestamp": 1, "links": [], "media": "voice",
             "has_thumb": false, "reactions": [["👍", 2], ["", 1], ["🔥", 0]], "chosen": ["👍", "", 3],
             "duration": 12, "mime": "audio/ogg", "size": 4096, "file_name": "voice.ogg", "reply_to": 3},
            {"id": 6, "has_thumb": true, "duration": -1, "size": "big", "reply_to": null}
        ]}));
        let a = &comments.comments[0];
        assert_eq!(a.sender_peer.as_deref(), Some("user:1"));
        assert_eq!(a.reply_to, Some(3));
        assert!(!a.has_thumb);
        assert_eq!(a.reactions, vec![("👍".to_owned(), 2)]);
        assert_eq!(a.chosen, ["👍"]);
        assert_eq!((a.duration, a.size), (Some(12), Some(4096)));
        assert_eq!((a.mime.as_deref(), a.file_name.as_deref()), (Some("audio/ogg"), Some("voice.ogg")));
        let b = &comments.comments[1];
        assert!(b.has_thumb);
        assert_eq!((b.sender_peer.clone(), b.reply_to, b.duration, b.size, b.mime.clone()), (None, None, None, None, None));
        assert!(b.reactions.is_empty() && b.chosen.is_empty());
    }

    #[test]
    fn reads_the_linked_chat_and_the_linked_pairs() {
        let group = parse_linked(&json!({"telegram": true, "linked": {"kind": "group", "title": "Chat", "room": "!g:x", "link": "tg://resolve?domain=chat"}}));
        assert_eq!(
            group,
            Some(LinkedChat { is_group: true, title: "Chat".into(), room: Some("!g:x".into()), link: Some("tg://resolve?domain=chat".into()), unread: 0 })
        );
        let channel = parse_linked(&json!({"linked": {"kind": "channel", "title": "News", "room": null, "link": "https://x"}})).unwrap();
        assert!(!channel.is_group);
        assert_eq!((channel.room, channel.link), (None, None));
        assert_eq!(parse_linked(&json!({"telegram": true, "linked": null})), None);
        assert_eq!(parse_linked(&json!({"telegram": false})), None);
        assert_eq!(parse_linked(&json!({"linked": "bad"})), None);

        let pairs = parse_linked_pairs(&json!({"pairs": [
            {"channel": "!c1:x", "group": "!g1:x"}, {"channel": "!c2:x"}, {"group": "!g3:x"}, {"channel": "", "group": "!g4:x"}, "bad",
            {"channel": "!c5:x", "group": "!g5:x"}
        ]}));
        assert_eq!(pairs.len(), 2);
        assert_eq!(pairs["!g1:x"], "!c1:x");
        assert_eq!(pairs["!g5:x"], "!c5:x");
        assert!(parse_linked_pairs(&json!({"pairs": null})).is_empty());
        assert!(parse_linked_pairs(&json!("nonsense")).is_empty());
    }

    #[test]
    fn only_telegram_peers_are_asked_for_pictures() {
        assert!(is_peer("user:1") && is_peer("chat:42") && is_peer("channel:1234567890"));
        assert!(!is_peer("user:") && !is_peer("user:-1") && !is_peer("bot:1") && !is_peer("user:1/../x") && !is_peer("1") && !is_peer(""));
    }

    #[test]
    fn the_byte_cache_drops_the_least_recently_used_to_stay_within_its_limit() {
        let mut cache = ByteCache::new(10);
        cache.put("a", 1, 4);
        cache.put("b", 2, 4);
        assert_eq!(cache.get("a"), Some(1));
        cache.put("c", 3, 4);
        assert_eq!((cache.get("a"), cache.get("b"), cache.get("c")), (Some(1), None, Some(3)));
        assert_eq!(cache.bytes(), 8);
        cache.put("a", 9, 2);
        assert_eq!((cache.get("a"), cache.bytes()), (Some(9), 6));
        cache.put("huge", 0, 11);
        assert_eq!(cache.get("huge"), None);
        assert_eq!(cache.bytes(), 6);
        cache.remove("a");
        assert_eq!(cache.bytes(), 4);
    }

    #[test]
    fn reads_a_posts_comments_and_its_comment_count() {
        let messages = parse_messages(&json!({"messages": {"$p": {"album": null, "buttons": [], "link": null, "reactions": [], "comments": 12}}}));
        assert_eq!(messages["$p"].comments, Some(12));
        let comments = parse_comments(&json!({
            "total": 3,
            "link": "tg://privatepost?channel=5&post=9&thread=9",
            "comments": [
                {"id": 1, "sender": "Ana", "text": "Link's here", "timestamp": 1000,
                 "links": [{"text": "here", "url": "https://example.com/x"}, {"text": "", "url": "https://b.example"}, {"url": " "}],
                 "media": null, "link": "tg://privatepost?channel=5&post=9&comment=1"},
                {"id": 2, "sender": "Ben", "text": "", "timestamp": 2000, "links": [], "media": "photo", "link": "https://evil"},
                {"sender": "no id"},
                "bad"
            ]
        }));
        assert_eq!(comments.total, 3);
        assert_eq!(comments.link.as_deref(), Some("tg://privatepost?channel=5&post=9&thread=9"));
        assert_eq!(comments.comments.len(), 2);
        assert_eq!(
            comments.comments[0].links,
            vec![("here".to_owned(), "https://example.com/x".to_owned()), ("https://b.example".to_owned(), "https://b.example".to_owned())]
        );
        assert_eq!(comments.comments[1].media.as_deref(), Some("photo"));
        // Only tg:// links are opened.
        assert_eq!(comments.comments[1].link, None);
        assert_eq!(parse_comments(&json!({"comments": [{"id": 4}]})).total, 1);
    }
}
