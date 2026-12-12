//! Messenger and Instagram calls, like omnia-android's `OmniaCallLogs`: omnia-server's patched Meta bridges send a call
//! as a notice carrying `fi.mau.meta.call` (`{"media": "audio" | "video", "missed", "group", "ongoing", "title",
//! "subtitle"}`), which the chat draws as Messenger's call card. omnia can't place Meta's calls: Call back opens the
//! chat on the network.

use serde::Serialize;
use serde_json::Value;

use super::network::Network;

pub const CALL_LOG_KEY: &str = "fi.mau.meta.call";

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallLog {
    pub video: bool,
    pub missed: bool,
    pub group: bool,
    pub ongoing: bool,
    /// "Missed video call"; the notice's body when the bridge gave no title.
    pub title: String,
    /// "17:11", "46 secs"; may be empty.
    pub subtitle: String,
    /// Where Call back goes (`call_back_link`).
    pub call_back: String,
    /// The user made the call (their own account sent it): the card offers "Call again", not "Call back".
    pub own: bool,
}

/// The call sent by `sender` in an event's JSON (`{"content": {..., "fi.mau.meta.call": {...}}}`), or `None`.
pub fn call_log_in(event_json: Option<&str>, sender: &str, own: bool) -> Option<CallLog> {
    let json = event_json.filter(|j| j.contains(CALL_LOG_KEY))?;
    let event: Value = serde_json::from_str(json).ok()?;
    let content = event.get("content")?;
    let call = content.get(CALL_LOG_KEY)?.as_object()?;
    let text = |key: &str| call.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    let flag = |key: &str| call.get(key).and_then(Value::as_bool) == Some(true);
    let title = Some(text("title"))
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| content.get("body").and_then(Value::as_str).unwrap_or_default().to_owned());
    // The bridge guesses "started" means ongoing, but Instagram keeps "x started an audio call" after it ends.
    let ongoing = flag("ongoing") && !text("title").to_lowercase().contains("started");
    Some(CallLog { video: text("media") == "video", missed: flag("missed"), group: flag("group"), ongoing, title, subtitle: text("subtitle"), call_back: call_back_link(sender, flag("group")), own })
}

/// The call in a Messenger or Instagram message's `text` when the bridge didn't mark it (Instagram's own call texts,
/// "alex_example started an audio call", "Audio call ended", "You missed a video chat"), or `None` when it isn't one.
pub fn call_log_from_text(text: &str, sender: &str, own: bool) -> Option<CallLog> {
    static KIND: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\b(audio|video|voice) (?:call|chat)\b").unwrap());
    const EVENTS: [&str; 6] = ["started", "ended", "missed", "declined", "unanswered", "no answer"];
    let line = text.trim();
    if line.chars().count() > 80 || line.contains('\n') {
        return None;
    }
    let kind = KIND.captures(line)?;
    let lower = line.to_lowercase();
    if !EVENTS.iter().any(|e| lower.contains(e)) {
        return None;
    }
    let group = lower.contains("group");
    Some(CallLog {
        video: kind[1].eq_ignore_ascii_case("video"),
        missed: lower.contains("missed"),
        group,
        ongoing: false,
        title: line.strip_suffix('.').unwrap_or(line).to_owned(),
        subtitle: String::new(),
        call_back: call_back_link(sender, group),
        own,
    })
}

/// The call a message is: the bridge's mark (`fi.mau.meta.call`) on a notice, else the call's text. The text is only
/// read in a notice from you or a Meta sender, or a text message from a Meta sender (Instagram sends some as text).
pub fn call_log_of(event_json: Option<&str>, sender: &str, own: bool, notice: bool, text_message: bool, body: &str) -> Option<CallLog> {
    let meta = matches!(Network::of_user(sender), Some(Network::Instagram | Network::Meta));
    if notice
        && let Some(call) = call_log_in(event_json, sender, own)
    {
        return Some(call);
    }
    let readable = if notice { meta || own } else { text_message && meta };
    readable.then(|| call_log_from_text(body, sender, own)).flatten()
}

/// Where Call back opens the chat, in the browser (omnia can't place Meta's calls): the person's `m.me` link for a
/// Messenger call they made outside a group (the phone takes it from the DM's members; the sender is the same person
/// for their calls), else Instagram's inbox for Instagram (the room doesn't know the Instagram thread), else Messenger.
pub fn call_back_link(sender: &str, group: bool) -> String {
    let local = sender.strip_prefix('@').and_then(|s| s.split(':').next()).unwrap_or_default();
    let messenger_id = ["facebook_", "meta_"]
        .iter()
        .find_map(|prefix| local.strip_prefix(prefix))
        .filter(|id| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
    match (messenger_id, Network::of_user(sender)) {
        (Some(id), _) if !group => format!("https://m.me/{id}"),
        (_, Some(Network::Instagram)) => "https://www.instagram.com/direct/inbox/".to_owned(),
        _ => "https://www.messenger.com/".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_patched_bridges_call() {
        let json = r#"{"type": "m.room.message", "content": {"msgtype": "m.notice", "body": "Missed video call · 17:11",
            "fi.mau.meta.call": {"media": "video", "missed": true, "group": false, "ongoing": false,
            "title": "Missed video call", "subtitle": "17:11"}}}"#;
        assert_eq!(
            call_log_in(Some(json), "@facebook_100000000000042:example.com", false),
            Some(CallLog {
                video: true,
                missed: true,
                group: false,
                ongoing: false,
                title: "Missed video call".into(),
                subtitle: "17:11".into(),
                call_back: "https://m.me/100000000000042".into(),
                own: false,
            })
        );
    }

    #[test]
    fn falls_back_to_the_body_without_a_title() {
        let json = r#"{"content": {"msgtype": "m.notice", "body": "You missed a video chat", "fi.mau.meta.call": {"media": "audio"}}}"#;
        let call = call_log_in(Some(json), "@instagram_123:example.com", false).unwrap();
        assert_eq!(call.title, "You missed a video chat");
        assert!(!call.video);
        assert_eq!(call.call_back, "https://www.instagram.com/direct/inbox/");
    }

    #[test]
    fn calls_back_the_person_on_messenger_unless_in_a_group() {
        assert_eq!(call_back_link("@meta_42:example.com", false), "https://m.me/42");
        assert_eq!(call_back_link("@facebook_42:example.com", true), "https://www.messenger.com/");
        // Your own call (your own account sent it) in a Messenger chat.
        assert_eq!(call_back_link("@alice:example.com", false), "https://www.messenger.com/");
    }

    #[test]
    fn reads_instagrams_own_call_texts() {
        let call = call_log_from_text("alex_example started an audio call", "@instagram_1:example.com", false).unwrap();
        assert_eq!(
            call,
            CallLog {
                video: false,
                missed: false,
                group: false,
                ongoing: false,
                title: "alex_example started an audio call".into(),
                subtitle: String::new(),
                call_back: "https://www.instagram.com/direct/inbox/".into(),
                own: false,
            }
        );
        assert!(call_log_from_text("Video call ended", "@x:y", false).unwrap().video);
        assert!(call_log_from_text("You missed a video chat", "@x:y", false).unwrap().missed);
        assert_eq!(call_log_from_text("the video call was fun lol", "@x:y", false), None);
        assert_eq!(call_log_from_text("audio call?", "@x:y", false), None);
        assert_eq!(call_log_from_text("Audio call ended\nand more", "@x:y", false), None);
    }

    #[test]
    fn a_started_call_isnt_ongoing() {
        let json = r#"{"content": {"msgtype": "m.notice", "body": "x started an audio call",
            "fi.mau.meta.call": {"media": "audio", "ongoing": true, "title": "x started an audio call"}}}"#;
        assert!(!call_log_in(Some(json), "@instagram_1:y", false).unwrap().ongoing);
        let ongoing = json.replace("x started an audio call\"}", "Audio call\"}");
        assert!(call_log_in(Some(&ongoing), "@instagram_1:y", false).unwrap().ongoing);
    }

    #[test]
    fn call_texts_are_only_read_from_meta_senders_or_your_own_notices() {
        let insta = "@instagram_1:example.com";
        let body = "Audio call ended";
        assert!(call_log_of(None, insta, false, true, false, body).is_some());
        assert!(call_log_of(None, insta, false, false, true, body).is_some());
        // Someone on WhatsApp saying it in a message isn't a call; your own notice is read, your own text isn't.
        assert!(call_log_of(None, "@whatsapp_1:example.com", false, false, true, body).is_none());
        assert!(call_log_of(None, "@alice:example.com", true, true, false, body).is_some());
        assert!(call_log_of(None, "@alice:example.com", true, false, true, body).is_none());
        // Other kinds of message (images, files) are never calls.
        assert!(call_log_of(None, insta, false, false, false, body).is_none());
    }

    #[test]
    fn other_events_arent_calls() {
        assert_eq!(call_log_in(Some(r#"{"content": {"msgtype": "m.notice", "body": "Unsupported message"}}"#), "@x:y", false), None);
        assert_eq!(call_log_in(None, "@x:y", false), None);
        assert_eq!(call_log_in(Some(r#"{"content": {"fi.mau.meta.call": "broken"}}"#), "@x:y", false), None);
    }

    #[test]
    fn your_own_calls_are_marked() {
        let json = r#"{"content": {"msgtype": "m.notice", "body": "Audio call", "fi.mau.meta.call": {"media": "audio"}}}"#;
        assert!(call_log_in(Some(json), "@facebook_42:example.com", true).unwrap().own);
        assert!(!call_log_in(Some(json), "@facebook_42:example.com", false).unwrap().own);
        assert!(call_log_from_text("You started an audio call", "@alice:example.com", true).unwrap().own);
        assert!(!call_log_from_text("alex_example started an audio call", "@instagram_1:example.com", false).unwrap().own);
        let own_notice = call_log_of(None, "@alice:example.com", true, true, false, "Audio call ended").unwrap();
        assert!(own_notice.own);
        let incoming = call_log_of(None, "@instagram_1:example.com", false, true, false, "Audio call ended").unwrap();
        assert!(!incoming.own);
    }
}
