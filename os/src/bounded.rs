//! A map that keeps at most a set number of entries, letting go of the oldest first, for the notifications omnia
//! keeps track of while they're on screen (the user may never touch most of them).

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

pub(crate) struct Bounded<K, V> {
    max: usize,
    map: HashMap<K, V>,
    /// Keys from oldest to newest. A key put in again moves to the back.
    order: VecDeque<K>,
}

impl<K: Clone + Eq + Hash, V> Bounded<K, V> {
    pub(crate) fn new(max: usize) -> Self {
        Bounded { max: max.max(1), map: HashMap::new(), order: VecDeque::new() }
    }

    /// Puts `value` in under `key` as the newest entry, and returns the oldest ones let go to make room.
    pub(crate) fn insert(&mut self, key: K, value: V) -> Vec<(K, V)> {
        if self.map.insert(key.clone(), value).is_some() {
            self.order.retain(|k| *k != key);
        }
        self.order.push_back(key);
        let mut evicted = Vec::new();
        while self.map.len() > self.max {
            let Some(oldest) = self.order.pop_front() else { break };
            if let Some(value) = self.map.remove(&oldest) {
                evicted.push((oldest, value));
            }
        }
        evicted
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn get(&self, key: &K) -> Option<&V> {
        self.map.get(key)
    }

    pub(crate) fn remove(&mut self, key: &K) -> Option<V> {
        let value = self.map.remove(key)?;
        self.order.retain(|k| k != key);
        Some(value)
    }

    /// Removes the entries `f` picks, returning them.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn remove_where(&mut self, mut f: impl FnMut(&K, &V) -> bool) -> Vec<(K, V)> {
        let keys: Vec<K> = self.map.iter().filter(|(k, v)| f(k, v)).map(|(k, _)| k.clone()).collect();
        keys.into_iter().filter_map(|k| self.remove(&k).map(|v| (k, v))).collect()
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub(crate) fn values(&self) -> impl Iterator<Item = &V> {
        self.map.values()
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn len(&self) -> usize {
        self.map.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_oldest_go_first_and_the_recent_stay() {
        let mut shown = Bounded::new(3);
        assert!(shown.insert("a", 1).is_empty());
        assert!(shown.insert("b", 2).is_empty());
        assert!(shown.insert("c", 3).is_empty());
        // Shown again: "a" is now the newest, so "b" goes when "d" comes.
        assert!(shown.insert("a", 10).is_empty());
        assert_eq!(shown.insert("d", 4), vec![("b", 2)]);
        assert_eq!(shown.len(), 3);
        assert_eq!(shown.get(&"a"), Some(&10));
        assert_eq!(shown.get(&"c"), Some(&3));
        assert_eq!(shown.get(&"d"), Some(&4));
        assert!(shown.get(&"b").is_none());
    }

    #[test]
    fn removing_keeps_the_order_of_the_rest() {
        let mut shown = Bounded::new(2);
        shown.insert(1, "one");
        shown.insert(2, "two");
        assert_eq!(shown.remove(&1), Some("one"));
        assert_eq!(shown.remove(&1), None);
        assert!(shown.insert(3, "three").is_empty());
        assert_eq!(shown.insert(4, "four"), vec![(2, "two")]);
        assert_eq!(shown.remove_where(|_, v| *v == "four"), vec![(4, "four")]);
        assert_eq!(shown.len(), 1);
    }

    #[test]
    fn a_long_run_never_grows_past_the_limit() {
        let mut shown = Bounded::new(200);
        for i in 0..10_000 {
            shown.insert(i, ());
        }
        assert_eq!(shown.len(), 200);
        assert_eq!(shown.order.len(), 200);
        assert!(shown.get(&9_999).is_some() && shown.get(&9_800).is_some() && shown.get(&9_799).is_none());
    }
}
