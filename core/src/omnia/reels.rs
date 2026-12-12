//! Port of omnia-android's `OmniaReels`: shared reels.
//!
//! The Instagram and Messenger bridges (both mautrix-meta) send a shared reel as a link: in the text, or as the caption
//! of its preview image. A reel they didn't fetch (every backfilled one) comes as that image marked
//! `com.beeper.unresolved_media`; asked through omnia-server's `provision` service (`v3/resolve_media`), the bridge
//! fetches it with its logged-in account and edits the message into the reel's video. Instagram gives reels to nobody
//! who isn't logged in, so a bare link isn't played: it opens in the browser.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::network::Network;

static INSTAGRAM_REEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)https?://(?:(?:www|m)\.)?instagram\.com/(?:share/[A-Za-z0-9_-]+|(?:[A-Za-z0-9_.]+/)?(?:reels?|p|tv)/[A-Za-z0-9_-]+)[^\s<>"')\[\]]*"#,
    )
    .expect("a valid pattern")
});

static FACEBOOK_REEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)https?://(?:(?:www|m|web)\.)?facebook\.com/(?:(?:reels?/|share/[rv]/|[^\s/<>"')\[\]?#]+/videos/)[^\s/<>"')\[\]?#]+|watch/?\?[^\s<>"')\[\]#]+)[^\s<>"')\[\]]*|https?://fb\.watch/[^\s/<>"')\[\]?#]+[^\s<>"')\[\]]*"#,
    )
    .expect("a valid pattern")
});

/// Chat list preview text for a shared reel when the list doesn't name its sender before it (a DM).
pub const REEL_PREVIEW_DM: &str = "Sent you a reel";
/// Chat list preview text for a shared reel when the list names its sender before it ("You: ", "Alice: ").
pub const REEL_PREVIEW_NAMED: &str = "Sent a reel";

/// The content key of a reel the bridge didn't fetch.
pub const UNRESOLVED_MEDIA_KEY: &str = "com.beeper.unresolved_media";

/// The content key a bridge puts on an edit the app shouldn't mark "(edited)" (the reel's video replacing its preview).
pub const DONT_RENDER_EDITED_KEY: &str = "com.beeper.dont_render_edited";

const TRAILING_PUNCT: [char; 5] = ['.', ',', ';', '!', '?'];

fn trim_url(url: &str) -> &str {
    url.trim_end_matches(TRAILING_PUNCT)
}

/// Rejects incomplete or non-reel `/share/` paths such as `/share/reel/` or `/share/stories/alice/123`.
fn valid_instagram_url(url: &str) -> bool {
    let trimmed = trim_url(url);
    let lower = trimmed.split(['?', '#']).next().unwrap_or(trimmed).to_ascii_lowercase();
    let Some(after_host) = lower.find("instagram.com/") else { return false };
    let rest = &lower[after_host + "instagram.com/".len()..];
    let mut segs = rest.split('/').filter(|s| !s.is_empty());
    let Some(first) = segs.next() else { return false };
    if first != "share" {
        return true;
    }
    match (segs.next(), segs.next(), segs.next()) {
        // /share/reel/<id>, /share/reels/<id>, /share/p/<id>, /share/tv/<id>
        (Some("reel" | "reels" | "p" | "tv"), Some(_), None) => true,
        // /share/<opaque-code> (not a bare kind segment or non-reel share category)
        (Some(code), None, None)
            if !matches!(code, "reel" | "reels" | "p" | "tv" | "stories" | "story" | "profile" | "live" | "channel") =>
        {
            true
        }
        _ => false,
    }
}

/// Rejects punctuation-only or query-only Facebook matches after trimming trailing sentence punctuation.
fn valid_facebook_url(url: &str) -> bool {
    let lower = trim_url(url).to_ascii_lowercase();
    if let Some(after) = lower.find("fb.watch/").map(|i| &lower[i + "fb.watch/".len()..]) {
        return !after.split(['/', '?', '#']).next().unwrap_or("").is_empty();
    }
    let Some(after) = lower.find("facebook.com/").map(|i| &lower[i + "facebook.com/".len()..]) else {
        return false;
    };
    let (path, query) = match after.split_once('?') {
        Some((p, q)) => (p, Some(q.split('#').next().unwrap_or(q))),
        None => (after.split('#').next().unwrap_or(after), None),
    };
    let mut segs = path.split('/').filter(|s| !s.is_empty());
    match (segs.next(), segs.next(), segs.next()) {
        (Some("reel" | "reels"), Some(id), _) => !id.is_empty(),
        (Some("share"), Some("r" | "v"), Some(id)) => !id.is_empty(),
        (Some("watch"), None, _) => query.is_some_and(|q| !q.is_empty()),
        (Some(_), Some("videos"), Some(id)) => !id.is_empty(),
        _ => false,
    }
}

fn find_instagram_reel(text: &str) -> Option<regex::Match<'_>> {
    INSTAGRAM_REEL.find_iter(text).find(|m| valid_instagram_url(m.as_str()))
}

fn find_facebook_reel(text: &str) -> Option<regex::Match<'_>> {
    FACEBOOK_REEL.find_iter(text).find(|m| valid_facebook_url(m.as_str()))
}

/// The first Instagram reel or post link, or Facebook reel or video link, in `text`.
pub fn reel_url_in(text: Option<&str>) -> Option<String> {
    let text = text.filter(|t| !t.is_empty())?;
    let found = [find_instagram_reel(text), find_facebook_reel(text)].into_iter().flatten().min_by_key(|m| m.start())?;
    Some(trim_url(found.as_str()).to_owned())
}

/// Whether `text` is nothing but reel links: then a reel's preview shows no caption. The Instagram bridge writes its
/// link as "<link> (<link>?igsh=...)" or Markdown "[<link>](<link>?igsh=...)" (the HTML link's text, then its target).
pub fn is_only_reel_link(text: Option<&str>) -> bool {
    let Some(text) = text else { return false };
    let mut rest = text.trim().to_owned();
    if reel_url_in(Some(&rest)).is_none() {
        return false;
    }
    while let Some(url) = reel_url_in(Some(&rest)) {
        rest = rest.replacen(&url, " ", 1);
    }
    rest.chars().all(|c| c.is_whitespace() || "()[]/<>".contains(c) || INVISIBLE.contains(&c))
}

/// Whether `text` starts with a reel link (ignoring leading whitespace, invisible characters and link wrappers like `[`).
pub fn starts_with_reel_link(text: &str) -> bool {
    let trimmed = text.trim_start_matches(|c: char| c.is_whitespace() || "([<".contains(c) || INVISIBLE.contains(&c));
    [find_instagram_reel(trimmed), find_facebook_reel(trimmed)].into_iter().flatten().any(|m| m.start() == 0)
}

/// Characters that take no space when shown: zero-width spaces and joiners, and the byte-order mark.
const INVISIBLE: [char; 7] = ['\u{200B}', '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{2060}', '\u{FEFF}'];

static MX_REPLY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<mx-reply\b[^>]*>.*?</mx-reply>").expect("a valid pattern"));
static HTML_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("a valid pattern"));

/// Plain text with Matrix's legacy reply fallback (leading `> ...` lines) removed.
pub fn strip_reply_fallback(body: &str) -> &str {
    if !body.starts_with("> ") {
        return body;
    }
    let mut rest = body;
    while rest.starts_with('>') {
        match rest.find('\n') {
            Some(nl) => rest = &rest[nl + 1..],
            None => return "",
        }
    }
    rest.trim_start_matches(['\r', '\n'])
}

/// Visible text of an HTML `formatted_body`, without Matrix's `<mx-reply>` fallback or tags.
pub fn html_text(html: &str) -> String {
    let without_reply = MX_REPLY.replace_all(html, " ");
    HTML_TAG
        .replace_all(&without_reply, " ")
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

/// Whether a reel's caption, as the bubble would show it, is nothing but reel links. The HTML (what's drawn when the
/// bridge sends one) is checked as well as the plain text, which can carry more than is shown.
pub fn caption_is_only_reel_link(caption: Option<&str>, caption_html: Option<&str>) -> bool {
    if is_only_reel_link(caption) {
        return true;
    }
    let Some(html) = caption_html else { return false };
    is_only_reel_link(Some(&html_text(html)))
}

/// Whether `reel_url` is an Instagram link (else Facebook).
pub fn is_instagram_reel(reel_url: &str) -> bool {
    find_instagram_reel(reel_url).is_some()
}

/// The `com.beeper.unresolved_media` object of an event's JSON, or `None`.
pub fn unresolved_media_in(event_json: Option<&str>) -> Option<Value> {
    let json = event_json.filter(|j| j.contains(UNRESOLVED_MEDIA_KEY))?;
    let event: Value = serde_json::from_str(json).ok()?;
    event.get("content")?.get(UNRESOLVED_MEDIA_KEY).filter(|v| v.is_object()).cloned()
}

/// Whether an edit's JSON asks not to be marked "(edited)".
pub fn hides_edit_mark(edit_json: Option<&str>) -> bool {
    let Some(json) = edit_json.filter(|j| j.contains(DONT_RENDER_EDITED_KEY)) else { return false };
    serde_json::from_str::<Value>(json).ok().is_some_and(|event| {
        let content = event.get("content");
        let flag = |c: Option<&Value>| c.and_then(|c| c.get(DONT_RENDER_EDITED_KEY)).and_then(Value::as_bool) == Some(true);
        flag(content) || flag(content.and_then(|c| c.get("m.new_content")))
    })
}

/// The bridge that sent a reel: the sender's network, else the link's (the user's own messages).
pub fn reel_bridge_of(sender: &str, reel_url: &str) -> &'static str {
    match Network::of_user(sender) {
        Some(Network::Instagram) => Network::Instagram.bridge(),
        Some(Network::Meta) => Network::Meta.bridge(),
        _ if is_instagram_reel(reel_url) => Network::Instagram.bridge(),
        _ => Network::Meta.bridge(),
    }
}

/// Notification text for a shared reel: "<sender> sent you a reel" in a DM, "<sender> sent a reel" in a group.
pub fn reel_notification_text(sender_name: &str, is_dm: bool) -> String {
    if is_dm { format!("{sender_name} sent you a reel") } else { format!("{sender_name} sent a reel") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Option<String> {
        reel_url_in(Some(text))
    }

    #[test]
    fn finds_an_instagram_reel_link_in_text() {
        assert_eq!(url("look https://www.instagram.com/reel/Cabc_123/?igsh=xyz lol").as_deref(), Some("https://www.instagram.com/reel/Cabc_123/?igsh=xyz"));
        assert_eq!(url("https://www.instagram.com/reels/Cabc123/").as_deref(), Some("https://www.instagram.com/reels/Cabc123/"));
        assert_eq!(url("https://www.instagram.com/someone/reel/Cabc123/").as_deref(), Some("https://www.instagram.com/someone/reel/Cabc123/"));
        assert_eq!(url("https://instagram.com/p/Cabc123/").as_deref(), Some("https://instagram.com/p/Cabc123/"));
        // The phone app's share links.
        assert_eq!(url("https://www.instagram.com/share/reel/BAabc_12-x").as_deref(), Some("https://www.instagram.com/share/reel/BAabc_12-x"));
        assert_eq!(url("https://m.instagram.com/share/p/BAabc_12-x/?igsh=1").as_deref(), Some("https://m.instagram.com/share/p/BAabc_12-x/?igsh=1"));
        assert_eq!(url("see https://www.instagram.com/share/_xYz12AB/ ok").as_deref(), Some("https://www.instagram.com/share/_xYz12AB/"));
        assert!(is_instagram_reel("https://www.instagram.com/share/_xYz12AB"));
        // Skips an incomplete share link to find a valid one later in the same message.
        assert_eq!(
            url("https://www.instagram.com/share/reel/ and https://www.instagram.com/reel/Cabc123/").as_deref(),
            Some("https://www.instagram.com/reel/Cabc123/"),
        );
    }

    #[test]
    fn finds_a_facebook_reel_or_video_link() {
        assert_eq!(url("https://www.facebook.com/reel/123456789").as_deref(), Some("https://www.facebook.com/reel/123456789"));
        assert_eq!(url("see https://www.facebook.com/watch/?v=123.").as_deref(), Some("https://www.facebook.com/watch/?v=123"));
        assert_eq!(url("https://www.facebook.com/someone/videos/123/").as_deref(), Some("https://www.facebook.com/someone/videos/123/"));
        assert_eq!(url("https://www.facebook.com/share/r/abc123/").as_deref(), Some("https://www.facebook.com/share/r/abc123/"));
        assert_eq!(url("https://fb.watch/abc123/").as_deref(), Some("https://fb.watch/abc123/"));
    }

    #[test]
    fn other_text_and_links_are_not_reels() {
        assert_eq!(reel_url_in(None), None);
        assert_eq!(url(""), None);
        assert_eq!(url("hello"), None);
        assert_eq!(url("https://www.instagram.com/someone/"), None);
        assert_eq!(url("https://www.instagram.com/share/"), None);
        assert_eq!(url("https://www.instagram.com/share"), None);
        assert_eq!(url("https://www.instagram.com/share/reel/"), None);
        assert_eq!(url("https://www.instagram.com/share/reel."), None);
        assert_eq!(url("https://www.instagram.com/share/p/"), None);
        assert_eq!(url("https://www.instagram.com/share/stories/alice/123"), None);
        assert_eq!(url("https://www.instagram.com/share/profile/alice"), None);
        assert!(!is_instagram_reel("https://www.instagram.com/share/reel/"));
        assert!(!starts_with_reel_link("https://www.instagram.com/share/profile/alice"));
        assert_eq!(url("https://example.com/reel/abc"), None);
        assert_eq!(url("https://www.facebook.com/someone"), None);
        assert_eq!(url("https://www.facebook.com/reel/"), None);
        assert_eq!(url("https://www.facebook.com/reel/."), None);
        assert_eq!(url("https://www.facebook.com/reel/?s=fb_shorts_tab"), None);
        assert_eq!(url("https://www.facebook.com/watch/?"), None);
        assert_eq!(url("https://www.facebook.com/watch/?."), None);
        assert_eq!(url("https://www.facebook.com/share/r/"), None);
        assert_eq!(url("https://www.facebook.com/someone/videos/"), None);
        assert_eq!(url("https://fb.watch/"), None);
        assert_eq!(url("https://fb.watch/!"), None);
        assert!(!starts_with_reel_link("https://www.facebook.com/reel/."));
    }

    #[test]
    fn notification_text_distinguishes_dm_and_group() {
        assert_eq!(reel_notification_text("Sam", true), "Sam sent you a reel");
        assert_eq!(reel_notification_text("Sam", false), "Sam sent a reel");
    }

    #[test]
    fn a_caption_of_only_the_reel_link_hides_including_the_instagram_bridges_form() {
        assert!(is_only_reel_link(Some("https://www.instagram.com/reel/Deuz27hhTDV/")));
        assert!(is_only_reel_link(Some(
            "https://www.instagram.com/reel/Deuz27hhTDV/ (https://www.instagram.com/reel/Deuz27hhTDV/?igsh=abc123)"
        )));
        assert!(is_only_reel_link(Some(
            "[https://www.instagram.com/reel/Deuz27hhTDV/](https://www.instagram.com/reel/Deuz27hhTDV/?igsh=abc123)"
        )));
        assert!(is_only_reel_link(Some("[https://www.instagram.com/reel/Deuz27hhTDV/]")));
        assert_eq!(
            url("[https://www.instagram.com/reel/Deuz27hhTDV/](https://www.instagram.com/reel/Deuz27hhTDV/?igsh=abc123)").as_deref(),
            Some("https://www.instagram.com/reel/Deuz27hhTDV/"),
        );
        assert!(starts_with_reel_link("[https://www.instagram.com/reel/Deuz27hhTDV/](https://www.instagram.com/reel/Deuz27hhTDV/?igsh=abc123)\nCaption"));
        assert!(!starts_with_reel_link("look at this https://www.instagram.com/reel/Deuz27hhTDV/"));
        assert!(!is_only_reel_link(Some("look at this https://www.instagram.com/reel/Deuz27hhTDV/")));
        assert!(!is_only_reel_link(Some("just text")));
        assert!(!is_only_reel_link(None));
    }

    #[test]
    fn a_caption_shown_as_only_the_reel_link_hides() {
        let link = "https://www.instagram.com/reel/Df62a96tFYy/";
        // Zero-width characters around the link.
        assert!(caption_is_only_reel_link(Some(&format!("\u{200B}{link}\u{FEFF}")), None));
        // Plain text with more than is drawn, and HTML of only the link.
        let html = format!(r#"<a href="{link}?igsh=a&amp;b=1">{link}</a>"#);
        assert!(caption_is_only_reel_link(Some(&format!("{link} shared by someone")), Some(&html)));
        // Shown text beside the link still shows.
        let html = format!(r#"look <a href="{link}">{link}</a>"#);
        assert!(!caption_is_only_reel_link(Some(&format!("look {link}")), Some(&html)));
        // Matrix reply fallbacks are stripped before checking.
        let reply_html = format!(r#"<mx-reply><blockquote>quoted text</blockquote></mx-reply><a href="{link}">{link}</a>"#);
        assert!(caption_is_only_reel_link(Some("ignored"), Some(&reply_html)));
        assert_eq!(strip_reply_fallback(&format!("> <@a:s> prev\n> line 2\n\n{link}")), link);
        assert_eq!(strip_reply_fallback("plain text"), "plain text");
        assert!(!caption_is_only_reel_link(Some("just text"), None));
    }

    #[test]
    fn finds_the_bridges_unresolved_media_in_an_event() {
        let json = r#"{"type":"m.room.message","content":{"msgtype":"m.image","body":"x","com.beeper.unresolved_media":{"kind":"permanent","fi.mau.instagram.base_part":{"msgtype":"m.image"}}}}"#;
        assert_eq!(
            unresolved_media_in(Some(json)),
            Some(serde_json::json!({"kind": "permanent", "fi.mau.instagram.base_part": {"msgtype": "m.image"}}))
        );
        assert_eq!(unresolved_media_in(Some(r#"{"content":{"msgtype":"m.image"}}"#)), None);
        assert_eq!(unresolved_media_in(Some("not json com.beeper.unresolved_media")), None);
        assert_eq!(unresolved_media_in(None), None);
    }

    #[test]
    fn the_bridges_reel_edit_isnt_marked_edited() {
        assert!(hides_edit_mark(Some(r#"{"content":{"m.new_content":{"msgtype":"m.video"},"com.beeper.dont_render_edited":true}}"#)));
        assert!(hides_edit_mark(Some(r#"{"content":{"m.new_content":{"msgtype":"m.video","com.beeper.dont_render_edited":true}}}"#)));
        assert!(!hides_edit_mark(Some(r#"{"content":{"m.new_content":{"msgtype":"m.text"}}}"#)));
        assert!(!hides_edit_mark(None));
    }

    #[test]
    fn a_reel_goes_back_to_the_bridge_that_sent_it() {
        assert_eq!(reel_bridge_of("@instagram_123:example.com", "https://www.facebook.com/reel/1"), "instagram");
        assert_eq!(reel_bridge_of("@meta_123:example.com", "https://www.instagram.com/reel/x/"), "meta");
        assert_eq!(reel_bridge_of("@alice:example.com", "https://www.instagram.com/reel/x/"), "instagram");
        assert_eq!(reel_bridge_of("@alice:example.com", "https://www.facebook.com/reel/1"), "meta");
    }
}
