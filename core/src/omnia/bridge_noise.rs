//! Port of omnia-android's `BridgeNoise`: bridge housekeeping, which omnia hides from chats and chat previews.

use std::sync::LazyLock;

use regex::Regex;

use super::event_facts::{EventContent, MembershipChange, MessageKind};
use super::network::Network;
use super::reported_ads::AdFilter;

/// Whether an event is bridge housekeeping or an ad, which omnia hides from chats and chat previews:
///
/// - Bridge housekeeping ([`is_bridge_housekeeping`]).
/// - Ads ([`AdFilter`]): Telegram posts marked as ads, and messages like the ads the user reported (`event_id` is the
///   event's, for the reported message itself and the ones the user said aren't ads).
pub fn is_bridge_noise(sender: &str, content: &EventContent, event_id: Option<&str>) -> bool {
    is_bridge_housekeeping(sender, content)
        || matches!(content, EventContent::Message(message) if AdFilter::current().reason_for(sender, message, event_id).is_some())
}

/// Bridge housekeeping:
///
/// - The bridge bot's connection updates ("State update for ...: CONNECTED"). Problems the user has to act on, like
///   `BAD_CREDENTIALS` or `LOGGED_OUT`, stay visible.
/// - Room setup by the bridge bot (creation, encryption, permissions, name...).
/// - Bridge bots and ghosts (the people on the other network) joining or being invited: the bridge copies these from
///   the network, nobody did them in the chat. Leaving stays visible.
/// - Profile changes, anyone's: a ghost's is the bridge syncing, and your own never reaches the networks.
pub fn is_bridge_housekeeping(sender: &str, content: &EventContent) -> bool {
    match content {
        EventContent::Message(message) => {
            message.kind == MessageKind::Notice
                && Network::is_bridge_bot(sender)
                && is_quiet_bridge_state_update(&message.body)
        }
        EventContent::State => Network::is_bridge_bot(sender),
        EventContent::RoomMembership { user_id, change } => {
            Network::of_user(user_id).is_some() && QUIET_MEMBERSHIP_CHANGES.contains(change)
        }
        // A bridged person's profile syncing, and your own Matrix name or picture changing, which nobody on the networks
        // sees (the bridges don't pass it on); omnia has no plain Matrix contacts whose changes would matter.
        EventContent::ProfileChange => true,
        _ => false,
    }
}

/// Whether a notification (or search result) for message `event_id` from `sender` with `body` is bridge
/// housekeeping or an ad ([`is_bridge_noise`]).
pub fn is_bridge_noise_notification(sender: &str, body: Option<&str>, event_id: Option<&str>) -> bool {
    body.is_some_and(|b| Network::is_bridge_bot(sender) && is_quiet_bridge_state_update(b))
        || AdFilter::current().reason_for_body(sender, body, event_id).is_some()
}

/// Whether `body` is a bridge state notice for a state that needs nothing from the user.
pub fn is_quiet_bridge_state_update(body: &str) -> bool {
    if !body.starts_with("State update for ") {
        return false;
    }
    // Kotlin's `substringAfter(": ")`: the whole body if there is no ": ".
    let after = body.split_once(": ").map_or(body, |(_, after)| after);
    BRIDGE_STATE.find(after).is_some_and(|m| QUIET_BRIDGE_STATES.contains(&m.as_str()))
}

// mautrix's bridge states (status.BridgeStateEvent).
static BRIDGE_STATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(STARTING|UNCONFIGURED|RUNNING|BRIDGE_UNREACHABLE|CONNECTING|BACKFILLING|CONNECTED|TRANSIENT_DISCONNECT|BAD_CREDENTIALS|UNKNOWN_ERROR|LOGGED_OUT)\b",
    )
    .expect("valid regex")
});
const QUIET_BRIDGE_STATES: [&str; 6] =
    ["STARTING", "RUNNING", "CONNECTING", "BACKFILLING", "CONNECTED", "TRANSIENT_DISCONNECT"];

const QUIET_MEMBERSHIP_CHANGES: [MembershipChange; 4] = [
    MembershipChange::Joined,
    MembershipChange::Invited,
    MembershipChange::InvitationAccepted,
    MembershipChange::None,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::event_facts::MessageFacts;

    const BOT: &str = "@whatsappbot:example.com";
    const GHOST: &str = "@whatsapp_61400000000:example.com";
    const PERSON: &str = "@dom:example.com";

    fn notice(body: &str) -> EventContent {
        EventContent::Message(MessageFacts::notice(body))
    }

    fn message(body: &str) -> EventContent {
        EventContent::Message(MessageFacts::text(body))
    }

    fn membership(user: &str, change: MembershipChange) -> EventContent {
        EventContent::RoomMembership { user_id: user.to_owned(), change }
    }

    #[test]
    fn connection_updates_from_the_bridge_bot_are_noise() {
        assert!(is_bridge_noise(BOT, &notice("State update for +61400000000: CONNECTED"), None));
        assert!(is_bridge_noise(BOT, &notice("State update for +61400000000: `BACKFILLING`"), None));
    }

    #[test]
    fn problems_the_user_has_to_act_on_are_not_noise() {
        assert!(!is_bridge_noise(BOT, &notice("State update for +61400000000: BAD_CREDENTIALS (logged out from phone)"), None));
        assert!(!is_bridge_noise(BOT, &notice("State update for +61400000000: LOGGED_OUT"), None));
    }

    #[test]
    fn other_bot_messages_and_messages_from_people_are_not_noise() {
        assert!(!is_bridge_noise(BOT, &notice("Successfully logged in as +61400000000"), None));
        assert!(!is_bridge_noise(PERSON, &notice("State update for x: CONNECTED"), None));
        assert!(!is_bridge_noise(GHOST, &message("State update for x: CONNECTED"), None));
    }

    #[test]
    fn room_setup_by_the_bridge_bot_is_noise_unlike_changes_made_by_people() {
        assert!(is_bridge_noise(BOT, &EventContent::State, None));
        assert!(!is_bridge_noise(GHOST, &EventContent::State, None));
    }

    #[test]
    fn ghosts_joining_is_noise_leaving_is_not() {
        assert!(is_bridge_noise(BOT, &membership(GHOST, MembershipChange::Joined), None));
        assert!(!is_bridge_noise(GHOST, &membership(GHOST, MembershipChange::Left), None));
        assert!(!is_bridge_noise(PERSON, &membership(PERSON, MembershipChange::Joined), None));
    }

    #[test]
    fn profile_changes_are_noise() {
        assert!(is_bridge_noise(GHOST, &EventContent::ProfileChange, None));
        assert!(is_bridge_noise(PERSON, &EventContent::ProfileChange, None));
    }

    #[test]
    fn bridge_connection_notices_are_noise_other_messages_are_not() {
        assert!(is_bridge_noise_notification(BOT, Some("State update for +61400000000: CONNECTED"), None));
        assert!(!is_bridge_noise_notification(BOT, Some("State update for +61400000000: LOGGED_OUT"), None));
        assert!(!is_bridge_noise_notification(GHOST, Some("State update for x: CONNECTED"), None));
        assert!(!is_bridge_noise_notification(BOT, None, None));
    }
}
