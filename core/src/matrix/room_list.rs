//! Each room as a plain chat list row; `crate::omnia::arrange` turns them into omnia's list.

use matrix_sdk::{Room, RoomMemberships, RoomState, notification_settings::RoomNotificationMode};
use matrix_sdk_ui::timeline::{LatestEventValue, RoomExt, TimelineDetails};

use super::describe::describe_preview;
use super::facts;
use crate::omnia::arrange::{ChatRow, Preview};
use crate::omnia::bridge_noise::is_bridge_noise;
use crate::omnia::display_names;
use crate::omnia::network::Network;
use crate::omnia::room_list_order::counts_for_chat_order;

/// One room as a chat list row, before omnia arranges the list (merging, folders, overrides; see
/// [`crate::omnia::arrange`]).
pub async fn chat_row(room: &Room) -> ChatRow {
    let name = match room.cached_display_name() {
        Some(name) => name.to_string(),
        None => room.display_name().await.map(|n| n.to_string()).unwrap_or_else(|_| room.room_id().to_string()),
    };
    let hero_list = room.heroes().await;
    let heroes: Vec<String> = hero_list.iter().map(|h| h.user_id.to_string()).collect();
    let creators: Vec<String> = room.creators().unwrap_or_default().iter().map(|u| u.to_string()).collect();
    // The user's own chat with a bridge bot: the bot's messages there are real messages.
    let is_bridge_bot_chat = !heroes.is_empty() && heroes.iter().all(|h| Network::is_bridge_bot(h));
    // Like the phone: a bridged DM also holds the bridge bot (3 members), so its previews don't name the sender.
    let bridged_dm = is_one_to_one(room.active_members_count(), &heroes);
    let is_dm = room.direct_targets_length() > 0;
    let latest = RoomExt::latest_event(room).await;
    // The other person's picture from the latest message's profile, when a 1-to-1 room has no room picture or hero
    // avatar cached yet.
    let latest_sender_avatar = match &latest {
        LatestEventValue::Remote { sender, is_own: false, profile: TimelineDetails::Ready(p), .. }
            if !Network::is_bridge_bot(sender.as_str()) =>
        {
            p.avatar_url.as_ref().map(|u| (sender.to_string(), u.to_string()))
        }
        _ => None,
    };
    let (preview, latest_message) = match latest {
        LatestEventValue::None => (None, None),
        LatestEventValue::Remote { timestamp, sender, is_own, profile, content } => {
            let facts = facts::content(&content);
            let counts = counts_for_chat_order(sender.as_str(), &facts, is_bridge_bot_chat);
            // Like the phone: bridge housekeeping isn't a message worth previewing.
            let preview = (!is_bridge_noise(sender.as_str(), &facts, None)).then(|| {
                let sender = sender_name(&sender, &profile);
                // DMs, bridged DMs, and chats named after the latest message's sender don't show "Name:" before the
                // preview (clearing `sender` here keeps that true if the room is later merged or put in a folder).
                let named_after_sender = !is_own && display_names::is_named_after(&name, &sender);
                let sender = if (is_dm || bridged_dm || named_after_sender) && !is_own { String::new() } else { sender };
                let text = describe_preview(&content, list_names_sender(is_own, is_dm, &sender));
                Preview { sender, own: is_own, text }
            });
            (preview, counts.then(|| i64::from(timestamp.0)))
        }
        LatestEventValue::Local { timestamp, sender, profile, content, .. } => {
            let preview = Preview { sender: sender_name(&sender, &profile), own: true, text: describe_preview(&content, true) };
            (Some(preview), Some(i64::from(timestamp.0)))
        }
        LatestEventValue::RemoteInvite { timestamp, inviter, inviter_profile } => {
            let sender = inviter.as_ref().map(|i| sender_name(i, &inviter_profile)).unwrap_or_default();
            (Some(Preview { sender, own: false, text: "Invited you".to_owned() }), Some(i64::from(timestamp.0)))
        }
    };
    // Like the phone: a DM, or a bridged chat with one person and the bot; not a bot's own chat or a space.
    let is_person = (room.direct_targets_length() > 0 || is_one_to_one(room.active_members_count(), &heroes))
        && !room.is_space()
        && !is_bridge_bot_chat;
    let id = room.room_id().to_string();
    ChatRow {
        id: id.clone(),
        room_id: id,
        name: display_names::clean(&name),
        avatar: avatar(room, &hero_list, &creators, is_dm, is_bridge_bot_chat, latest_sender_avatar.as_ref()).await,
        network: Network::of_room(&creators, &heroes),
        is_dm,
        is_person,
        invited: room.state() == RoomState::Invited,
        pinned: room.is_favourite(),
        low_priority: room.is_low_priority(),
        muted: room.cached_user_defined_notification_mode() == Some(RoomNotificationMode::Mute),
        unread: room.num_unread_messages(),
        mentions: room.num_unread_mentions(),
        notifications: room.num_unread_notifications(),
        marked_unread: room.is_marked_unread(),
        preview,
        latest_message,
        heroes,
        ..ChatRow::default()
    }
}

/// Whether a room with `active_members` (joined and invited) is a chat between the user and one other: two members, or
/// three when one of them is a bridge's bot (a bridged DM holds the user, the person's ghost and the bot). The bot is
/// among the heroes of a room this small. Used for the chat's previews and people, and for which default (one-to-one
/// or group) an unmuted chat goes back to.
pub(super) fn is_one_to_one<S: AsRef<str>>(active_members: u64, heroes: &[S]) -> bool {
    active_members <= 2 || (active_members <= 3 && heroes.iter().any(|h| Network::is_bridge_bot(h.as_ref())))
}

/// The room's picture, else, like Element, the other person's in a chat with one person (bridged DMs often have no
/// room picture of their own; the bridge bot doesn't count).
async fn avatar(
    room: &Room,
    heroes: &[matrix_sdk::RoomHeroWithProfile],
    creators: &[String],
    is_dm: bool,
    is_bridge_bot_chat: bool,
    latest_sender_avatar: Option<&(String, String)>,
) -> Option<String> {
    if let Some(url) = room.avatar_url() {
        return Some(url.to_string());
    }
    if room.is_space() || is_bridge_bot_chat || room.active_members_count() > 3 {
        return None;
    }
    let mut people = heroes.iter().filter(|h| !Network::is_bridge_bot(h.user_id.as_str()));
    match (people.next(), people.next()) {
        (Some(person), None) => {
            if let Some(url) = &person.avatar_url {
                return Some(url.to_string());
            }
            if let Some(url) = room
                .get_member_no_sync(&person.user_id)
                .await
                .ok()
                .flatten()
                .and_then(|m| m.avatar_url().map(|u| u.to_string()))
            {
                return Some(url);
            }
            if let Some((sender, url)) = latest_sender_avatar
                && sender == person.user_id.as_str()
            {
                return Some(url.clone());
            }
            None
        }
        // More than one non-bot hero: a group chat, not a 1-to-1 chat.
        (Some(_), Some(_)) => None,
        // No heroes (Synapse omits them when `m.room.name` is set, as mautrix bridges do on DMs): only fall back when
        // we know this is a 1-to-1 chat (DM, <= 2 active members, or a bridged 3-member DM).
        (None, _) => {
            let bridged = creators.iter().any(|c| Network::is_bridge_bot(c))
                || heroes.iter().any(|h| Network::is_bridge_bot(h.user_id.as_str()));
            if !(is_dm || room.active_members_count() <= 2 || bridged) {
                return None;
            }
            if let Some((_, url)) = latest_sender_avatar {
                return Some(url.clone());
            }
            let own = room.own_user_id();
            let members = room.members_no_sync(RoomMemberships::ACTIVE).await.ok()?;
            let mut others = members
                .iter()
                .filter(|m| m.user_id() != own && !Network::is_bridge_bot(m.user_id().as_str()));
            let (Some(person), None) = (others.next(), others.next()) else { return None };
            person.avatar_url().map(|u| u.to_string())
        }
    }
}

/// Whether the chat list shows a preview after its sender's name ("You: ", or "Alice: " in a group), as `RoomList.tsx`
/// does: not in a DM, nor where the sender was left out (a bridged DM, a chat named after them).
fn list_names_sender(own: bool, is_dm: bool, sender: &str) -> bool {
    own || !is_dm && !sender.is_empty()
}

pub fn sender_name(user: &matrix_sdk::ruma::UserId, profile: &TimelineDetails<matrix_sdk_ui::timeline::Profile>) -> String {
    match profile {
        TimelineDetails::Ready(p) => match &p.display_name {
            Some(name) if !name.is_empty() => display_names::clean(name),
            _ => user.localpart().to_owned(),
        },
        _ => user.localpart().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_names_the_sender_of_your_own_and_group_messages() {
        assert!(list_names_sender(true, true, "Me"));
        assert!(list_names_sender(false, false, "Alice"));
        assert!(!list_names_sender(false, true, "Alice"));
        assert!(!list_names_sender(false, false, ""));
    }

    #[test]
    fn a_bridged_dm_with_its_bot_is_one_to_one() {
        let bridged_dm = ["@whatsapp_61400000000:example.com", "@whatsappbot:example.com"];
        assert!(is_one_to_one(3, &bridged_dm));
        // A plain Matrix DM, and the user's own chat with a bridge bot.
        assert!(is_one_to_one(2, &["@ann:example.org"]));
        assert!(is_one_to_one(2, &["@telegrambot:example.com"]));
        // Three people without a bot, and a bridged group (the bot doesn't make it a DM).
        assert!(!is_one_to_one(3, &["@ann:example.org", "@bob:example.org"]));
        let bridged_group =
            ["@signal_a:example.com", "@signal_b:example.com", "@signalbot:example.com"];
        assert!(!is_one_to_one(4, &bridged_group));
    }
}
