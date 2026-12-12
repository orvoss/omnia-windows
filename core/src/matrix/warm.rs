//! Live timelines of chats the user just left, kept running for a while so opening one again is instant (like
//! omnia-android's warm timelines): the SDK's timeline already holds the loaded messages and keeps up with the room,
//! so reusing it skips building it again.
//!
//! Chats are put here when they close (leaving the chat, opening another) and taken out when they open. At most
//! [`CAPACITY`] chats are kept, each for [`TTL`]; the one parked longest ago goes first. A chat's entry is dropped
//! when it can no longer be opened from the list: the user leaves or hides it, or signs out.

use std::sync::Arc;
use std::time::{Duration, Instant};

use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk_ui::timeline::Timeline;

/// The most chats kept warm.
pub const CAPACITY: usize = 24;
/// How long a chat stays warm after it closes.
pub const TTL: Duration = Duration::from_secs(30 * 60);

/// The warm timelines, oldest first. Generic over what's kept so the rules can be tested without a Matrix client.
pub struct WarmTimelines<V = Arc<Timeline>> {
    entries: Vec<Entry<V>>,
    capacity: usize,
    ttl: Duration,
}

struct Entry<V> {
    room_id: OwnedRoomId,
    parked_at: Instant,
    value: V,
}

impl<V> Default for WarmTimelines<V> {
    fn default() -> Self {
        Self::new(CAPACITY, TTL)
    }
}

impl<V> WarmTimelines<V> {
    pub fn new(capacity: usize, ttl: Duration) -> Self {
        Self { entries: Vec::new(), capacity, ttl }
    }

    /// Keeps `value` warm for `room_id` (replacing what it had), dropping the oldest past the capacity.
    pub fn park(&mut self, room_id: OwnedRoomId, value: V) {
        self.park_at(room_id, value, Instant::now());
    }

    /// Takes the chat's warm value out, if it has one that hasn't expired.
    pub fn take(&mut self, room_id: &matrix_sdk::ruma::RoomId) -> Option<V> {
        self.take_at(room_id, Instant::now())
    }

    /// Drops these chats' warm values (they were left or hidden).
    pub fn invalidate<'a>(&mut self, rooms: impl IntoIterator<Item = &'a matrix_sdk::ruma::RoomId>) {
        for room in rooms {
            self.entries.retain(|e| e.room_id != room);
        }
    }

    /// Drops everything (signing out).
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    fn park_at(&mut self, room_id: OwnedRoomId, value: V, now: Instant) {
        self.expire(now);
        self.entries.retain(|e| e.room_id != room_id);
        self.entries.push(Entry { room_id, parked_at: now, value });
        if self.entries.len() > self.capacity {
            let over = self.entries.len() - self.capacity;
            self.entries.drain(..over);
        }
    }

    fn take_at(&mut self, room_id: &matrix_sdk::ruma::RoomId, now: Instant) -> Option<V> {
        self.expire(now);
        let at = self.entries.iter().position(|e| e.room_id == room_id)?;
        Some(self.entries.remove(at).value)
    }

    fn expire(&mut self, now: Instant) {
        let ttl = self.ttl;
        self.entries.retain(|e| now.saturating_duration_since(e.parked_at) < ttl);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(n: u32) -> OwnedRoomId {
        OwnedRoomId::try_from(format!("!room{n}:example.org")).unwrap()
    }

    #[test]
    fn a_parked_chat_is_taken_once() {
        let mut warm = WarmTimelines::<u32>::default();
        warm.park(room(1), 10);
        assert_eq!(warm.take(&room(1)), Some(10));
        assert_eq!(warm.take(&room(1)), None);
        assert_eq!(warm.take(&room(2)), None);
        assert!(warm.is_empty());
    }

    #[test]
    fn the_oldest_goes_past_the_capacity() {
        let mut warm = WarmTimelines::<u32>::default();
        for n in 0..(CAPACITY as u32 + 3) {
            warm.park(room(n), n);
        }
        assert_eq!(warm.len(), CAPACITY);
        assert_eq!(warm.take(&room(0)), None);
        assert_eq!(warm.take(&room(2)), None);
        assert_eq!(warm.take(&room(3)), Some(3));
        assert_eq!(warm.take(&room(CAPACITY as u32 + 2)), Some(CAPACITY as u32 + 2));
    }

    #[test]
    fn parking_a_chat_again_makes_it_the_newest() {
        let mut warm = WarmTimelines::<u32>::new(2, TTL);
        warm.park(room(1), 1);
        warm.park(room(2), 2);
        warm.park(room(1), 11);
        warm.park(room(3), 3);
        assert_eq!(warm.len(), 2);
        assert_eq!(warm.take(&room(2)), None);
        assert_eq!(warm.take(&room(1)), Some(11));
        assert_eq!(warm.take(&room(3)), Some(3));
    }

    #[test]
    fn a_chat_goes_cold_after_the_ttl() {
        let start = Instant::now();
        let mut warm = WarmTimelines::<u32>::new(CAPACITY, Duration::from_secs(300));
        warm.park_at(room(1), 1, start);
        warm.park_at(room(2), 2, start + Duration::from_secs(200));
        assert_eq!(warm.take_at(&room(1), start + Duration::from_secs(299)), Some(1));
        warm.park_at(room(1), 1, start);
        // Chat 1 expires at 300 s, chat 2 (parked at 200 s) at 500 s.
        assert_eq!(warm.take_at(&room(1), start + Duration::from_secs(300)), None);
        assert_eq!(warm.take_at(&room(2), start + Duration::from_secs(499)), Some(2));
        warm.park_at(room(2), 2, start + Duration::from_secs(200));
        // Parking another chat drops the expired one even if nothing asked for it.
        warm.park_at(room(3), 3, start + Duration::from_secs(600));
        assert_eq!(warm.len(), 1);
    }

    #[test]
    fn invalidating_drops_those_chats_only() {
        let mut warm = WarmTimelines::<u32>::default();
        for n in 1..=4 {
            warm.park(room(n), n);
        }
        warm.invalidate([room(2).as_ref(), room(4).as_ref(), room(9).as_ref()]);
        assert_eq!(warm.len(), 2);
        assert_eq!(warm.take(&room(2)), None);
        assert_eq!(warm.take(&room(1)), Some(1));
        warm.clear();
        assert!(warm.is_empty());
    }
}
