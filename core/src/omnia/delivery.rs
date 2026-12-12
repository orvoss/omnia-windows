//! Port of omnia-android's `OmniaDelivery.kt`: whether the bridge handed one of your messages to its network, like
//! Beeper's delivered and failed marks (omnia-server's `omnia delivery-status-setup` turns them on in the bridges).
//!
//! A bridge bot's read receipt sits on the latest event it has handled, so every own message up to that event's time
//! was delivered. A bridge error notice ("⚠️ Your message was not bridged: ..."), replying to a message, marks that
//! message as failed. In a merged chat each room is looked at on its own, so one network's receipt doesn't mark another
//! network's older messages.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    /// The bridge bot sent a read receipt for it or a later event.
    Delivered,
    /// The bridge answered it with an error notice.
    Failed,
}

/// What an event says about delivery; every event of the timeline (the bridge's own are mostly hidden).
#[derive(Clone, Debug, Default)]
pub struct DeliveryFact {
    /// The room it's in (a merged chat has several).
    pub room: String,
    pub event_id: Option<String>,
    pub own: bool,
    pub timestamp: u64,
    /// A bridge bot's read receipt is on it.
    pub bridge_receipt: bool,
    /// It's a bridge bot's error notice replying to this event.
    pub bridge_error_for: Option<String>,
}

/// The mark of each fact (`None` for any that isn't an own message with an event id, or has none yet).
pub fn delivery_marks(facts: &[DeliveryFact]) -> Vec<Option<Delivery>> {
    let mut delivered_up_to: HashMap<&str, u64> = HashMap::new();
    let mut failed: HashSet<&str> = HashSet::new();
    for fact in facts {
        if fact.bridge_receipt {
            let latest = delivered_up_to.entry(fact.room.as_str()).or_insert(fact.timestamp);
            *latest = (*latest).max(fact.timestamp);
        }
        if let Some(event_id) = &fact.bridge_error_for {
            failed.insert(event_id.as_str());
        }
    }
    facts
        .iter()
        .map(|fact| {
            let event_id = fact.event_id.as_deref().filter(|_| fact.own)?;
            if failed.contains(event_id) {
                Some(Delivery::Failed)
            } else if delivered_up_to.get(fact.room.as_str()).is_some_and(|&t| fact.timestamp <= t) {
                Some(Delivery::Delivered)
            } else {
                None
            }
        })
        .collect()
}

/// mautrix's "⚠️ Your message was not bridged: ..." and "... may not have been bridged ...".
pub fn is_bridge_error_notice(body: &str) -> bool {
    body.starts_with('⚠') && body.contains("bridged")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(id: &str, time: u64, receipt: bool) -> DeliveryFact {
        DeliveryFact { event_id: Some(id.into()), own: true, timestamp: time, bridge_receipt: receipt, ..Default::default() }
    }

    #[test]
    fn messages_up_to_the_bridge_bots_receipt_are_delivered_a_refused_one_failed() {
        let error = DeliveryFact {
            event_id: Some("$err".into()),
            timestamp: 4,
            bridge_error_for: Some("$c".into()),
            ..Default::default()
        };
        let facts = [fact("$a", 1, false), fact("$b", 2, true), fact("$c", 3, false), error];
        assert_eq!(
            delivery_marks(&facts),
            vec![Some(Delivery::Delivered), Some(Delivery::Delivered), Some(Delivery::Failed), None]
        );
    }

    #[test]
    fn a_bridge_receipt_in_one_room_does_not_mark_another_rooms_messages_delivered() {
        let main = DeliveryFact { room: "!main:s".into(), ..fact("$main", 1, false) };
        let other = DeliveryFact { room: "!other:s".into(), ..fact("$other", 2, true) };
        assert_eq!(delivery_marks(&[main, other]), vec![None, Some(Delivery::Delivered)]);
    }

    #[test]
    fn others_messages_and_messages_without_an_event_id_get_no_mark() {
        let theirs = DeliveryFact { own: false, ..fact("$t", 1, false) };
        let local = DeliveryFact { event_id: None, ..fact("$x", 1, false) };
        let receipt = fact("$r", 5, true);
        assert_eq!(delivery_marks(&[theirs, local, receipt]), vec![None, None, Some(Delivery::Delivered)]);
    }

    #[test]
    fn error_notices_are_told_by_their_warning_sign_and_bridged() {
        assert!(is_bridge_error_notice("⚠️ Your message was not bridged: too large"));
        assert!(is_bridge_error_notice("⚠️ Your message may not have been bridged"));
        assert!(!is_bridge_error_notice("Your message was not bridged"));
        assert!(!is_bridge_error_notice("⚠️ Something else"));
    }
}
