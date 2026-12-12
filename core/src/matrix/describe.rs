//! One line of text for any timeline content: list previews, and the plain timeline until phase 3 draws each kind.

use matrix_sdk::ruma::events::room::message::{FormattedBody, MessageFormat, MessageType};
use matrix_sdk_ui::timeline::{MembershipChange, MsgLikeKind, TimelineItemContent};

use crate::omnia::reels;

/// One line of text for a message of a kind (timelines, replies, search, notifications). Only a message that is
/// nothing but a reel's link is "Reel": a link followed by more text keeps that text.
pub fn describe_message(msgtype: &MessageType) -> String {
    describe_message_as(msgtype, Mode::Plain)
}

/// One line of text for a chat list preview. A reel, even one with more text after its link, is "Sent you a reel";
/// "Sent a reel" where the list names its sender before it ("You: ", "Alice: " in a group).
pub fn describe_preview(content: &TimelineItemContent, names_sender: bool) -> String {
    describe_as(content, Mode::Preview { names_sender })
}

#[derive(Clone, Copy)]
enum Mode {
    Plain,
    Preview { names_sender: bool },
}

fn describe_message_as(msgtype: &MessageType, mode: Mode) -> String {
    match mode {
        Mode::Preview { names_sender } if is_reel(msgtype, true) => {
            return if names_sender { reels::REEL_PREVIEW_NAMED } else { reels::REEL_PREVIEW_DM }.to_owned();
        }
        Mode::Plain if is_reel(msgtype, false) => return "Reel".to_owned(),
        _ => {}
    }
    match msgtype {
        MessageType::Text(t) => t.body.clone(),
        MessageType::Notice(n) => n.body.clone(),
        MessageType::Emote(e) => format!("* {}", e.body),
        MessageType::Image(i) => caption_or(i.caption(), "Photo"),
        MessageType::Video(v) => caption_or(v.caption(), "Video"),
        MessageType::Audio(a) if a.voice.is_some() => "Voice message".to_owned(),
        MessageType::Audio(a) => caption_or(a.caption(), "Audio"),
        MessageType::File(f) => caption_or(f.caption(), &format!("File: {}", f.filename())),
        MessageType::Location(_) => "Location".to_owned(),
        other => other.body().to_owned(),
    }
}

/// Whether `msgtype` counts as a shared reel for chat list previews and notifications (a link-only reel, text starting
/// with a reel link, or a bridge preview image/video carrying one in its caption, HTML or file name).
pub(super) fn is_reel_preview(msgtype: &MessageType) -> bool {
    is_reel(msgtype, true)
}

/// Strips Matrix's legacy reply fallback (`> ...` and `<mx-reply>`) from a raw reply event's message content,
/// including captioned image/video replies that `ruma`'s `MessageType::sanitize` doesn't touch.
pub(super) fn strip_reply_fallback(msgtype: &mut MessageType) {
    msgtype.sanitize(
        matrix_sdk::ruma::html::HtmlSanitizerMode::Strict,
        matrix_sdk::ruma::html::RemoveReplyFallback::Yes,
    );
    match msgtype {
        MessageType::Image(i) if i.caption().is_some() => i.body = reels::strip_reply_fallback(&i.body).to_owned(),
        MessageType::Video(v) if v.caption().is_some() => v.body = reels::strip_reply_fallback(&v.body).to_owned(),
        _ => {}
    }
}

/// Whether `msgtype` is a shared Instagram or Facebook reel: its link, or the bridge's preview image or fetched video
/// with the link as its caption or (without a caption) its file name. Strictly, only when that is nothing but the
/// link; loosely (chat list previews), also text starting with the link and media whose caption holds one.
fn is_reel(msgtype: &MessageType, loose: bool) -> bool {
    let (text, html, media) = match msgtype {
        MessageType::Text(t) => (t.body.as_str(), formatted_html(t.formatted.as_ref()), false),
        MessageType::Notice(n) => (n.body.as_str(), formatted_html(n.formatted.as_ref()), false),
        MessageType::Image(i) => match i.caption() {
            Some(caption) => (caption, formatted_html(i.formatted.as_ref()), true),
            None => (i.filename(), None, true),
        },
        MessageType::Video(v) => match v.caption() {
            Some(caption) => (caption, formatted_html(v.formatted.as_ref()), true),
            None => (v.filename(), None, true),
        },
        _ => return false,
    };
    reels::caption_is_only_reel_link(Some(text), html)
        || loose
            && if media {
                reels::reel_url_in(Some(text)).is_some()
                    || html.is_some_and(|h| reels::reel_url_in(Some(&reels::html_text(h))).is_some())
            } else {
                reels::starts_with_reel_link(text)
                    || html.is_some_and(|h| reels::starts_with_reel_link(&reels::html_text(h)))
            }
}

fn formatted_html(formatted: Option<&FormattedBody>) -> Option<&str> {
    formatted.filter(|f| f.format == MessageFormat::Html).map(|f| f.body.as_str())
}

pub fn describe(content: &TimelineItemContent) -> String {
    describe_as(content, Mode::Plain)
}

fn describe_as(content: &TimelineItemContent, mode: Mode) -> String {
    match content {
        TimelineItemContent::MsgLike(msg) => match &msg.kind {
            MsgLikeKind::Message(m) => describe_message_as(m.msgtype(), mode),
            MsgLikeKind::Sticker(_) => "Sticker".to_owned(),
            MsgLikeKind::Poll(_) => "Poll".to_owned(),
            MsgLikeKind::Redacted => "Message deleted".to_owned(),
            MsgLikeKind::UnableToDecrypt(_) => "Waiting for this message".to_owned(),
            MsgLikeKind::LiveLocation(_) => "Live location".to_owned(),
            MsgLikeKind::Other(_) => "Unsupported message".to_owned(),
        },
        TimelineItemContent::MembershipChange(change) => {
            let who = change.display_name().unwrap_or_else(|| change.user_id().localpart().to_owned());
            let who = crate::omnia::display_names::clean(&who);
            let what = match change.change() {
                Some(MembershipChange::Joined | MembershipChange::InvitationAccepted) => "joined",
                Some(MembershipChange::Left) => "left",
                Some(MembershipChange::Invited) => "was invited",
                Some(MembershipChange::Kicked | MembershipChange::KickedAndBanned) => "was removed",
                Some(MembershipChange::Banned) => "was banned",
                Some(MembershipChange::InvitationRejected) => "declined the invite",
                _ => "changed membership",
            };
            format!("{who} {what}")
        }
        TimelineItemContent::ProfileChange(_) => "Profile changed".to_owned(),
        TimelineItemContent::OtherState(_) => "Chat settings changed".to_owned(),
        _ => "Unsupported event".to_owned(),
    }
}

fn caption_or(caption: Option<&str>, fallback: &str) -> String {
    caption.map(str::to_owned).unwrap_or_else(|| fallback.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::ruma::events::room::message::{ImageMessageEventContent, TextMessageEventContent, VideoMessageEventContent};
    use matrix_sdk::ruma::{OwnedMxcUri, mxc_uri};

    const LINK: &str = "https://www.instagram.com/reel/Deuz27hhTDV/";

    fn text(body: &str) -> MessageType {
        MessageType::Text(TextMessageEventContent::plain(body))
    }

    fn preview(msgtype: &MessageType, names_sender: bool) -> String {
        describe_message_as(msgtype, Mode::Preview { names_sender })
    }

    fn mxc() -> OwnedMxcUri {
        mxc_uri!("mxc://x/y").to_owned()
    }

    #[test]
    fn reels_preview_as_reel() {
        let md = format!("[{LINK}]({LINK}?igsh=abc123)");
        assert_eq!(describe_message(&text(LINK)), "Reel");
        assert_eq!(describe_message(&text(&md)), "Reel");
        assert_eq!(describe_message(&text(&format!("[{LINK}]"))), "Reel");
        // Your own, or a group's where the list names the sender, vs a DM's.
        assert_eq!(preview(&text(&md), false), "Sent you a reel");
        assert_eq!(preview(&text(&md), true), "Sent a reel");
        // A reel's preview image or fetched video with a Markdown link caption or link file name.
        let mut image = ImageMessageEventContent::plain(md.clone(), mxc());
        image.filename = Some("reel.jpg".to_owned());
        assert_eq!(preview(&MessageType::Image(image.clone()), false), "Sent you a reel");
        assert_eq!(describe_message(&MessageType::Image(image)), "Reel");
        let video = VideoMessageEventContent::plain(LINK.to_owned(), mxc());
        assert_eq!(describe_message(&MessageType::Video(video)), "Reel");
        let mut image = ImageMessageEventContent::plain(LINK.to_owned(), mxc());
        image.filename = None;
        assert_eq!(describe_message(&MessageType::Image(image)), "Reel");
        let video = VideoMessageEventContent::plain("clip.mp4".to_owned(), mxc());
        assert_eq!(describe_message(&MessageType::Video(video)), "Video");
        assert_eq!(describe_message(&text(&format!("see {LINK}"))), format!("see {LINK}"));
    }

    #[test]
    fn only_the_chat_list_hides_what_follows_a_reels_link() {
        let commented = format!("{LINK} check out the ending");
        // Search results, reply quotes and the timeline keep the text.
        assert_eq!(describe_message(&text(&commented)), commented);
        let mut image = ImageMessageEventContent::plain(commented.clone(), mxc());
        image.filename = Some("reel.jpg".to_owned());
        assert_eq!(describe_message(&MessageType::Image(image.clone())), commented);
        // The chat list says it's a reel.
        assert_eq!(preview(&text(&commented), false), "Sent you a reel");
        assert_eq!(preview(&MessageType::Image(image), true), "Sent a reel");
        // Text before the link is a message about it, in either.
        assert_eq!(preview(&text(&format!("see {LINK}")), false), format!("see {LINK}"));
        // HTML-only leading link and captioned media link are detected in loose preview mode too.
        let html_leading = MessageType::Text(TextMessageEventContent::html(
            "shared a reel: check this out",
            format!(r#"<a href="{LINK}">{LINK}</a> check this out"#),
        ));
        assert_eq!(preview(&html_leading, false), "Sent you a reel");
        assert_eq!(describe_message(&html_leading), "shared a reel: check this out");
        let mut html_image = ImageMessageEventContent::plain("look at this".to_owned(), mxc());
        html_image.filename = Some("reel.jpg".to_owned());
        html_image.formatted = Some(FormattedBody::html(format!(r#"look <a href="{LINK}">{LINK}</a>"#)));
        assert_eq!(preview(&MessageType::Image(html_image), true), "Sent a reel");
    }
}
