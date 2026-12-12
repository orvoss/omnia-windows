//! Lists go to the UI as diffs, never whole, so a new message doesn't re-render the inbox.

use eyeball_im::VectorDiff;
use serde::Serialize;

/// A serialisable [`VectorDiff`]. The UI applies these in order (`ui/src/lib/diff.ts`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ListDiff<T> {
    Append { values: Vec<T> },
    Clear,
    PushFront { value: T },
    PushBack { value: T },
    PopFront,
    PopBack,
    Insert { index: usize, value: T },
    Set { index: usize, value: T },
    Remove { index: usize },
    Truncate { length: usize },
    Reset { values: Vec<T> },
}

impl<T> ListDiff<T> {
    /// Converts an SDK diff, mapping its values with `f`.
    pub fn from_vector_diff<S: Clone>(diff: VectorDiff<S>, mut f: impl FnMut(S) -> T) -> Self {
        match diff {
            VectorDiff::Append { values } => Self::Append { values: values.into_iter().map(f).collect() },
            VectorDiff::Clear => Self::Clear,
            VectorDiff::PushFront { value } => Self::PushFront { value: f(value) },
            VectorDiff::PushBack { value } => Self::PushBack { value: f(value) },
            VectorDiff::PopFront => Self::PopFront,
            VectorDiff::PopBack => Self::PopBack,
            VectorDiff::Insert { index, value } => Self::Insert { index, value: f(value) },
            VectorDiff::Set { index, value } => Self::Set { index, value: f(value) },
            VectorDiff::Remove { index } => Self::Remove { index },
            VectorDiff::Truncate { length } => Self::Truncate { length },
            VectorDiff::Reset { values } => Self::Reset { values: values.into_iter().map(f).collect() },
        }
    }

    /// The values this diff carries.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        let values: Vec<&T> = match self {
            Self::Append { values } | Self::Reset { values } => values.iter().collect(),
            Self::PushFront { value } | Self::PushBack { value } | Self::Insert { value, .. } | Self::Set { value, .. } => {
                vec![value]
            }
            _ => Vec::new(),
        };
        values.into_iter()
    }

    /// The same diff with its values mapped by `f`, in the order [`Self::values`] gives them.
    pub fn map<U>(self, mut f: impl FnMut(T) -> U) -> ListDiff<U> {
        match self {
            Self::Append { values } => ListDiff::Append { values: values.into_iter().map(f).collect() },
            Self::Clear => ListDiff::Clear,
            Self::PushFront { value } => ListDiff::PushFront { value: f(value) },
            Self::PushBack { value } => ListDiff::PushBack { value: f(value) },
            Self::PopFront => ListDiff::PopFront,
            Self::PopBack => ListDiff::PopBack,
            Self::Insert { index, value } => ListDiff::Insert { index, value: f(value) },
            Self::Set { index, value } => ListDiff::Set { index, value: f(value) },
            Self::Remove { index } => ListDiff::Remove { index },
            Self::Truncate { length } => ListDiff::Truncate { length },
            Self::Reset { values } => ListDiff::Reset { values: values.into_iter().map(f).collect() },
        }
    }

    /// Applies this diff to `list`, as the UI does. Used by tests and by the core's own mirrors of a list.
    pub fn apply(self, list: &mut Vec<T>) {
        match self {
            Self::Append { values } => list.extend(values),
            Self::Clear => list.clear(),
            Self::PushFront { value } => list.insert(0, value),
            Self::PushBack { value } => list.push(value),
            Self::PopFront => {
                if !list.is_empty() {
                    list.remove(0);
                }
            }
            Self::PopBack => {
                list.pop();
            }
            Self::Insert { index, value } => list.insert(index.min(list.len()), value),
            Self::Set { index, value } => {
                if let Some(slot) = list.get_mut(index) {
                    *slot = value;
                }
            }
            Self::Remove { index } => {
                if index < list.len() {
                    list.remove(index);
                }
            }
            Self::Truncate { length } => list.truncate(length),
            Self::Reset { values } => *list = values,
        }
    }
}

/// The diffs that turn `old` into `new`, for lists the core arranges itself (the SDK's diffs no longer apply once
/// omnia has reordered and grouped the rooms). Items are matched by `key`: a kept item whose value changed is a
/// `Set`, a moved one a `Remove` and an `Insert`, so the UI keeps its rows. When that would take more steps than
/// sending the list again, it's one `Reset`. Empty when nothing changed.
pub fn keyed<T: Clone + PartialEq, K: Eq + std::hash::Hash>(old: &[T], new: &[T], key: impl Fn(&T) -> K) -> Vec<ListDiff<T>> {
    use std::collections::HashSet;

    if old == new {
        return Vec::new();
    }
    let limit = new.len() / 2 + 8;
    let reset = || vec![ListDiff::Reset { values: new.to_vec() }];
    // Matching by key needs each key once: with a repeated key, rows the old list had too many of would stay.
    let unique = |list: &[T]| {
        let mut seen = HashSet::with_capacity(list.len());
        list.iter().all(|item| seen.insert(key(item)))
    };
    if !unique(old) || !unique(new) {
        return reset();
    }
    let mut diffs = Vec::new();

    // Gone items first, from the back so the indices stay right.
    let wanted: HashSet<K> = new.iter().map(&key).collect();
    let mut current: Vec<&T> = Vec::with_capacity(old.len());
    let mut removed = Vec::new();
    for (index, item) in old.iter().enumerate() {
        if wanted.contains(&key(item)) {
            current.push(item);
        } else {
            removed.push(index);
        }
    }
    for index in removed.into_iter().rev() {
        diffs.push(ListDiff::Remove { index });
        if diffs.len() > limit {
            return reset();
        }
    }

    // Then walk the new order: same key in place (maybe changed), moved from further down, or new.
    for (index, item) in new.iter().enumerate() {
        let k = key(item);
        match current.get(index) {
            Some(existing) if key(existing) == k => {
                if *existing != item {
                    diffs.push(ListDiff::Set { index, value: item.clone() });
                }
            }
            _ => {
                if let Some(from) = current.iter().skip(index + 1).position(|c| key(c) == k).map(|p| p + index + 1) {
                    current.remove(from);
                    diffs.push(ListDiff::Remove { index: from });
                }
                current.insert(index, item);
                diffs.push(ListDiff::Insert { index, value: item.clone() });
            }
        }
        if diffs.len() > limit {
            return reset();
        }
    }
    diffs
}

#[cfg(test)]
mod tests {
    use super::*;
    use eyeball_im::{ObservableVector, Vector};
    use futures_util::StreamExt;

    #[test]
    fn serialises_with_an_op_tag() {
        let json = serde_json::to_string(&ListDiff::Insert { index: 2, value: "a" }).unwrap();
        assert_eq!(json, r#"{"op":"insert","index":2,"value":"a"}"#);
        assert_eq!(serde_json::to_string(&ListDiff::<u8>::PopFront).unwrap(), r#"{"op":"popFront"}"#);
    }

    fn check_keyed(old: &[(u32, &'static str)], new: &[(u32, &'static str)]) -> usize {
        let diffs = keyed(old, new, |item| item.0);
        let resets = diffs.iter().filter(|d| matches!(d, ListDiff::Reset { .. })).count();
        let count = diffs.len();
        let mut mirror = old.to_vec();
        diffs.into_iter().for_each(|d| d.apply(&mut mirror));
        assert_eq!(mirror, new, "from {old:?}");
        if resets > 0 { usize::MAX } else { count }
    }

    #[test]
    fn keyed_diffs_rebuild_the_new_list() {
        let a = (1, "a");
        let b = (2, "b");
        let c = (3, "c");
        let d = (4, "d");
        assert_eq!(check_keyed(&[a, b, c], &[a, b, c]), 0);
        assert_eq!(check_keyed(&[a, b, c], &[a, (2, "B"), c]), 1, "a changed value is one Set");
        assert_eq!(check_keyed(&[a, b, c], &[c, a, b]), 2, "a chat moving to the top is a Remove and an Insert");
        assert_eq!(check_keyed(&[a, b, c], &[a, c]), 1);
        assert_eq!(check_keyed(&[a, b, c], &[d, a, b, c]), 1);
        check_keyed(&[], &[a, b]);
        check_keyed(&[a, b], &[]);
        check_keyed(&[a, b, c, d], &[d, c, b, a]);
        check_keyed(&[a, b, c, d], &[b, (4, "D"), a]);
    }

    #[test]
    fn keyed_diffs_with_a_repeated_key_are_a_reset() {
        let a = (1, "a");
        let b = (2, "b");
        // Matched by key, [a, a] -> [a] left the second a in the UI.
        assert_eq!(check_keyed(&[a, a, b], &[a, b]), usize::MAX);
        assert_eq!(check_keyed(&[a, b], &[a, b, a]), usize::MAX);
    }

    #[test]
    fn keyed_diffs_fall_back_to_a_reset_when_everything_changed() {
        let old: Vec<(u32, &str)> = (0..40).map(|i| (i, "x")).collect();
        let new: Vec<(u32, &str)> = (0..40).rev().map(|i| (i, "x")).collect();
        let diffs = keyed(&old, &new, |item| item.0);
        assert!(matches!(diffs.as_slice(), [ListDiff::Reset { .. }]));
    }

    #[test]
    fn keyed_diffs_match_random_changes() {
        // A small deterministic generator, so no dev-dependency is needed.
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        for _ in 0..500 {
            let old: Vec<(u32, &str)> = (0..next(12) as u32).filter(|_| next(4) > 0).map(|i| (i, "o")).collect();
            let mut new: Vec<(u32, &str)> = Vec::new();
            for &(k, v) in &old {
                if next(5) > 0 {
                    new.push((k, if next(4) == 0 { "n" } else { v }));
                }
            }
            for k in 20..20 + next(3) as u32 {
                let at = next(new.len() as u64 + 1) as usize;
                new.insert(at, (k, "new"));
            }
            if new.len() > 1 && next(2) == 0 {
                let from = next(new.len() as u64) as usize;
                let item = new.remove(from);
                new.insert(next(new.len() as u64 + 1) as usize, item);
            }
            check_keyed(&old, &new);
        }
    }

    #[tokio::test]
    async fn applying_the_sdks_diffs_rebuilds_its_list() {
        let mut observable = ObservableVector::<u32>::new();
        let mut sub = observable.subscribe().into_stream();
        observable.append(Vector::from(vec![1, 2, 3]));
        observable.push_front(0);
        observable.insert(2, 9);
        observable.set(0, 7);
        observable.remove(1);
        observable.push_back(5);
        observable.pop_front();
        observable.truncate(3);
        let expected: Vec<u32> = observable.iter().copied().collect();
        drop(observable);

        let mut mirror = Vec::new();
        while let Some(diff) = sub.next().await {
            ListDiff::from_vector_diff(diff, |v| v).apply(&mut mirror);
        }
        assert_eq!(mirror, expected);
    }
}
