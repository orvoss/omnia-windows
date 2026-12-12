//! Port of omnia-android's `OmniaLinkPreviews` (its pure parts): the link preview cards in a chat bubble. The mautrix
//! bridges send a preview with the message as `com.beeper.linkpreviews`; a message without that key gets one asked of the
//! homeserver (`matrix/links.rs`), for its first link.

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

use super::reels::reel_url_in;

/// The content key the bridges put their previews under.
pub const BEEPER_PREVIEWS_KEY: &str = "com.beeper.linkpreviews";

/// How long a failed ask (including the server having no previews) waits before the server is asked again.
pub const FAILURE_RETRY_MS: i64 = 10 * 60 * 1000;

/// A preview a bridge sent with a message.
#[derive(Clone, Debug, PartialEq)]
pub struct BridgePreview {
    /// The link the preview is of.
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    /// The image's `mxc://` URL.
    pub image: Option<String>,
    pub image_width: Option<u64>,
    pub image_height: Option<u64>,
    /// An encrypted image's `EncryptedFile` (`beeper:image:encryption`).
    pub image_encryption: Option<Value>,
}

/// The previews in an event's JSON: `None` when the event has no `com.beeper.linkpreviews` (ask the server), an empty list
/// when the sender chose no preview (show none), else the bridge's previews that have a title or description.
pub fn link_previews_in(event_json: Option<&str>) -> Option<Vec<BridgePreview>> {
    let json = event_json.filter(|j| j.contains(BEEPER_PREVIEWS_KEY))?;
    let event: Value = serde_json::from_str(json).ok()?;
    let array = event.get("content")?.get(BEEPER_PREVIEWS_KEY)?.as_array()?;
    Some(array.iter().filter_map(bridge_preview).collect())
}

fn bridge_preview(preview: &Value) -> Option<BridgePreview> {
    let url = text(preview, "matched_url").or_else(|| text(preview, "og:url"))?;
    if is_permalink(&url) {
        return None;
    }
    let encryption = preview.get("beeper:image:encryption").filter(|e| e.is_object());
    let title = text(preview, "og:title");
    let description = text(preview, "og:description");
    if title.is_none() && description.is_none() {
        return None;
    }
    let image = text(preview, "og:image").or_else(|| encryption.and_then(|e| text(e, "url"))).filter(|i| i.starts_with("mxc://"));
    Some(BridgePreview {
        url,
        title,
        description,
        site_name: text(preview, "og:site_name"),
        image_width: number(preview, "og:image:width").filter(|_| image.is_some()),
        image_height: number(preview, "og:image:height").filter(|_| image.is_some()),
        image_encryption: encryption.cloned().filter(|_| image.is_some()),
        image,
    })
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn number(value: &Value, key: &str) -> Option<u64> {
    let n = value.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))?;
    (n >= 1.0).then_some(n as u64)
}

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)https?://[^\s<>"]+"#).expect("valid regex"));

/// The link of `text` to preview: its first http(s) link, or `None` when there is none, when that is a matrix.to
/// permalink, or when the message is a reel (shown as a video).
pub fn preview_url_in(text: Option<&str>) -> Option<String> {
    let text = text.filter(|t| !t.is_empty())?;
    if reel_url_in(Some(text)).is_some() {
        return None;
    }
    let found = LINK.find(text)?.as_str().trim_end_matches(['.', ',', ';', '!', '?', ':', ')', ']', '\'']);
    (!is_permalink(found) && host_of(found).is_some()).then(|| found.to_owned())
}

/// Whether `url` is a matrix.to permalink or a `matrix:` URI: opened in omnia, not previewed.
pub fn is_permalink(url: &str) -> bool {
    url.get(..7).is_some_and(|p| p.eq_ignore_ascii_case("matrix:")) || host_of(url).as_deref() == Some("matrix.to")
}

/// The host of an http(s) `url`, lower case without "www.", or `None`.
pub fn host_of(url: &str) -> Option<String> {
    let rest = url.get(..8).filter(|p| p.eq_ignore_ascii_case("https://")).map(|_| &url[8..]).or_else(|| {
        url.get(..7).filter(|p| p.eq_ignore_ascii_case("http://")).map(|_| &url[7..])
    })?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let authority = authority.rsplit('@').next()?;
    let host = authority.rsplit_once(':').filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit())).map_or(authority, |(h, _)| h);
    let host = host.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_owned())
}

/// Whether a cached answer asked at `asked_at` is still good at `now` (both ms): answers always, failures
/// ([`FAILURE_RETRY_MS`] later they're asked again).
pub fn cached_answer_holds(found: bool, asked_at: i64, now: i64) -> bool {
    found || now - asked_at < FAILURE_RETRY_MS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(previews: Option<&str>) -> String {
        let extra = previews.map(|p| format!(r#","com.beeper.linkpreviews":{p}"#)).unwrap_or_default();
        format!(r#"{{"type":"m.room.message","content":{{"msgtype":"m.text","body":"see https://example.com/a"{extra}}}}}"#)
    }

    #[test]
    fn a_bridges_preview_is_read() {
        let json = event(Some(
            r#"[{"matched_url":"https://example.com/a","og:url":"https://example.com/a","og:title":"Title","og:description":"About",
            "og:image":"mxc://example.com/img","og:image:width":1200,"og:image:height":630,"og:image:type":"image/jpeg",
            "matrix:image:size":12345}]"#,
        ));
        let previews = link_previews_in(Some(&json)).unwrap();
        let preview = &previews[0];
        assert_eq!(previews.len(), 1);
        assert_eq!(preview.url, "https://example.com/a");
        assert_eq!(preview.title.as_deref(), Some("Title"));
        assert_eq!(preview.description.as_deref(), Some("About"));
        assert_eq!(preview.image.as_deref(), Some("mxc://example.com/img"));
        assert_eq!((preview.image_width, preview.image_height), (Some(1200), Some(630)));
        assert_eq!(preview.image_encryption, None);
    }

    #[test]
    fn an_empty_list_means_no_preview_a_missing_key_means_ask_the_server() {
        assert_eq!(link_previews_in(Some(&event(Some("[]")))), Some(vec![]));
        assert_eq!(link_previews_in(Some(&event(None))), None);
        assert_eq!(link_previews_in(None), None);
        assert_eq!(link_previews_in(Some("not json com.beeper.linkpreviews")), None);
    }

    #[test]
    fn an_encrypted_image_keeps_its_file_json() {
        let json = event(Some(
            r#"[{"matched_url":"https://example.com/a","og:title":"T",
            "beeper:image:encryption":{"url":"mxc://example.com/enc","key":{"k":"abc"},"iv":"iv","hashes":{"sha256":"h"},"v":"v2"}}]"#,
        ));
        let previews = link_previews_in(Some(&json)).unwrap();
        assert_eq!(previews[0].image.as_deref(), Some("mxc://example.com/enc"));
        assert_eq!(previews[0].image_encryption.as_ref().unwrap()["iv"], "iv");
    }

    #[test]
    fn a_preview_with_no_title_or_description_is_dropped_and_an_image_that_is_not_mxc_is_ignored() {
        let none = event(Some(r#"[{"matched_url":"https://example.com/a","og:image":"mxc://x/y"}]"#));
        assert_eq!(link_previews_in(Some(&none)), Some(vec![]));
        let web = event(Some(r#"[{"matched_url":"https://example.com/a","og:title":"T","og:image":"https://x/y.png"}]"#));
        assert_eq!(link_previews_in(Some(&web)).unwrap()[0].image, None);
    }

    #[test]
    fn a_previews_of_a_permalink_is_dropped() {
        let json = event(Some(r#"[{"matched_url":"https://matrix.to/#/!r:s/$e","og:title":"T"}]"#));
        assert_eq!(link_previews_in(Some(&json)), Some(vec![]));
    }

    #[test]
    fn the_first_link_is_picked_trimmed_of_punctuation() {
        assert_eq!(preview_url_in(Some("look at https://example.com/a?b=1, and https://other.com")).as_deref(), Some("https://example.com/a?b=1"));
        assert_eq!(preview_url_in(Some("(see https://example.com/a).")).as_deref(), Some("https://example.com/a"));
        assert_eq!(preview_url_in(Some("HTTP://Example.com")).as_deref(), Some("HTTP://Example.com"));
    }

    #[test]
    fn no_link_permalinks_and_reels_give_no_preview() {
        assert_eq!(preview_url_in(Some("no link here, example.com")), None);
        assert_eq!(preview_url_in(None), None);
        assert_eq!(preview_url_in(Some("https://matrix.to/#/!room:server/$event")), None);
        assert_eq!(preview_url_in(Some("https://www.instagram.com/reel/ABC123/")), None);
        assert_eq!(preview_url_in(Some("ftp://example.com/file")), None);
        assert!(is_permalink("matrix:roomid/abc"));
        assert!(!is_permalink("https://example.com"));
    }

    #[test]
    fn hosts_lose_www() {
        assert_eq!(host_of("https://www.Example.com/a").as_deref(), Some("example.com"));
        assert_eq!(host_of("https://example.com:8448/a").as_deref(), Some("example.com"));
        assert_eq!(host_of("not a url"), None);
    }

    #[test]
    fn failures_are_asked_again_after_ten_minutes_answers_are_kept() {
        assert!(cached_answer_holds(true, 0, 24 * 60 * 60 * 1000));
        assert!(cached_answer_holds(false, 0, FAILURE_RETRY_MS - 1));
        assert!(!cached_answer_holds(false, 0, FAILURE_RETRY_MS));
    }
}
