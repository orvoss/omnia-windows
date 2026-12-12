//! Port of omnia-android's `OmniaReactionNotifications`: the text of a toast for a reaction to one of the user's
//! messages ("Reacted ❤️ to “see you at 5”"), from the reaction event and the message it's on.
//!
//! The phone's server push rule (`reaction_to_me`) pushes these; the desktop's SDK can't evaluate that rule's
//! related-event condition, so the desktop reads every synced reaction itself (`matrix::notifications`) and keeps
//! only those on the user's own messages.

use serde_json::Value;

use super::reels;

/// What a reacted message was, for the toast's text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Reel,
    Image,
    Video,
    Voice,
    Audio,
    File,
    Sticker,
    Location,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub key: String,
    /// Who reacted.
    pub sender: String,
    /// Who sent the reacted message.
    pub reacted_sender: String,
    pub reacted_kind: Kind,
    /// Its text, shortened (only for [`Kind::Text`]).
    pub reacted_text: Option<String>,
}

const MAX_TEXT: usize = 60;

/// The reaction and the message it's on, from their events' JSON; `None` if it isn't a reaction or lacks a part.
pub fn parse(reaction: &Value, reacted: &Value) -> Option<Reaction> {
    if reaction.get("type")?.as_str()? != "m.reaction" {
        return None;
    }
    let key = reaction.pointer("/content/m.relates_to/key")?.as_str().filter(|k| !k.trim().is_empty())?;
    let sender = reaction.get("sender")?.as_str()?;
    let reacted_sender = reacted.get("sender")?.as_str()?;
    let edited = reacted.pointer("/unsigned/m.relations/m.replace/content/m.new_content").filter(|c| c.is_object());
    let content = edited.or_else(|| reacted.get("content"));
    let is_reply = edited.is_none()
        && reacted.pointer("/content/m.relates_to/m.in_reply_to").is_some_and(Value::is_object);
    let msgtype = content.and_then(|c| c.get("msgtype")).and_then(Value::as_str);
    let kind = match reacted.get("type").and_then(Value::as_str) {
        Some("m.sticker") => Kind::Sticker,
        Some("m.room.message") if content.is_some_and(|c| is_reacted_reel(msgtype, c, is_reply)) => Kind::Reel,
        Some("m.room.message") => match msgtype {
            Some("m.text" | "m.notice" | "m.emote") => Kind::Text,
            Some("m.image") => Kind::Image,
            Some("m.video") => Kind::Video,
            Some("m.audio") => {
                if content.is_some_and(|c| c.get("org.matrix.msc3245.voice").is_some()) { Kind::Voice } else { Kind::Audio }
            }
            Some("m.file") => Kind::File,
            Some("m.location") => Kind::Location,
            _ => Kind::Other,
        },
        _ => Kind::Other,
    };
    let text = (kind == Kind::Text)
        .then(|| content.and_then(|c| c.get("body")).and_then(Value::as_str))
        .flatten()
        .map(shortened)
        .filter(|t| !t.is_empty());
    // A text message with no text left (only a reply fallback) is just "your message".
    let kind = if kind == Kind::Text && text.is_none() { Kind::Other } else { kind };
    Some(Reaction { key: key.to_owned(), sender: sender.to_owned(), reacted_sender: reacted_sender.to_owned(), reacted_kind: kind, reacted_text: text })
}

/// One line of the message: no reply fallback ("> ..." lines), whitespace collapsed, at most 60 characters.
pub fn shortened(body: &str) -> String {
    let lines: Vec<&str> = body.lines().collect();
    let kept: &[&str] = if lines.first().is_some_and(|l| l.starts_with("> ")) {
        let skip = lines.iter().take_while(|l| l.starts_with('>')).count();
        &lines[skip..]
    } else {
        &lines
    };
    let line = kept.join(" ").split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_TEXT {
        line
    } else {
        let cut: String = line.chars().take(MAX_TEXT - 1).collect();
        format!("{}…", cut.trim_end())
    }
}

fn is_reacted_reel(msgtype: Option<&str>, content: &Value, is_reply: bool) -> bool {
    let media = match msgtype {
        Some("m.text" | "m.notice") => false,
        Some("m.image" | "m.video") => true,
        _ => return false,
    };
    let raw_body = content.get("body").and_then(Value::as_str).unwrap_or("");
    let body = if is_reply { reels::strip_reply_fallback(raw_body) } else { raw_body };
    let html = (content.get("format").and_then(Value::as_str) == Some("org.matrix.custom.html"))
        .then(|| content.get("formatted_body").and_then(Value::as_str))
        .flatten();
    reels::caption_is_only_reel_link((!body.is_empty()).then_some(body), html)
        || if media {
            reels::reel_url_in(Some(body)).is_some()
                || html.is_some_and(|h| reels::reel_url_in(Some(&reels::html_text(h))).is_some())
        } else {
            reels::starts_with_reel_link(body)
                || html.is_some_and(|h| reels::starts_with_reel_link(&reels::html_text(h)))
        }
}

impl Reaction {
    /// The toast's text: "Reacted ❤️ to “…”", "Reacted ❤️ to your photo", ...
    pub fn toast_text(&self) -> String {
        let key = &self.key;
        let what = match self.reacted_kind {
            Kind::Text => return format!("Reacted {key} to “{}”", self.reacted_text.as_deref().unwrap_or_default()),
            Kind::Reel => "reel",
            Kind::Image => "photo",
            Kind::Video => "video",
            Kind::Voice => "voice message",
            Kind::Audio => "audio",
            Kind::File => "file",
            Kind::Sticker => "sticker",
            Kind::Location => "location",
            Kind::Other => "message",
        };
        format!("Reacted {key} to your {what}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn reaction() -> Value {
        json!({"type": "m.reaction", "sender": "@instagram_1:s",
               "content": {"m.relates_to": {"rel_type": "m.annotation", "event_id": "$a", "key": "❤️"}}})
    }

    #[test]
    fn a_reaction_to_a_text_message_gives_its_key_senders_and_text() {
        let reacted = json!({"type": "m.room.message", "sender": "@me:s", "content": {"msgtype": "m.text", "body": "see you\n at 5"}});
        let result = parse(&reaction(), &reacted).unwrap();
        assert_eq!(result.key, "❤️");
        assert_eq!(result.sender, "@instagram_1:s");
        assert_eq!(result.reacted_sender, "@me:s");
        assert_eq!(result.reacted_kind, Kind::Text);
        assert_eq!(result.reacted_text.as_deref(), Some("see you at 5"));
        assert_eq!(result.toast_text(), "Reacted ❤️ to “see you at 5”");
    }

    #[test]
    fn media_and_voice_messages_are_named_by_kind() {
        let photo = json!({"type": "m.room.message", "sender": "@me:s", "content": {"msgtype": "m.image", "body": "a.jpg"}});
        let voice = json!({"type": "m.room.message", "sender": "@me:s",
                           "content": {"msgtype": "m.audio", "body": "v", "org.matrix.msc3245.voice": {}}});
        let photo_reaction = parse(&reaction(), &photo).unwrap();
        assert_eq!(photo_reaction.reacted_kind, Kind::Image);
        assert_eq!(photo_reaction.reacted_text, None);
        assert_eq!(photo_reaction.toast_text(), "Reacted ❤️ to your photo");
        assert_eq!(parse(&reaction(), &voice).unwrap().reacted_kind, Kind::Voice);
    }

    #[test]
    fn a_text_with_only_a_reply_fallback_is_just_your_message() {
        let reacted = json!({"type": "m.room.message", "sender": "@me:s", "content": {"msgtype": "m.text", "body": "> <@a:s> hi"}});
        assert_eq!(parse(&reaction(), &reacted).unwrap().toast_text(), "Reacted ❤️ to your message");
    }

    #[test]
    fn not_a_reaction_gives_none() {
        let message = json!({"type": "m.room.message", "sender": "@a:s", "content": {"msgtype": "m.text", "body": "hi"}});
        assert_eq!(parse(&message, &message), None);
    }

    #[test]
    fn shortened_drops_the_reply_fallback_and_cuts_long_text() {
        assert_eq!(shortened("> <@a:s> earlier\n\nmy answer"), "my answer");
        let long = "word ".repeat(30);
        assert!(shortened(&long).chars().count() <= 60);
        assert!(shortened(&long).ends_with('…'));
    }

    #[test]
    fn reactions_to_shared_reels_say_your_reel() {
        let link = "https://www.instagram.com/reel/Deuz27hhTDV/";
        let md = format!("[{link}]({link}?igsh=1)");
        for content in [
            json!({"msgtype": "m.text", "body": link}),
            json!({"msgtype": "m.text", "body": md}),
            json!({"msgtype": "m.text", "body": format!("> <@a:s> hi\n\n{link}"), "m.relates_to": {"m.in_reply_to": {"event_id": "$1"}}}),
            json!({"msgtype": "m.image", "body": link, "filename": "reel.jpg"}),
            json!({"msgtype": "m.video", "body": link}),
        ] {
            let reacted = json!({"type": "m.room.message", "sender": "@me:s", "content": content});
            let parsed = parse(&reaction(), &reacted).unwrap();
            assert_eq!(parsed.reacted_kind, Kind::Reel);
            assert_eq!(parsed.toast_text(), "Reacted ❤️ to your reel");
        }
        // Text or a non-reply blockquote before a reel link stays a text reaction.
        let commented = json!({"type": "m.room.message", "sender": "@me:s", "content": {"msgtype": "m.text", "body": format!("look {link}")}});
        assert_eq!(parse(&reaction(), &commented).unwrap().reacted_kind, Kind::Text);
        let quote = json!({"type": "m.room.message", "sender": "@me:s", "content": {"msgtype": "m.text", "body": format!("> quote\n\n{link}")}});
        assert_eq!(parse(&reaction(), &quote).unwrap().reacted_kind, Kind::Text);
    }
}
