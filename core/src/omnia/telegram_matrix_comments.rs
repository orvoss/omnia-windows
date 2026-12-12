//! Port of the pure parts of omnia-android's `OmniaTelegramMatrixComments`: a Telegram channel post's comments read from
//! the bridged discussion group's Matrix room, where the post is forwarded automatically and its comments are replies
//! (or thread responses) to that copy. Finding the copy and collecting the replies are here, on plain [`GroupEvent`]s
//! the glue (`matrix/telegram_comments.rs`) makes from the SDK's timeline items, so they're tested without a client.
//!
//! `S` is the media source type (the SDK's `MediaSource` in the app; anything in the tests).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;

use super::bridge_noise::is_bridge_noise;
use super::event_facts::EventContent;
use super::telegram_extras::{Comment, Comments, MessageExtras};

/// A comment's `sender_peer` that is a Matrix avatar (`mxc:mxc://server/id`) rather than a Telegram peer.
pub const MATRIX_AVATAR_PREFIX: &str = "mxc:";

/// A post's copy is looked for among messages sent this long before and after the post (ms).
const MATCH_BEFORE_MS: i64 = 10_000;
const MATCH_AFTER_MS: i64 = 120_000;

/// How far back (ms before the post) it's worth paginating the group to find the post's copy.
pub const SEARCH_BACK_MS: i64 = MATCH_BEFORE_MS * 6;

/// A deterministic positive id for a Matrix event, so rows' keys and reply links stay stable across live updates
/// (FNV-1a, 64 bit, over the event id's UTF-16 code units like Kotlin's `String`; the same ids as the phone's).
pub fn matrix_comment_id(event_id: &str) -> i64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for unit in event_id.encode_utf16() {
        hash = (hash ^ u64::from(unit)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    let positive = (hash & (i64::MAX as u64)) as i64;
    if positive == 0 { 1 } else { positive }
}

/// What a comment's media is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKind {
    Photo,
    Sticker,
    Video,
    /// Voice messages and other audio.
    Voice,
    File,
}

impl MediaKind {
    fn name(self) -> &'static str {
        match self {
            MediaKind::Photo => "photo",
            MediaKind::Sticker => "sticker",
            MediaKind::Video => "video",
            MediaKind::Voice => "voice",
            MediaKind::File => "file",
        }
    }
}

/// A message's attachment.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupMedia<S> {
    pub kind: MediaKind,
    /// The file.
    pub source: Option<S>,
    /// Its own thumbnail, if the sender gave one.
    pub thumbnail: Option<S>,
    pub mime: Option<String>,
    pub size: Option<u64>,
    pub file_name: Option<String>,
    /// A voice message's or video's length in seconds.
    pub duration: Option<u32>,
}

/// A message (or sticker) of the group.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupMessage<S> {
    /// Its text: a text message's body, an attachment's caption (empty without one).
    pub text: String,
    /// Its HTML body (or caption), where links hidden behind text are.
    pub html: Option<String>,
    pub media: Option<GroupMedia<S>>,
}

/// One reaction key and who reacted with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GroupReaction {
    pub key: String,
    pub senders: Vec<String>,
}

/// A timeline event of the discussion group, as far as comments care.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupEvent<S> {
    /// `None` while it's being sent.
    pub event_id: Option<String>,
    pub sender: String,
    /// The sender's name as omnia shows it.
    pub sender_name: String,
    /// The sender's picture (`mxc://`).
    pub sender_avatar: Option<String>,
    /// ms.
    pub timestamp: i64,
    /// For the bridge noise check.
    pub facts: EventContent,
    /// `None` when it isn't a message or sticker (redacted, state, membership...).
    pub message: Option<GroupMessage<S>>,
    /// The event it answers.
    pub in_reply_to: Option<String>,
    /// The root of the thread it's a response in.
    pub thread_root: Option<String>,
    pub reactions: Vec<GroupReaction>,
}

/// The files of a comment, to show and download.
#[derive(Clone, Debug, PartialEq)]
pub struct CommentMedia<S> {
    pub thumbnail: Option<S>,
    pub file: Option<S>,
    pub mime: Option<String>,
    pub file_name: Option<String>,
}

/// A post's comments as collected, with what is needed to answer and react to them and to show their media.
#[derive(Clone, Debug, PartialEq)]
pub struct MatrixCommentsSnapshot<S> {
    pub comments: Comments,
    /// Each comment's Matrix event, by its id.
    pub event_by_id: HashMap<i64, String>,
    pub media_by_id: HashMap<i64, CommentMedia<S>>,
}

static WHITESPACE_RUN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\n\x0B\x0C\r]+").expect("valid regex"));
static PLAIN_URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"https?://[^\s<>()\[\]"']+"#).expect("valid regex"));
static HTML_ANCHOR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<a\s+[^>]*href=["'](https?://[^"']+)["'][^>]*>(.*?)</a>"#).expect("valid regex"));
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]+>").expect("valid regex"));

/// A post's text for comparing it with its copy: trimmed, runs of whitespace as one space.
pub fn normalize_post_text(text: Option<&str>) -> String {
    text.map(|t| WHITESPACE_RUN.replace_all(t.trim(), " ").into_owned()).unwrap_or_default()
}

/// The links of a comment: (text, URL), those hidden behind text in its HTML first, then those written out in the
/// text, each URL once.
pub fn extract_matrix_comment_links(text: &str, html: Option<&str>) -> Vec<(String, String)> {
    let mut links: Vec<(String, String)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |url: String, label: String| {
        if !url.is_empty() && seen.insert(url.clone()) {
            links.push((label, url));
        }
    };
    if let Some(html) = html.filter(|h| !h.trim().is_empty()) {
        for found in HTML_ANCHOR.captures_iter(html) {
            let url = found[1].trim().to_owned();
            let label = HTML_TAG.replace_all(&found[2], "").trim().to_owned();
            add(url.clone(), if label.is_empty() { url } else { label });
        }
    }
    for found in PLAIN_URL.find_iter(text) {
        let url = found.as_str().trim_end_matches(['.', ',', ')', ';', '!', '?']).to_owned();
        add(url.clone(), url);
    }
    links
}

/// The discussion group's copy of the channel post `channel_event_id`, among the group's `events`:
///
/// 1. `explicit_event_id`, which the server gave (`discussion_post.event_id`), if the group has it.
/// 2. An event whose `channel_post.event_id` in `extras` (by event id) is the post.
/// 3. A message sent near `post_timestamp` (ms) whose text, normalized, is the post's: the closest in time.
pub fn find_discussion_post_event_id<S>(
    events: &[GroupEvent<S>],
    channel_event_id: &str,
    post_timestamp: Option<i64>,
    post_text: Option<&str>,
    extras: &HashMap<String, MessageExtras>,
    explicit_event_id: Option<&str>,
) -> Option<String> {
    if let Some(explicit) = explicit_event_id
        && events.iter().any(|e| e.event_id.as_deref() == Some(explicit))
    {
        return Some(explicit.to_owned());
    }
    let by_extras = events.iter().find_map(|e| {
        let id = e.event_id.as_deref()?;
        let post = extras.get(id)?.channel_post.as_ref()?;
        (post.event_id.as_deref() == Some(channel_event_id)).then(|| id.to_owned())
    });
    if by_extras.is_some() {
        return by_extras;
    }
    let needle = normalize_post_text(post_text);
    let post_timestamp = post_timestamp?;
    if needle.is_empty() {
        return None;
    }
    events
        .iter()
        .filter(|e| {
            e.event_id.is_some()
                && e.message.as_ref().is_some_and(|m| normalize_post_text(Some(&m.text)) == needle)
                && (post_timestamp - MATCH_BEFORE_MS..=post_timestamp + MATCH_AFTER_MS).contains(&e.timestamp)
        })
        // The first of equally close ones, like Kotlin's `minByOrNull`.
        .min_by_key(|e| (e.timestamp - post_timestamp).abs())
        .and_then(|e| e.event_id.clone())
}

/// The comments of the post whose copy is `root_event_id`, among the group's `events` (oldest first, as the timeline
/// has them): direct replies to the copy, replies to those comments, and thread responses rooted at the copy.
pub fn collect_matrix_comments<S: Clone>(
    events: &[GroupEvent<S>],
    root_event_id: &str,
    my_user_id: &str,
    post_link: Option<&str>,
) -> MatrixCommentsSnapshot<S> {
    let mut included: HashSet<&str> = HashSet::new();
    let mut comments = Vec::new();
    let mut event_by_id = HashMap::new();
    let mut media_by_id = HashMap::new();

    for ev in events {
        let Some(event_id) = ev.event_id.as_deref() else { continue };
        if event_id == root_event_id {
            continue;
        }
        let Some(message) = &ev.message else { continue };
        if is_bridge_noise(&ev.sender, &ev.facts, Some(event_id)) {
            continue;
        }
        let parent = ev.in_reply_to.as_deref();
        let in_tree = parent == Some(root_event_id)
            || parent.is_some_and(|p| included.contains(p))
            || ev.thread_root.as_deref() == Some(root_event_id);
        if !in_tree {
            continue;
        }

        included.insert(event_id);
        let id = matrix_comment_id(event_id);
        event_by_id.insert(id, event_id.to_owned());
        let reply_to = parent.filter(|p| *p != root_event_id && included.contains(p)).map(matrix_comment_id);

        let (media_name, has_thumb, thumbnail) = match &message.media {
            Some(m) => match m.kind {
                MediaKind::Photo | MediaKind::Sticker => (Some(m.kind.name()), true, m.thumbnail.clone().or_else(|| m.source.clone())),
                MediaKind::Video => (Some(m.kind.name()), m.thumbnail.is_some(), m.thumbnail.clone()),
                MediaKind::Voice | MediaKind::File => (Some(m.kind.name()), false, None),
            },
            None => (None, false, None),
        };
        if let Some(m) = &message.media
            && (thumbnail.is_some() || m.source.is_some())
        {
            media_by_id.insert(
                id,
                CommentMedia { thumbnail, file: m.source.clone(), mime: m.mime.clone(), file_name: m.file_name.clone() },
            );
        }

        let mut reactions: Vec<(String, u32)> = ev
            .reactions
            .iter()
            .filter(|r| !r.senders.is_empty())
            .map(|r| (r.key.clone(), u32::try_from(r.senders.len()).unwrap_or(u32::MAX)))
            .collect();
        reactions.sort_by_key(|r| std::cmp::Reverse(r.1));
        let chosen = ev.reactions.iter().filter(|r| r.senders.iter().any(|s| s == my_user_id)).map(|r| r.key.clone()).collect();

        comments.push(Comment {
            id,
            sender: ev.sender_name.clone(),
            text: message.text.clone(),
            timestamp: ev.timestamp,
            links: extract_matrix_comment_links(&message.text, message.html.as_deref()),
            media: media_name.map(str::to_owned),
            link: post_link.map(str::to_owned),
            sender_peer: Some(match &ev.sender_avatar {
                Some(avatar) => format!("{MATRIX_AVATAR_PREFIX}{avatar}"),
                None => ev.sender.clone(),
            }),
            reply_to,
            has_thumb,
            reactions,
            duration: message.media.as_ref().and_then(|m| m.duration),
            mime: message.media.as_ref().and_then(|m| m.mime.clone()),
            size: message.media.as_ref().and_then(|m| m.size),
            file_name: message.media.as_ref().and_then(|m| m.file_name.clone()),
            chosen,
        });
    }

    MatrixCommentsSnapshot {
        comments: Comments {
            total: u32::try_from(comments.len()).unwrap_or(u32::MAX),
            link: post_link.map(str::to_owned),
            comments,
            live: true,
        },
        event_by_id,
        media_by_id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::event_facts::MessageFacts;
    use crate::omnia::telegram_extras::ChannelPost;

    const ME: &str = "@me:server";

    fn event(id: &str, timestamp: i64, text: &str) -> GroupEvent<String> {
        GroupEvent {
            event_id: Some(id.to_owned()),
            sender: "@someone:server".to_owned(),
            sender_name: "someone".to_owned(),
            sender_avatar: None,
            timestamp,
            facts: EventContent::Message(MessageFacts::text(text)),
            message: Some(GroupMessage { text: text.to_owned(), html: None, media: None }),
            in_reply_to: None,
            thread_root: None,
            reactions: Vec::new(),
        }
    }

    fn extras_pointing_at(channel_event: &str) -> MessageExtras {
        MessageExtras {
            channel_post: Some(ChannelPost { room: Some("!chan:s".into()), event_id: Some(channel_event.into()), link: None }),
            ..MessageExtras::default()
        }
    }

    #[test]
    fn comment_ids_are_the_phones_fnv_1a_hash() {
        // The empty string hashes to the offset basis, which is positive once the sign bit is masked.
        assert_eq!(matrix_comment_id(""), 0x4bf2_9ce4_8422_2325);
        // FNV-1a of "a": (offset ^ 0x61) * prime.
        assert_eq!(matrix_comment_id("a"), (0xaf63_dc4c_8601_ec8c_u64 & i64::MAX as u64) as i64);
        assert_eq!(matrix_comment_id("$c1"), matrix_comment_id("$c1"));
        assert_ne!(matrix_comment_id("$c1"), matrix_comment_id("$c2"));
        for id in ["$a", "$post:server", "$ü", "$😀"] {
            assert!(matrix_comment_id(id) > 0, "{id}");
        }
    }

    #[test]
    fn post_text_is_trimmed_and_its_whitespace_collapsed() {
        assert_eq!(normalize_post_text(Some("  Hello \n\t world  ")), "Hello world");
        assert_eq!(normalize_post_text(Some("   ")), "");
        assert_eq!(normalize_post_text(None), "");
    }

    #[test]
    fn links_come_from_the_html_then_the_text_each_url_once() {
        let links = extract_matrix_comment_links(
            "Check https://example.com, and (https://b.example/x). https://example.com again http://c.example/y!",
            Some(r#"Check <a href="https://example.com"><b>this</b> link</a> <a href='https://d.example'></a>"#),
        );
        assert_eq!(
            links,
            vec![
                ("this link".to_owned(), "https://example.com".to_owned()),
                ("https://d.example".to_owned(), "https://d.example".to_owned()),
                ("https://b.example/x".to_owned(), "https://b.example/x".to_owned()),
                ("http://c.example/y".to_owned(), "http://c.example/y".to_owned()),
            ]
        );
        assert!(extract_matrix_comment_links("no links, only ftp://x", Some("  ")).is_empty());
    }

    #[test]
    fn the_posts_copy_is_found_by_explicit_id_then_extras_then_time_and_text() {
        let forwarded1 = event("$fwd1", 1_005_000, "Hello  world");
        let forwarded2 = event("$fwd2", 1_002_000, "Different");
        let events = [forwarded1, forwarded2];

        // 1. The server's id wins when the group has it.
        assert_eq!(
            find_discussion_post_event_id(&events, "$chan1", Some(1_000_000), Some("Hello world"), &HashMap::new(), Some("$fwd2")).as_deref(),
            Some("$fwd2")
        );
        // ...and is ignored when it doesn't.
        assert_eq!(
            find_discussion_post_event_id(&events, "$chan1", Some(1_000_000), Some("Hello world"), &HashMap::new(), Some("$nope")).as_deref(),
            Some("$fwd1")
        );

        // 2. An event whose channel post is this one wins over the text match.
        let extras = HashMap::from([("$fwd2".to_owned(), extras_pointing_at("$chan1"))]);
        assert_eq!(
            find_discussion_post_event_id(&events, "$chan1", Some(1_000_000), Some("Hello world"), &extras, None).as_deref(),
            Some("$fwd2")
        );
        let other_post = HashMap::from([("$fwd2".to_owned(), extras_pointing_at("$chan2"))]);
        assert_eq!(
            find_discussion_post_event_id(&events, "$chan1", Some(1_000_000), Some("Hello world"), &other_post, None).as_deref(),
            Some("$fwd1")
        );

        // 3. The normalized text, sent near the post.
        assert_eq!(
            find_discussion_post_event_id(&events, "$chan1", Some(1_000_000), Some("Hello world"), &HashMap::new(), None).as_deref(),
            Some("$fwd1")
        );
    }

    #[test]
    fn a_text_match_must_be_near_the_post_in_time_and_closest() {
        let events = [
            event("$early", 1_000_000 - MATCH_BEFORE_MS - 1, "Same"),
            event("$late", 1_000_000 + MATCH_AFTER_MS + 1, "Same"),
            event("$far", 1_000_000 + 60_000, "Same"),
            event("$near", 1_000_000 + 3_000, "Same"),
        ];
        let find = |ts, text| find_discussion_post_event_id(&events, "$c", ts, text, &HashMap::new(), None);
        assert_eq!(find(Some(1_000_000), Some(" Same ")).as_deref(), Some("$near"));
        assert_eq!(find(Some(5_000_000), Some("Same")), None);
        assert_eq!(find(None, Some("Same")), None);
        assert_eq!(find(Some(1_000_000), Some("  ")), None);
        assert_eq!(find(Some(1_000_000), None), None);
        // A message still being sent can't be the copy.
        let mut sending = event("$x", 1_000_000, "Same");
        sending.event_id = None;
        assert_eq!(find_discussion_post_event_id(&[sending], "$c", Some(1_000_000), Some("Same"), &HashMap::new(), None), None);
    }

    fn photo(source: &str, thumbnail: Option<&str>) -> GroupMedia<String> {
        GroupMedia {
            kind: MediaKind::Photo,
            source: Some(source.to_owned()),
            thumbnail: thumbnail.map(str::to_owned),
            mime: Some("image/jpeg".into()),
            size: Some(4096),
            file_name: Some("photo.jpg".into()),
            duration: None,
        }
    }

    #[test]
    fn comments_are_the_reply_tree_thread_responses_media_links_and_reactions() {
        let root = "$post";
        let post = event(root, 1_000, "Post");
        let mut c1 = event("$c1", 2_000, "Check https://example.com");
        c1.sender = "@telegram_1:server".into();
        c1.sender_name = "Alice".into();
        c1.sender_avatar = Some("mxc://s/alice".into());
        c1.in_reply_to = Some(root.into());
        c1.message.as_mut().unwrap().html = Some(r#"Check <a href="https://example.com">this link</a>"#.into());
        c1.reactions = vec![GroupReaction { key: "👍".into(), senders: vec![ME.into(), "@telegram_2:server".into()] }];

        let mut c2 = event("$c2", 3_000, "photo.jpg");
        c2.sender = "@telegram_2:server".into();
        c2.sender_name = "Bob".into();
        c2.in_reply_to = Some("$c1".into());
        c2.message = Some(GroupMessage { text: "Nice pic".into(), html: None, media: Some(photo("mxc://s/photo", Some("mxc://s/thumb"))) });

        let mut c3 = event("$c3", 4_000, "Thread reply");
        c3.sender = "@telegram_3:server".into();
        c3.sender_name = "Cara".into();
        c3.thread_root = Some(root.into());

        let mut redacted = event("$red", 4_500, "");
        redacted.message = None;
        redacted.thread_root = Some(root.into());
        let unrelated = event("$other", 5_000, "Unrelated chat message");

        let snapshot = collect_matrix_comments(
            &[post, c1, c2, c3, redacted, unrelated],
            root,
            ME,
            Some("tg://privatepost?channel=1&post=2"),
        );

        assert_eq!(snapshot.comments.total, 3);
        assert!(snapshot.comments.live);
        assert_eq!(snapshot.comments.link.as_deref(), Some("tg://privatepost?channel=1&post=2"));
        let list = &snapshot.comments.comments;
        assert_eq!(list.iter().map(|c| c.sender.as_str()).collect::<Vec<_>>(), ["Alice", "Bob", "Cara"]);

        // A direct reply to the post: no `reply_to`, a Matrix avatar, the HTML's link, reactions and the user's own.
        assert_eq!(list[0].reply_to, None);
        assert_eq!(list[0].sender_peer.as_deref(), Some("mxc:mxc://s/alice"));
        assert_eq!(list[0].links, vec![("this link".to_owned(), "https://example.com".to_owned())]);
        assert_eq!(list[0].reactions, vec![("👍".to_owned(), 2)]);
        assert_eq!(list[0].chosen, ["👍"]);
        assert_eq!(list[0].timestamp, 2_000);

        // An answer to a comment: a photo with its caption.
        assert_eq!(list[1].reply_to, Some(list[0].id));
        assert_eq!(list[1].media.as_deref(), Some("photo"));
        assert!(list[1].has_thumb);
        assert_eq!(list[1].text, "Nice pic");
        assert_eq!(list[1].sender_peer.as_deref(), Some("@telegram_2:server"));
        assert_eq!((list[1].mime.as_deref(), list[1].size, list[1].file_name.as_deref()), (Some("image/jpeg"), Some(4096), Some("photo.jpg")));
        let media = &snapshot.media_by_id[&list[1].id];
        assert_eq!(media.thumbnail.as_deref(), Some("mxc://s/thumb"));
        assert_eq!(media.file.as_deref(), Some("mxc://s/photo"));

        // A thread response rooted at the post.
        assert_eq!(list[2].reply_to, None);
        assert_eq!(list[2].text, "Thread reply");

        assert_eq!(snapshot.event_by_id[&list[0].id], "$c1");
        assert_eq!(snapshot.event_by_id[&list[1].id], "$c2");
        assert_eq!(snapshot.event_by_id[&list[2].id], "$c3");
        assert_eq!(snapshot.event_by_id.len(), 3);
        assert_eq!(snapshot.media_by_id.len(), 1);
    }

    #[test]
    fn media_kinds_map_to_what_the_comments_pane_draws() {
        let root = "$post";
        let media = |id: &str, kind, source: Option<&str>, thumbnail: Option<&str>, duration| {
            let mut ev = event(id, 2_000, "");
            ev.in_reply_to = Some(root.into());
            ev.message = Some(GroupMessage {
                text: String::new(),
                html: None,
                media: Some(GroupMedia {
                    kind,
                    source: source.map(str::to_owned),
                    thumbnail: thumbnail.map(str::to_owned),
                    mime: None,
                    size: None,
                    file_name: None,
                    duration,
                }),
            });
            ev
        };
        let snapshot = collect_matrix_comments(
            &[
                media("$sticker", MediaKind::Sticker, Some("mxc://s/st"), None, None),
                media("$video", MediaKind::Video, Some("mxc://s/v"), Some("mxc://s/vt"), Some(12)),
                media("$video2", MediaKind::Video, Some("mxc://s/v2"), None, None),
                media("$voice", MediaKind::Voice, Some("mxc://s/a"), None, Some(5)),
                media("$file", MediaKind::File, Some("mxc://s/f"), None, None),
            ],
            root,
            ME,
            None,
        );
        let by = |id: &str| snapshot.comments.comments.iter().find(|c| c.id == matrix_comment_id(id)).unwrap();
        assert_eq!((by("$sticker").media.as_deref(), by("$sticker").has_thumb), (Some("sticker"), true));
        assert_eq!(snapshot.media_by_id[&matrix_comment_id("$sticker")].thumbnail.as_deref(), Some("mxc://s/st"));
        assert_eq!((by("$video").media.as_deref(), by("$video").has_thumb, by("$video").duration), (Some("video"), true, Some(12)));
        assert_eq!(snapshot.media_by_id[&matrix_comment_id("$video")].thumbnail.as_deref(), Some("mxc://s/vt"));
        assert!(!by("$video2").has_thumb);
        assert_eq!(snapshot.media_by_id[&matrix_comment_id("$video2")].thumbnail, None);
        assert_eq!((by("$voice").media.as_deref(), by("$voice").has_thumb, by("$voice").duration), (Some("voice"), false, Some(5)));
        assert_eq!(by("$file").media.as_deref(), Some("file"));
        assert_eq!(snapshot.media_by_id[&matrix_comment_id("$file")].file.as_deref(), Some("mxc://s/f"));
    }

    #[test]
    fn bridge_noise_and_messages_still_sending_are_not_comments() {
        let root = "$post";
        let mut notice = event("$n", 2_000, "State update for +61400000000: CONNECTED");
        notice.sender = "@telegrambot:example.com".into();
        notice.facts = EventContent::Message(MessageFacts::notice("State update for +61400000000: CONNECTED"));
        notice.in_reply_to = Some(root.into());
        let mut sending = event("$s", 3_000, "Sending");
        sending.event_id = None;
        sending.in_reply_to = Some(root.into());
        let mut real = event("$r", 4_000, "Hi");
        real.in_reply_to = Some(root.into());
        let snapshot = collect_matrix_comments(&[notice, sending, real], root, ME, None);
        assert_eq!(snapshot.comments.comments.iter().map(|c| c.text.as_str()).collect::<Vec<_>>(), ["Hi"]);
    }

    #[test]
    fn reactions_are_counted_most_first_and_the_users_own_are_chosen() {
        let root = "$post";
        let mut ev = event("$c", 2_000, "Hi");
        ev.in_reply_to = Some(root.into());
        ev.reactions = vec![
            GroupReaction { key: "❤".into(), senders: vec!["@a:s".into()] },
            GroupReaction { key: "🔥".into(), senders: vec!["@a:s".into(), ME.into(), "@b:s".into()] },
            GroupReaction { key: "😢".into(), senders: Vec::new() },
            GroupReaction { key: "👍".into(), senders: vec![ME.into(), "@b:s".into()] },
        ];
        let snapshot = collect_matrix_comments(&[ev], root, ME, None);
        let c = &snapshot.comments.comments[0];
        assert_eq!(c.reactions, vec![("🔥".to_owned(), 3), ("👍".to_owned(), 2), ("❤".to_owned(), 1)]);
        assert_eq!(c.chosen, ["🔥", "👍"]);
    }
}
