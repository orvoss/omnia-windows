//! Port of omnia-android's `mergeTimelineItems` (`MergedTimeline.kt`): a merged chat's timeline, the timelines of all
//! its rooms interleaved by when each message was sent.
//!
//! The main room's items are kept as they are (read marker, start of the chat...), with the other rooms' messages
//! added; [`arranged_for_omnia`](super::timeline_order::arranged_for_omnia) then puts them in send order
//! and rebuilds the day dividers. A room with more history to load could still have messages older than its oldest
//! loaded one, so messages before that are held back until it has loaded more; otherwise they would show without the
//! messages around them.

use super::bridge_noise::is_bridge_noise;
use super::event_facts::EventContent;
use super::network::Network;
use super::timeline_order::{TimelineEventFacts, TimelineItem};

/// One room's loaded timeline items.
#[derive(Clone, Debug)]
pub struct MemberItems<'a> {
    pub room_id: &'a str,
    pub items: Vec<TimelineItem>,
    /// The id of its "start of the chat" item, if it has loaded its whole history; `None` while it has more to load.
    pub start: Option<String>,
}

impl MemberItems<'_> {
    fn has_more(&self) -> bool {
        self.start.is_none()
    }
}

/// The id a message of a room other than the main one gets in the merged timeline: each room numbers its items
/// itself, so the room id makes them unique.
pub fn other_room_id(room_id: &str, unique_id: &str) -> String {
    format!("{room_id}/{unique_id}")
}

/// The room id and the room's own item id of a merged timeline id made by [`other_room_id`], or `None` for the main
/// room's items.
pub fn split_id(id: &str) -> Option<(&str, &str)> {
    id.starts_with('!').then(|| id.split_once('/')).flatten()
}

/// The merged items, oldest first: the main room's items with the other rooms' messages added (ids from
/// [`other_room_id`]), not yet in send order. While any room has more to load, the main room's start of the chat is
/// left out (scrolling up loads more).
pub fn merge_timeline_items(main: &MemberItems<'_>, others: &[MemberItems<'_>]) -> Vec<TimelineItem> {
    if others.is_empty() {
        return main.items.clone();
    }
    let all = || std::iter::once(main).chain(others.iter());
    let cutoff = all()
        .filter(|m| m.has_more())
        .filter_map(|m| m.items.iter().find_map(event).map(|e| e.timestamp))
        .max();
    let shown = |e: &TimelineEventFacts| cutoff.is_none_or(|c| e.timestamp >= c) || e.pending;
    let any_more = all().any(MemberItems::has_more);

    let first_event = main.items.iter().position(|i| event(i).is_some());
    let last_event = main.items.iter().rposition(|i| event(i).is_some());
    let is_start = |i: &TimelineItem| matches!((i, &main.start), (TimelineItem::Other { id }, Some(start)) if id == start);
    let (head, middle, tail): (Vec<&TimelineItem>, &[TimelineItem], &[TimelineItem]) = match (first_event, last_event) {
        (Some(first), Some(last)) => {
            (main.items[..first].iter().collect(), &main.items[first..=last], &main.items[last + 1..])
        }
        // No messages in the main room: its other items stay at the top.
        _ => (main.items.iter().collect(), &[], &[]),
    };

    let mut merged: Vec<TimelineItem> = head.into_iter().filter(|i| !(any_more && is_start(i))).cloned().collect();
    merged.extend(middle.iter().filter(|i| event(i).is_none_or(shown)).cloned());
    for other in others {
        for item in &other.items {
            if let TimelineItem::Event(e) = item
                && shown(e)
            {
                merged.push(TimelineItem::Event(TimelineEventFacts { unique_id: other_room_id(other.room_id, &e.unique_id), ..e.clone() }));
            }
        }
    }
    merged.extend(tail.iter().cloned());
    merged
}

/// The room whose latest loaded message is the newest, which new messages go to unless another room was picked.
/// A real message counts first (not a bridge bot's notice, not bridge noise), so a bridge talking in the other room
/// doesn't move the conversation; with none loaded, any event that isn't noise does.
pub fn latest_message_room<'a>(members: &[MemberItems<'a>]) -> Option<&'a str> {
    let newest = |counts: &dyn Fn(&TimelineEventFacts) -> bool| {
        members
            .iter()
            .flat_map(|m| m.items.iter().filter_map(event).filter(|e| counts(e)).map(move |e| (e.timestamp, m.room_id)))
            .max_by_key(|(timestamp, _)| *timestamp)
            .map(|(_, room)| room)
    };
    newest(&|e| {
        matches!(e.content, EventContent::Message(_))
            && !Network::is_bridge_bot(&e.sender)
            && !is_bridge_noise(&e.sender, &e.content, e.event_id.as_deref())
    })
    .or_else(|| newest(&|e| !is_bridge_noise(&e.sender, &e.content, e.event_id.as_deref())))
}

/// The room of the newest loaded message the other person sent: not yours (`own_user`), a bridge bot's or bridge
/// noise. Sending on another network than that one warns first (omnia-android's `latestIncomingRoom`). The phone also
/// counts stickers; here they are not told apart from other events, so only messages count.
pub fn latest_incoming_room<'a>(members: &[MemberItems<'a>], own_user: &str) -> Option<&'a str> {
    members
        .iter()
        .flat_map(|m| {
            m.items
                .iter()
                .filter_map(event)
                .filter(|e| {
                    matches!(e.content, EventContent::Message(_))
                        && e.sender != own_user
                        && !Network::is_bridge_bot(&e.sender)
                        && !is_bridge_noise(&e.sender, &e.content, e.event_id.as_deref())
                })
                .map(move |e| (e.timestamp, m.room_id))
        })
        .max_by_key(|(timestamp, _)| *timestamp)
        .map(|(_, room)| room)
}

fn event(item: &TimelineItem) -> Option<&TimelineEventFacts> {
    match item {
        TimelineItem::Event(e) => Some(e),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::event_facts::{EventContent, MessageFacts, MessageKind};

    const A: &str = "!a:example.com";
    const B: &str = "!b:example.com";

    fn event(name: &str, timestamp: i64) -> TimelineItem {
        TimelineItem::Event(TimelineEventFacts {
            unique_id: name.to_owned(),
            event_id: Some(format!("${name}")),
            sender: "@whatsapp_1:example.com".to_owned(),
            sender_name: "Alice".to_owned(),
            timestamp,
            content: EventContent::Message(MessageFacts::text(name)),
            pending: false,
        })
    }

    fn member(room_id: &str, items: Vec<TimelineItem>, has_more: bool) -> MemberItems<'_> {
        MemberItems { room_id, items, start: (!has_more).then(|| format!("{room_id} start")) }
    }

    fn names(items: &[TimelineItem]) -> Vec<String> {
        items.iter().filter_map(super::event).map(|e| e.unique_id.clone()).collect()
    }

    #[test]
    fn messages_from_both_rooms_are_all_there_with_unique_ids() {
        let merged = merge_timeline_items(
            &member(A, vec![event("a1", 10), event("a2", 30)], false),
            &[member(B, vec![event("b1", 20), event("b2", 40)], false)],
        );
        assert_eq!(names(&merged), ["a1", "a2", &other_room_id(B, "b1"), &other_room_id(B, "b2")]);
        // In send order once arranged.
        let arranged = crate::omnia::timeline_order::arranged_for_omnia(&merged, None, false, |_| 0).unwrap();
        assert_eq!(names(&arranged), ["a1", &other_room_id(B, "b1"), "a2", &other_room_id(B, "b2")]);
    }

    #[test]
    fn messages_older_than_a_rooms_loaded_history_wait_until_it_has_loaded_more() {
        // Room A could have more messages before 25, so b1 (at 20) isn't shown yet.
        let merged = merge_timeline_items(
            &member(A, vec![event("a1", 25), event("a2", 30)], true),
            &[member(B, vec![event("b1", 20), event("b2", 40)], false)],
        );
        assert_eq!(names(&merged), ["a1", "a2", &other_room_id(B, "b2")]);
    }

    #[test]
    fn messages_being_sent_always_show() {
        let mut sending = event("b1", 5);
        if let TimelineItem::Event(e) = &mut sending {
            e.pending = true;
        }
        let merged = merge_timeline_items(&member(A, vec![event("a1", 25)], true), &[member(B, vec![sending], false)]);
        assert_eq!(names(&merged), ["a1", &other_room_id(B, "b1")]);
    }

    #[test]
    fn the_main_rooms_start_goes_while_another_room_has_more_to_load() {
        let main = member(A, vec![TimelineItem::Other { id: format!("{A} start") }, event("a1", 30)], false);
        let merged = merge_timeline_items(&main, &[member(B, vec![event("b1", 40)], true)]);
        assert!(!merged.iter().any(|i| matches!(i, TimelineItem::Other { .. })));
        // Once every room has loaded everything, it's back.
        let merged = merge_timeline_items(&main, &[member(B, vec![event("b1", 40)], false)]);
        assert!(matches!(&merged[0], TimelineItem::Other { id } if id == &format!("{A} start")));
    }

    #[test]
    fn items_after_the_main_rooms_last_message_stay_at_the_bottom() {
        let main = member(A, vec![event("a1", 10), TimelineItem::Other { id: "read marker".into() }], false);
        let merged = merge_timeline_items(&main, &[member(B, vec![event("b1", 20)], false)]);
        assert!(matches!(merged.last(), Some(TimelineItem::Other { id }) if id == "read marker"));
    }

    #[test]
    fn ids_of_other_rooms_split_back() {
        assert_eq!(split_id(&other_room_id(B, "12")), Some((B, "12")));
        assert_eq!(split_id("12"), None);
    }

    #[test]
    fn new_messages_go_to_the_room_of_the_latest_message_not_of_bridge_noise() {
        let mut notice = event("State update for +61400000000: CONNECTED", 99);
        if let TimelineItem::Event(e) = &mut notice {
            e.sender = "@whatsappbot:example.com".into();
            e.content = EventContent::Message(MessageFacts { kind: MessageKind::Notice, ..MessageFacts::text(&e.unique_id) });
        }
        let members = [member(A, vec![event("a1", 10), notice], false), member(B, vec![event("b1", 20)], false)];
        assert_eq!(latest_message_room(&members), Some(B));
    }

    #[test]
    fn the_latest_incoming_room_is_where_the_other_person_last_wrote_not_where_you_did() {
        let mut mine = event("b1", 20);
        if let TimelineItem::Event(e) = &mut mine {
            e.sender = "@me:example.com".into();
        }
        let members = [member(A, vec![event("a1", 10)], false), member(B, vec![mine], false)];
        assert_eq!(latest_incoming_room(&members, "@me:example.com"), Some(A));
        assert_eq!(latest_message_room(&members), Some(B));
    }

    #[test]
    fn the_latest_incoming_room_ignores_bridge_bots_and_is_none_before_a_message_loads() {
        let mut bot = event("b1", 20);
        if let TimelineItem::Event(e) = &mut bot {
            e.sender = "@whatsappbot:example.com".into();
        }
        let members = [member(A, vec![], false), member(B, vec![bot], false)];
        assert_eq!(latest_incoming_room(&members, "@me:example.com"), None);
    }

    #[test]
    fn new_messages_ignore_a_newer_bridge_bot_notice_that_is_not_quiet_noise() {
        let mut notice = event("Your message was not bridged", 99);
        if let TimelineItem::Event(e) = &mut notice {
            e.sender = "@whatsappbot:example.com".into();
            e.content = EventContent::Message(MessageFacts { kind: MessageKind::Notice, ..MessageFacts::text(&e.unique_id) });
        }
        let members = [member(A, vec![event("a1", 20)], false), member(B, vec![event("b1", 10), notice], false)];
        assert_eq!(latest_message_room(&members), Some(A));
        // With no real message loaded, the notice still gives a room.
        let only_notice = [member(A, vec![], false), member(B, vec![members[1].items[1].clone()], false)];
        assert_eq!(latest_message_room(&only_notice), Some(B));
    }
}
