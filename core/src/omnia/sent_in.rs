//! Whether the user has ever sent a message in a chat. A chat whose latest message is a verification code leaves the
//! inbox for the Codes view, but not a chat the user has written in: that's a real conversation. Port of the decision
//! in omnia-android's `OmniaChatsSentIn` (the lookup itself is in `matrix/sent_in.rs`).
//!
//! A "yes" is kept for good; a "no" is kept with the time of the chat's latest event then, and asked again once a newer
//! one comes (the user may have written from another device or a bridged app).

use std::collections::{HashMap, HashSet};

/// What a room's answer is when the user has sent something there (the others hold the latest event's time).
const SENT: i64 = -1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SentIn {
    answers: HashMap<String, i64>,
}

impl SentIn {
    pub fn from_answers(answers: HashMap<String, i64>) -> Self {
        Self { answers }
    }

    pub fn answers(&self) -> &HashMap<String, i64> {
        &self.answers
    }

    /// The rooms the user has sent a message in.
    pub fn sent_rooms(&self) -> HashSet<String> {
        self.answers.iter().filter(|(_, v)| **v == SENT).map(|(k, _)| k.clone()).collect()
    }

    pub fn has_sent(&self, room: &str) -> bool {
        self.answers.get(room) == Some(&SENT)
    }

    /// Whether the server should be asked about `room`, whose latest event is from `latest_event_time`: it was never
    /// asked, or it said no before a newer event.
    pub fn needs_lookup(&self, room: &str, latest_event_time: Option<i64>) -> bool {
        match self.answers.get(room) {
            None => true,
            Some(&SENT) => false,
            Some(&asked_at) => latest_event_time.unwrap_or(0) > asked_at,
        }
    }

    /// Takes in the server's answer for `room`, asked while its latest event was from `latest_event_time`. Whether
    /// anything that matters changed (a new "yes").
    pub fn record(&mut self, room: &str, sent: bool, latest_event_time: Option<i64>) -> bool {
        let was_sent = self.has_sent(room);
        let value = if sent { SENT } else { latest_event_time.unwrap_or(0) };
        self.answers.insert(room.to_owned(), value);
        sent && !was_sent
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_asked_about_once_and_a_no_again_after_a_newer_event() {
        let mut sent_in = SentIn::default();
        assert!(sent_in.needs_lookup("!a", Some(100)));
        assert!(!sent_in.record("!a", false, Some(100)));
        assert!(!sent_in.needs_lookup("!a", Some(100)));
        assert!(!sent_in.has_sent("!a"));
        assert!(sent_in.needs_lookup("!a", Some(101)));
    }

    #[test]
    fn a_yes_is_kept_for_good() {
        let mut sent_in = SentIn::default();
        assert!(sent_in.record("!a", true, Some(100)));
        assert!(sent_in.has_sent("!a"));
        assert!(!sent_in.needs_lookup("!a", Some(10_000)));
        assert!(!sent_in.record("!a", true, Some(200)));
        assert_eq!(sent_in.sent_rooms(), HashSet::from(["!a".to_owned()]));
    }
}
