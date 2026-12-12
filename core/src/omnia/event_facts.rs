//! The plain facts about a Matrix event that omnia's chat logic reads, so that logic stays free of SDK types.
//!
//! omnia-android reads these from Element's timeline item types (`EventContent`, `MessageContent`...). The desktop
//! glue fills them in from the Matrix SDK's timeline items once, and the pure logic here (bridge noise, chat order,
//! Telegram ads, timeline order) never sees the SDK.

/// How a membership event changed the member (the SDK's `MembershipChange`), reduced to what omnia tells apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MembershipChange {
    Joined,
    Invited,
    InvitationAccepted,
    /// The SDK's `NONE`: a membership event that changed nothing.
    None,
    Left,
    /// Banned, kicked, knocked, and every other change.
    Other,
}

/// The kind of a message, as far as omnia cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MessageKind {
    /// `m.text`.
    Text,
    /// `m.notice`: what bridge bots write.
    Notice,
    /// `m.emote`.
    Emote,
    /// A gallery message.
    Gallery,
    /// Image, video, audio, file or sticker: a message with an attachment, whose text is its caption.
    Attachment,
    /// Location, poll, anything else with no text to check.
    Other,
}

/// A message's text. For [`MessageKind::Attachment`], `caption` and `formatted_caption` hold the text and `body` is
/// not read; for the other kinds `body` and `formatted_body` are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageFacts {
    pub kind: MessageKind,
    pub body: String,
    /// The plain-text rendering of the HTML body, if the message has one.
    pub formatted_body: Option<String>,
    pub caption: Option<String>,
    pub formatted_caption: Option<String>,
}

impl MessageFacts {
    /// A plain `m.text` message.
    pub fn text(body: &str) -> Self {
        Self { kind: MessageKind::Text, body: body.to_owned(), formatted_body: None, caption: None, formatted_caption: None }
    }

    /// An `m.notice`.
    pub fn notice(body: &str) -> Self {
        Self { kind: MessageKind::Notice, ..Self::text(body) }
    }
}

/// What an event is, as far as omnia cares (the SDK's `EventContent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EventContent {
    Message(MessageFacts),
    /// A room state change: creation, encryption, name, permissions...
    State,
    /// Someone's membership of the room changed. `user_id` is the member it is about, not the sender.
    RoomMembership { user_id: String, change: MembershipChange },
    /// A member's display name or avatar changed.
    ProfileChange,
    FailedToParseState,
    /// An event the SDK doesn't understand.
    Unknown,
    /// Redactions, polls, stickers and everything else.
    Other,
}
