//! Port of omnia-android's `RoomListOrder`, plus `countsForChatOrder` from `BridgeNoise`.
//!
//! Orders chats by when their latest message was sent (its `origin_server_ts`), newest first, like Beeper.
//!
//! The server orders rooms by when their latest event was *stored*, so a bridge backfilling old messages bumps a
//! chat to the top. A chat with no known latest message keeps its place under the chat above it in the server's
//! order. The sort is stable, so ties keep the server's order.

use super::bridge_noise::is_bridge_noise;
use super::event_facts::EventContent;
use super::network::Network;

/// `items` (in the server's order) newest message first. `timestamp` is a chat's latest message time, `None` if
/// unknown.
pub fn sorted_by_latest_message<T>(items: Vec<T>, timestamp: impl Fn(&T) -> Option<i64>) -> Vec<T> {
    sorted_by_priority_then_latest_message(items, |_| 0, timestamp)
}

/// [`sorted_by_latest_message`] after a stable sort by `priority` (lower first), in a single sort: the result is
/// identical to `sorted_by_latest_message(..)` followed by a stable sort by `priority`.
pub fn sorted_by_priority_then_latest_message<T>(
    items: Vec<T>,
    priority: impl Fn(&T) -> i32,
    timestamp: impl Fn(&T) -> Option<i64>,
) -> Vec<T> {
    let mut previous_key = i64::MAX;
    let mut keyed: Vec<(i32, i64, T)> = items
        .into_iter()
        .map(|item| {
            let key = timestamp(&item).unwrap_or(previous_key);
            previous_key = key;
            (priority(&item), key, item)
        })
        .collect();
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    keyed.into_iter().map(|(_, _, item)| item).collect()
}

/// Whether an event moves its chat up the chat list, like a new message: not joins, accepted invites, profile or
/// room changes, nor anything a bridge bot does in a chat (except in your own chat with the bot,
/// `is_bridge_bot_chat`). The importer's and bridges' housekeeping otherwise put chats at the top.
pub fn counts_for_chat_order(sender: &str, content: &EventContent, is_bridge_bot_chat: bool) -> bool {
    match content {
        EventContent::RoomMembership { .. }
        | EventContent::ProfileChange
        | EventContent::State
        | EventContent::FailedToParseState
        | EventContent::Unknown => false,
        _ => !is_bridge_noise(sender, content, None) && (is_bridge_bot_chat || !Network::is_bridge_bot(sender)),
    }
}

#[cfg(test)]
mod tests {
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    use super::*;
    use crate::omnia::event_facts::{MembershipChange, MessageFacts};

    #[derive(Clone, Debug, PartialEq)]
    struct Chat {
        name: String,
        ts: Option<i64>,
        priority: i32,
    }

    fn chat(name: &str, ts: Option<i64>, priority: i32) -> Chat {
        Chat { name: name.to_owned(), ts, priority }
    }

    fn names(chats: Vec<Chat>) -> Vec<String> {
        chats.into_iter().map(|c| c.name).collect()
    }

    #[test]
    fn chats_are_ordered_by_their_latest_message_newest_first() {
        // Server order: "old" was bumped to the top by a bridge backfill.
        let chats = vec![chat("old", Some(100), 1), chat("new", Some(300), 1), chat("middle", Some(200), 1)];
        assert_eq!(names(sorted_by_latest_message(chats, |c| c.ts)), ["new", "middle", "old"]);
    }

    #[test]
    fn a_chat_without_a_latest_message_stays_under_the_chat_above_it() {
        let chats = vec![chat("a", Some(100), 1), chat("unknown", None, 1), chat("b", Some(300), 1)];
        assert_eq!(names(sorted_by_latest_message(chats, |c| c.ts)), ["b", "a", "unknown"]);
        let first = vec![chat("unknown", None, 1), chat("a", Some(100), 1)];
        assert_eq!(names(sorted_by_latest_message(first, |c| c.ts)), ["unknown", "a"]);
    }

    #[test]
    fn ties_keep_the_server_order() {
        let chats = vec![chat("x", Some(5), 1), chat("y", Some(5), 1), chat("z", Some(5), 1)];
        assert_eq!(names(sorted_by_latest_message(chats, |c| c.ts)), ["x", "y", "z"]);
    }

    #[test]
    fn sorting_by_priority_then_latest_message_in_one_pass_matches_the_two_sorts() {
        let mut random = StdRng::seed_from_u64(42);
        for _ in 0..200 {
            let count = random.random_range(0..30);
            let chats: Vec<Chat> = (0..count)
                .map(|i| {
                    let ts = if random.random_range(0..4) == 0 { None } else { Some(random.random_range(0..6)) };
                    chat(&format!("c{i}"), ts, random.random_range(0..3))
                })
                .collect();
            let mut two_passes = sorted_by_latest_message(chats.clone(), |c| c.ts);
            two_passes.sort_by_key(|c| c.priority);
            let one_pass = sorted_by_priority_then_latest_message(chats, |c| c.priority, |c| c.ts);
            assert_eq!(one_pass, two_passes);
        }
    }

    #[test]
    fn priority_comes_first_then_latest_message_with_ties_in_server_order() {
        let chats = vec![
            chat("low", Some(900), 2),
            chat("n1", Some(5), 1),
            chat("unknown", None, 1),
            chat("fav", Some(1), 0),
            chat("n2", Some(5), 1),
        ];
        assert_eq!(
            names(sorted_by_priority_then_latest_message(chats, |c| c.priority, |c| c.ts)),
            ["fav", "n1", "unknown", "n2", "low"]
        );
    }

    const BOT: &str = "@whatsappbot:example.com";
    const GHOST: &str = "@whatsapp_61400000000:example.com";
    const PERSON: &str = "@dom:example.com";

    fn message(body: &str) -> EventContent {
        EventContent::Message(MessageFacts::text(body))
    }

    fn notice(body: &str) -> EventContent {
        EventContent::Message(MessageFacts::notice(body))
    }

    #[test]
    fn only_messages_move_a_chat_up_the_list() {
        assert!(counts_for_chat_order(GHOST, &message("hi"), false));
        assert!(counts_for_chat_order(PERSON, &message("hi"), false));
        let accepted = EventContent::RoomMembership { user_id: PERSON.to_owned(), change: MembershipChange::InvitationAccepted };
        assert!(!counts_for_chat_order(PERSON, &accepted, false));
        assert!(!counts_for_chat_order(PERSON, &EventContent::State, false));
        assert!(!counts_for_chat_order(GHOST, &EventContent::ProfileChange, false));
    }

    #[test]
    fn the_bridge_bots_messages_only_count_in_its_own_chat() {
        assert!(!counts_for_chat_order(BOT, &notice("Successfully logged in"), false));
        assert!(counts_for_chat_order(BOT, &notice("Successfully logged in"), true));
        assert!(!counts_for_chat_order(BOT, &notice("State update for x: CONNECTED"), true));
    }
}
