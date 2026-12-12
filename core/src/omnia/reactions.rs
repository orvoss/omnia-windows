//! Port of omnia-android's `OmniaReactionFavourites`: the quick reactions shown first in a message's menu.
//!
//! Kept in account data `reactions` as `{"favourites": ["👍", ...]}`, so every omnia client shares them. A missing
//! `favourites` key means the defaults; an empty list stays empty.

use serde::Serialize;
use serde_json::{Value, json};
use unicode_segmentation::UnicodeSegmentation;

use super::account_data::{AccountDataType, object, overlay, strings};

/// The favourites until the owner changes them.
pub const DEFAULT_FAVOURITES: [&str; 6] = ["👍", "❤️", "😂", "😮", "😢", "🙏"];

/// The reactions shown first in a message's menu, in order.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reactions {
    pub favourites: Vec<String>,
}

/// Unlike the other types, "nothing set" is the default favourites, not an empty list.
impl Default for Reactions {
    fn default() -> Self {
        Reactions { favourites: DEFAULT_FAVOURITES.map(str::to_owned).to_vec() }
    }
}

impl Reactions {
    pub fn set(&mut self, favourites: Vec<String>) {
        self.favourites = favourites;
    }
}

impl AccountDataType for Reactions {
    const EVENT_SUFFIX: &'static str = "reactions";

    fn parse(content: &Value) -> Self {
        match content.get("favourites") {
            Some(Value::Array(_)) => Reactions {
                favourites: strings(content.get("favourites")).into_iter().filter(|f| !f.trim().is_empty()).map(str::to_owned).collect(),
            },
            // Missing (or not a list): the defaults.
            _ => Reactions::default(),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        overlay(object(previous), [("favourites", Some(json!(self.favourites)))])
    }
}

/// The emojis typed in `text` (e.g. from the keyboard's emoji panel), one per character as shown; letters and digits
/// left out.
pub fn emojis_in(text: &str) -> Vec<String> {
    text.graphemes(true).filter(|g| is_emoji(g)).map(str::to_owned).collect()
}

fn is_emoji(grapheme: &str) -> bool {
    // Keycaps (1️⃣, #️⃣) start with a digit or symbol.
    if grapheme.contains('\u{20E3}') {
        return true;
    }
    grapheme.chars().next().is_some_and(|first| first as u32 >= 0x80 && !first.is_alphanumeric() && !first.is_whitespace())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| i.to_string()).collect()
    }

    #[test]
    fn keeps_emojis_typed_on_the_keyboard_one_per_character_as_shown() {
        assert_eq!(emojis_in("👍abc ❤️1😂"), v(&["👍", "❤️", "😂"]));
        assert_eq!(emojis_in("👨‍👩‍👧"), v(&["👨‍👩‍👧"]));
        assert_eq!(emojis_in("👍🏽"), v(&["👍🏽"]));
        assert_eq!(emojis_in("1️⃣"), v(&["1️⃣"]));
        assert!(emojis_in("hello").is_empty());
    }

    #[test]
    fn reads_back_what_it_writes() {
        let reactions = Reactions { favourites: v(&["🔥", "👍🏽", "❤️"]) };
        assert_eq!(Reactions::parse(&reactions.write(&Value::Null)), reactions);
    }

    #[test]
    fn a_missing_favourites_key_means_the_defaults_but_an_empty_list_stays_empty() {
        assert_eq!(Reactions::parse(&json!({})), Reactions::default());
        assert_eq!(Reactions::parse(&json!({})).favourites, v(&DEFAULT_FAVOURITES));
        let empty = Reactions { favourites: vec![] };
        assert_eq!(Reactions::parse(&json!({"favourites": []})), empty);
        assert_eq!(Reactions::parse(&empty.write(&Value::Null)), empty);
    }

    #[test]
    fn a_malformed_event_reads_as_the_defaults() {
        for content in [json!(null), json!("x"), json!([1]), json!({"favourites": "👍"})] {
            assert_eq!(Reactions::parse(&content), Reactions::default());
        }
    }

    #[test]
    fn a_malformed_entry_is_skipped() {
        let parsed = Reactions::parse(&json!({"favourites": ["🔥", 5, null, "  ", "", {"a": 1}, "👍"]}));
        assert_eq!(parsed.favourites, v(&["🔥", "👍"]));
    }

    #[test]
    fn writing_keeps_unknown_keys() {
        let previous = json!({"favourites": ["👍"], "future": {"x": 1}});
        let mut reactions = Reactions::parse(&previous);
        reactions.set(v(&["🙏"]));
        assert_eq!(reactions.write(&previous), json!({"favourites": ["🙏"], "future": {"x": 1}}));
    }
}
