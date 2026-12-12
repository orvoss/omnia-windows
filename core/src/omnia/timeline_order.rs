//! Port of omnia-android's `TimelineOrder`.
//!
//! Arranges a chat's timeline items (oldest first, as the SDK gives them) the way omnia shows them, like Beeper:
//!
//! - Messages are in the order they were sent (`origin_server_ts`), not the order the server stored them, so history
//!   a bridge backfills lands where it belongs instead of below newer messages. Ties keep the server's order.
//!   Messages still being sent, or that failed to send, stay at the bottom.
//! - Bridge housekeeping and ads ([`super::bridge_noise::is_bridge_noise`]) are hidden; hidden ads are noted for
//!   Settings' "Recently hidden" ([`AdFilter::note_hidden`]).
//! - Day dividers are rebuilt for the new order; the `day_of` function gives the day a timestamp falls on.
//!
//! Items before the first message (room beginning, loading indicator) stay at the top and items after the last one
//! (loading and typing indicators) stay at the bottom. Other items, like the read marker, move with the message they
//! followed.

use super::bridge_noise::is_bridge_housekeeping;
use super::event_facts::EventContent;
use super::reported_ads::AdFilter;

/// A message or other event in a timeline. The glue fills it from the SDK's event timeline item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineEventFacts {
    /// The item's unique ID in the SDK's timeline, so the glue can map the result back to its items.
    pub unique_id: String,
    /// The event's ID (`None` while it's being sent).
    pub event_id: Option<String>,
    pub sender: String,
    /// The sender's name, for Settings' "Recently hidden" ads.
    pub sender_name: String,
    /// `origin_server_ts`, ms.
    pub timestamp: i64,
    pub content: EventContent,
    /// Still being sent, or failed to send: the item has a local send state that isn't `Sent`.
    pub pending: bool,
}

/// One item of a timeline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineItem {
    Event(TimelineEventFacts),
    /// A day divider: `timestamp` is its first message's time. With `time_gap`, a divider with just the time, before a
    /// message sent [`TIME_GAP_MS`] or more after the one before it on the same day (like Google Messages).
    DayDivider { id: String, timestamp: i64, time_gap: bool },
    /// Any other virtual item (read marker, loading or typing indicator...), kept as the glue made it. `id` is its
    /// unique ID.
    Other { id: String },
}

impl TimelineItem {
    fn is_day_divider(&self) -> bool {
        matches!(self, TimelineItem::DayDivider { .. })
    }

    fn event(&self) -> Option<&TimelineEventFacts> {
        match self {
            TimelineItem::Event(event) => Some(event),
            _ => None,
        }
    }
}

/// The day `timestamp` falls on, as days since the epoch, in the time zone whose offset from UTC at that time is
/// `utc_offset_ms` (Kotlin: `TimeZone.getDefault().getOffset(timestamp)`).
pub fn local_day(timestamp: i64, utc_offset_ms: i64) -> i64 {
    (timestamp + utc_offset_ms).div_euclid(DAY_MILLIS)
}

const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// A gap between two messages of the same day that gets a divider with the time (omnia-android's
/// `OMNIA_TIME_GAP_MILLIS`).
pub const TIME_GAP_MS: i64 = 60 * 60 * 1000;

/// The items in omnia's order, or `None` when there are no events (the caller keeps its own list). The list is always
/// rebuilt, as the SDK's day dividers carry no time and know nothing of the gaps. `time_gap_ms` is the gap that gets a
/// time divider (`None` for none). With `show_hidden` (the chat menu's "Show deleted and hidden messages"), bridge
/// housekeeping and ads stay in.
pub fn arranged_for_omnia(
    items: &[TimelineItem],
    time_gap_ms: Option<i64>,
    show_hidden: bool,
    day_of: impl Fn(i64) -> i64,
) -> Option<Vec<TimelineItem>> {
    let first_event = items.iter().position(|i| i.event().is_some())?;
    let last_event = items.iter().rposition(|i| i.event().is_some())?;

    struct Block<'a> {
        event: &'a TimelineEventFacts,
        followers: Vec<&'a TimelineItem>,
    }
    let mut sent: Vec<Block> = Vec::new();
    let mut pending: Vec<Block> = Vec::new();
    // Where the last event went: the followers belong to it.
    let mut current: Option<(bool, usize)> = None;
    for item in &items[first_event..=last_event] {
        match item {
            TimelineItem::Event(event) => {
                let block = Block { event, followers: Vec::new() };
                if event.pending {
                    pending.push(block);
                    current = Some((true, pending.len() - 1));
                } else {
                    sent.push(block);
                    current = Some((false, sent.len() - 1));
                }
            }
            TimelineItem::DayDivider { .. } => {}
            other => {
                if let Some((is_pending, index)) = current {
                    let list = if is_pending { &mut pending } else { &mut sent };
                    list[index].followers.push(other);
                }
            }
        }
    }
    // Runs on every update of the chat: sort (stable, so ties keep the server's order) only when something is out of
    // order.
    if !sent.windows(2).all(|w| w[0].event.timestamp <= w[1].event.timestamp) {
        sent.sort_by_key(|block| block.event.timestamp);
    }

    let mut out: Vec<TimelineItem> = items[..first_event].iter().filter(|i| !i.is_day_divider()).cloned().collect();
    let mut previous_day: Option<i64> = None;
    // The last shown message's time: hidden bridge housekeeping doesn't count.
    let mut previous_timestamp: Option<i64> = None;
    let ads = AdFilter::current();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    for block in sent.iter().chain(pending.iter()) {
        let event = block.event;
        let is_noise = (is_bridge_housekeeping(&event.sender, &event.content) && !show_hidden)
            || match &event.content {
                EventContent::Message(message) => {
                    let reason = ads.reason_for(&event.sender, message, event.event_id.as_deref());
                    if let (Some(reason), Some(id)) = (&reason, &event.event_id) {
                        AdFilter::note_hidden(id, &event.sender_name, message, reason.clone(), now);
                    }
                    reason.is_some() && !show_hidden
                }
                _ => false,
            };
        if !is_noise {
            let day = day_of(event.timestamp);
            if previous_day != Some(day) {
                out.push(TimelineItem::DayDivider {
                    id: format!("omnia_day_divider_{day}"),
                    timestamp: event.timestamp,
                    time_gap: false,
                });
                previous_day = Some(day);
            } else if let (Some(gap), Some(previous)) = (time_gap_ms, previous_timestamp)
                && event.timestamp - previous >= gap
            {
                out.push(TimelineItem::DayDivider {
                    id: format!("omnia_time_gap_{}", event.unique_id),
                    timestamp: event.timestamp,
                    time_gap: true,
                });
            }
            previous_timestamp = Some(event.timestamp);
            out.push(TimelineItem::Event(event.clone()));
        }
        out.extend(block.followers.iter().map(|f| (*f).clone()));
    }
    out.extend(items[last_event + 1..].iter().filter(|i| !i.is_day_divider()).cloned());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::event_facts::MessageFacts;

    // One "day" is 100 ms here, so timestamps 0-99 are day 0, 100-199 are day 1...
    fn arranged(items: &[TimelineItem]) -> Option<Vec<TimelineItem>> {
        arranged_for_omnia(items, None, false, |t| t / 100)
    }

    fn event(name: &str, timestamp: i64) -> TimelineItem {
        event_with(name, timestamp, "@alice:example.com", EventContent::Message(MessageFacts::text(name)), false)
    }

    fn event_with(name: &str, timestamp: i64, sender: &str, content: EventContent, pending: bool) -> TimelineItem {
        TimelineItem::Event(TimelineEventFacts {
            unique_id: name.to_owned(),
            event_id: Some(format!("${name}")),
            sender: sender.to_owned(),
            sender_name: sender.to_owned(),
            timestamp,
            content,
            pending,
        })
    }

    fn day_divider(timestamp: i64) -> TimelineItem {
        TimelineItem::DayDivider { id: format!("day_{timestamp}"), timestamp, time_gap: false }
    }

    fn other(id: &str) -> TimelineItem {
        TimelineItem::Other { id: id.to_owned() }
    }

    fn describe(items: &[TimelineItem]) -> Vec<String> {
        items
            .iter()
            .map(|item| match item {
                TimelineItem::Event(e) => e.unique_id.clone(),
                TimelineItem::DayDivider { timestamp, time_gap: false, .. } => format!("day {}", timestamp / 100),
                TimelineItem::DayDivider { timestamp, time_gap: true, .. } => format!("time {timestamp}"),
                TimelineItem::Other { id } => id.clone(),
            })
            .collect()
    }

    #[test]
    fn a_timeline_already_in_send_order_keeps_its_order_with_dividers_at_its_first_messages() {
        let items = [day_divider(0), event("a", 10), event("b", 20), other("read marker"), event("c", 30)];
        let arranged = arranged(&items).unwrap();
        assert_eq!(describe(&arranged), ["day 0", "a", "b", "read marker", "c"]);
        // The divider carries the day's first message's time, to show it.
        assert!(matches!(arranged[0], TimelineItem::DayDivider { timestamp: 10, .. }));
    }

    #[test]
    fn a_gap_of_the_time_gap_or_more_within_a_day_gets_a_time_divider() {
        let noise = event_with(
            "noise",
            50,
            "@whatsappbot:example.com",
            EventContent::Message(MessageFacts::notice("State update for +61400000000: CONNECTED")),
            false,
        );
        // Days are 100 long; the gap is 30. Hidden housekeeping doesn't break a gap; a new day gets its own divider.
        let items = [event("a", 10), event("b", 39), noise, event("c", 70), event("d", 100), event("e", 199)];
        let arranged = arranged_for_omnia(&items, Some(30), false, |t| t / 100).unwrap();
        assert_eq!(describe(&arranged), ["day 0", "a", "b", "time 70", "c", "day 1", "d", "time 199", "e"]);
        assert_eq!(describe(&arranged_for_omnia(&items, None, false, |t| t / 100).unwrap()), ["day 0", "a", "b", "c", "day 1", "d", "e"]);
    }

    #[test]
    fn bridge_noise_is_left_in_when_hidden_messages_are_shown() {
        let noise = event_with(
            "noise",
            15,
            "@whatsappbot:example.com",
            EventContent::Message(MessageFacts::notice("State update for +61400000000: CONNECTED")),
            false,
        );
        let items = [event("a", 10), noise, event("b", 20)];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "a", "b"]);
        assert_eq!(describe(&arranged_for_omnia(&items, None, true, |t| t / 100).unwrap()), ["day 0", "a", "noise", "b"]);
    }

    #[test]
    fn backfilled_messages_move_up_to_when_they_were_sent_with_new_day_dividers() {
        // "old" was backfilled by a bridge, so the server stored it after "new".
        let items = [day_divider(250), event("new", 250), event("old", 50)];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "old", "day 2", "new"]);
    }

    #[test]
    fn items_around_the_messages_stay_at_the_top_and_bottom() {
        let items = [other("loading BACKWARDS"), event("b", 20), event("a", 10), other("typing")];
        assert_eq!(describe(&arranged(&items).unwrap()), ["loading BACKWARDS", "day 0", "a", "b", "typing"]);
    }

    #[test]
    fn the_read_marker_moves_with_the_message_it_followed() {
        let items = [event("b", 20), other("read marker"), event("c", 30), event("a", 10)];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "a", "b", "read marker", "c"]);
    }

    #[test]
    fn messages_not_sent_yet_stay_at_the_bottom() {
        let failed = event_with("failed", 5, "@alice:example.com", EventContent::Message(MessageFacts::text("failed")), true);
        let items = [event("b", 20), event("a", 10), failed];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "a", "b", "failed"]);
    }

    #[test]
    fn bridge_noise_is_hidden() {
        let noise = event_with(
            "noise",
            15,
            "@whatsappbot:example.com",
            EventContent::Message(MessageFacts::notice("State update for +61400000000: CONNECTED")),
            false,
        );
        let items = [event("a", 10), noise, event("b", 20)];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "a", "b"]);
    }

    #[test]
    fn the_sdks_dividers_are_replaced_and_a_list_without_events_is_left_alone() {
        let items = [day_divider(0), event("a", 10), event("b", 120)];
        assert_eq!(describe(&arranged(&items).unwrap()), ["day 0", "a", "day 1", "b"]);
        assert_eq!(arranged(&[other("loading")]), None);
    }

    #[test]
    fn days_are_counted_in_the_local_time_zone() {
        assert_eq!(local_day(0, 0), 0);
        assert_eq!(local_day(DAY_MILLIS - 1, 0), 0);
        assert_eq!(local_day(DAY_MILLIS - 1, 10 * 3_600_000), 1);
        assert_eq!(local_day(-1, 0), -1);
    }
}
