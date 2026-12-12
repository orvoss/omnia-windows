//! The SDK's timeline content reduced to omnia's [`EventContent`], so omnia's chat logic stays free of SDK types.

use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk_ui::timeline::{MembershipChange as SdkChange, MsgLikeKind, TimelineItemContent};

use crate::omnia::event_facts::{EventContent, MembershipChange, MessageFacts, MessageKind};

pub fn content(content: &TimelineItemContent) -> EventContent {
    match content {
        TimelineItemContent::MsgLike(msg) => match &msg.kind {
            MsgLikeKind::Message(m) => {
                let (kind, body, caption) = match m.msgtype() {
                    MessageType::Text(t) => (MessageKind::Text, t.body.clone(), None),
                    MessageType::Notice(n) => (MessageKind::Notice, n.body.clone(), None),
                    MessageType::Emote(e) => (MessageKind::Emote, e.body.clone(), None),
                    MessageType::Image(i) => (MessageKind::Attachment, i.body.clone(), i.caption().map(str::to_owned)),
                    MessageType::Video(v) => (MessageKind::Attachment, v.body.clone(), v.caption().map(str::to_owned)),
                    MessageType::Audio(a) => (MessageKind::Attachment, a.body.clone(), a.caption().map(str::to_owned)),
                    MessageType::File(f) => (MessageKind::Attachment, f.body.clone(), f.caption().map(str::to_owned)),
                    other => (MessageKind::Other, other.body().to_owned(), None),
                };
                EventContent::Message(MessageFacts { kind, body, formatted_body: None, caption, formatted_caption: None })
            }
            MsgLikeKind::Sticker(_) => EventContent::Message(MessageFacts {
                kind: MessageKind::Attachment,
                body: String::new(),
                formatted_body: None,
                caption: None,
                formatted_caption: None,
            }),
            _ => EventContent::Other,
        },
        TimelineItemContent::MembershipChange(change) => EventContent::RoomMembership {
            user_id: change.user_id().to_string(),
            change: match change.change() {
                Some(SdkChange::Joined) => MembershipChange::Joined,
                Some(SdkChange::Invited) => MembershipChange::Invited,
                Some(SdkChange::InvitationAccepted) => MembershipChange::InvitationAccepted,
                Some(SdkChange::None) => MembershipChange::None,
                Some(SdkChange::Left) => MembershipChange::Left,
                _ => MembershipChange::Other,
            },
        },
        TimelineItemContent::ProfileChange(_) => EventContent::ProfileChange,
        TimelineItemContent::OtherState(_) => EventContent::State,
        TimelineItemContent::FailedToParseState { .. } => EventContent::FailedToParseState,
        TimelineItemContent::FailedToParseMessageLike { .. } => EventContent::Unknown,
        _ => EventContent::Other,
    }
}
