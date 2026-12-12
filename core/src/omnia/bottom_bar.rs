//! Port of omnia-android's `OmniaBottomBar`: the views shown on the phone's bottom bar and desktop's side rail, in order.
//!
//! Stored in account data `app.omnia.bottom_bar` as `{"views": ["inbox", "archive", ...]}`.
//! Missing (or no `views` array) means each device keeps its own choice. Unknown view IDs (e.g. Android-only or
//! future views) are kept at their place when rewriting the list, and unknown top-level JSON keys are preserved.

use std::collections::HashSet;

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, object, overlay, strings};

/// The view IDs known to this version of desktop omnia (matching `ACCOUNT_DATA.md`).
pub const KNOWN_VIEWS: [&str; 9] = [
    "inbox",
    "archive",
    "reminders",
    "send_later",
    "requests",
    "low_priority",
    "hidden",
    "codes",
    "people",
];

/// Whether `id` is a view ID known to this client.
pub fn is_known_view(id: &str) -> bool {
    KNOWN_VIEWS.contains(&id)
}

/// The synced rail / bottom-bar views in display order.
///
/// `views` is `None` when the account data event has no `views` array yet (each device keeps its own local choice).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BottomBar {
    pub views: Option<Vec<String>>,
}

impl BottomBar {
    /// Updates the synced views to `views`, deduplicating and skipping blank strings while preserving any unknown
    /// view IDs already present in `self.views` at their relative positions.
    pub fn set(&mut self, views: Vec<String>) {
        let existing = self.views.as_deref().unwrap_or(&[]);
        self.views = Some(merge_preserving_unknown(existing, &views));
    }
}

/// Sanitizes `views` (drops blanks and duplicates, keeping first occurrence).
fn sanitize(views: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(views.len());
    for v in views {
        let trimmed = v.trim();
        if !trimmed.is_empty() && seen.insert(trimmed.to_owned()) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// Builds the new view list from `next` while keeping every unknown view ID from `existing` at its relative place.
fn merge_preserving_unknown(existing: &[String], next: &[String]) -> Vec<String> {
    let mut out = sanitize(next);
    let mut present: HashSet<String> = out.iter().cloned().collect();
    for (idx, item) in existing.iter().enumerate() {
        let trimmed = item.trim();
        if trimmed.is_empty() || is_known_view(trimmed) || present.contains(trimmed) {
            continue;
        }
        // Place the unknown view right after the nearest preceding item from `existing` that is in `out`,
        // or at the start if none precedes it.
        let insert_at = existing[..idx]
            .iter()
            .rev()
            .find_map(|prev| out.iter().position(|x| x == prev.trim()).map(|pos| pos + 1))
            .unwrap_or(0);
        out.insert(insert_at, trimmed.to_owned());
        present.insert(trimmed.to_owned());
    }
    out
}

impl AccountDataType for BottomBar {
    const EVENT_SUFFIX: &'static str = "bottom_bar";

    fn parse(content: &Value) -> Self {
        match content.get("views") {
            Some(Value::Array(_)) => {
                let raw: Vec<String> = strings(content.get("views")).into_iter().map(str::to_owned).collect();
                BottomBar { views: Some(sanitize(&raw)) }
            }
            _ => BottomBar::default(),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        let views_value = self.views.as_ref().map(|views| {
            let prev = Self::parse(previous);
            let existing = prev.views.as_deref().unwrap_or(&[]);
            json!(merge_preserving_unknown(existing, views))
        });
        overlay(object(previous), [("views", views_value)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn reads_back_what_it_writes() {
        let bar = BottomBar { views: Some(v(&["inbox", "reminders", "archive", "low_priority"])) };
        assert_eq!(BottomBar::parse(&bar.write(&Value::Null)), bar);
    }

    #[test]
    fn missing_or_malformed_event_reads_as_none_but_empty_list_stays_empty() {
        for content in [json!(null), json!({}), json!("bad"), json!([1, 2]), json!({"views": "inbox"})] {
            assert_eq!(BottomBar::parse(&content), BottomBar { views: None });
        }
        let empty = BottomBar { views: Some(vec![]) };
        assert_eq!(BottomBar::parse(&json!({"views": []})), empty);
        assert_eq!(BottomBar::parse(&empty.write(&Value::Null)), empty);
    }

    #[test]
    fn skips_non_strings_blanks_and_repeats() {
        let parsed = BottomBar::parse(&json!({
            "views": ["inbox", 42, null, "  ", "archive", "inbox", {"x": 1}, "f:work", "archive", "codes"]
        }));
        assert_eq!(parsed.views, Some(v(&["inbox", "archive", "f:work", "codes"])));
    }

    #[test]
    fn writing_keeps_unknown_top_level_keys() {
        let previous = json!({"views": ["inbox", "archive"], "future": {"flag": true}, "version": 2});
        let mut bar = BottomBar::parse(&previous);
        bar.set(v(&["inbox", "reminders", "people"]));
        assert_eq!(
            bar.write(&previous),
            json!({"views": ["inbox", "reminders", "people"], "future": {"flag": true}, "version": 2})
        );
    }

    #[test]
    fn setting_and_writing_preserves_unknown_view_ids_in_place() {
        let previous = json!({
            "views": ["f:top", "inbox", "f:work", "archive", "unreplied", "reminders"],
            "extra": 1
        });
        let mut bar = BottomBar::parse(&previous);
        // Desktop reorders/edits only its known views (drops archive, adds codes).
        bar.set(v(&["inbox", "reminders", "codes"]));
        assert_eq!(
            bar.views,
            Some(v(&["f:top", "inbox", "f:work", "unreplied", "reminders", "codes"]))
        );
        assert_eq!(
            bar.write(&previous),
            json!({
                "views": ["f:top", "inbox", "f:work", "unreplied", "reminders", "codes"],
                "extra": 1
            })
        );

        // Even if write() is called directly with a BottomBar that didn't include unknown IDs,
        // unknown IDs from `previous` are still preserved.
        let direct = BottomBar { views: Some(v(&["reminders", "inbox"])) };
        assert_eq!(
            direct.write(&previous),
            json!({
                "views": ["f:top", "reminders", "inbox", "f:work", "unreplied"],
                "extra": 1
            })
        );
    }

    #[test]
    fn preserves_relative_order_of_multiple_leading_unknown_ids() {
        let previous = json!({"views": ["f:a", "f:b", "inbox"]});
        let mut bar = BottomBar::parse(&previous);
        bar.set(v(&["inbox", "people"]));
        assert_eq!(bar.views, Some(v(&["f:a", "f:b", "inbox", "people"])));
    }
}
