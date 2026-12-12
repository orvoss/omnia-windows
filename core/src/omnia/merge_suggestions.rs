//! Port of omnia-android's `MergeSuggestions`.
//!
//! Keys for the person behind a chat, for suggesting chats to merge: chats on different networks that share a key
//! are probably the same person.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

// Kotlin's `\d` and `\s` are ASCII-only, so these are too.
static WHATSAPP_GHOST: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^whatsapp_([0-9]{7,15})$").expect("valid regex"));
static PHONE_LIKE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\+?[0-9 \t\n\x0B\x0C\r().-]{7,}$").expect("valid regex"));
static SUFFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[ \t\n\x0B\x0C\r]*\([^)]*\)[ \t\n\x0B\x0C\r]*$").expect("valid regex"));
static COMBINING_MARKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{M}+").expect("valid regex"));
static NOT_LETTER_OR_DIGIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("valid regex"));
const GENERIC_NAMES: [&str; 9] =
    ["unknown user", "unknown", "whatsapp", "signal", "telegram", "instagram", "messenger", "discord", "linkedin"];

/// Keys for the person behind a chat:
///
/// - The chat's name, normalised (case, accents, punctuation, and any "(...)" suffix ignored).
/// - A phone number, from a name that is one, or from a WhatsApp ghost's id (`@whatsapp_<number>`). Only the last 9
///   digits are used, so `+61 400 000 000` and `0400 000 000` match.
///
/// `user_ids` are the chat's members as far as known (the room's heroes).
pub fn merge_keys(name: Option<&str>, user_ids: &[&str]) -> BTreeSet<String> {
    let mut keys = BTreeSet::new();
    if let Some(name) = name {
        match phone_key(name) {
            Some(phone) => {
                keys.insert(phone);
            }
            None => keys.extend(name_key(name)),
        }
    }
    for user_id in user_ids {
        let id = user_id.strip_prefix('@').unwrap_or(user_id);
        let local = id.split(':').next().unwrap_or(id);
        if let Some(caps) = WHATSAPP_GHOST.captures(local) {
            keys.extend(phone_key(&caps[1]));
        }
    }
    keys
}

/// The chat's phone number as written, for showing on a contact: the name when it's a number, else a WhatsApp ghost's
/// (`@whatsapp_<number>`, shown with a `+`).
pub fn phone_number_in(name: Option<&str>, user_ids: &[&str]) -> Option<String> {
    if let Some(name) = name.filter(|n| phone_key(n).is_some()) {
        return Some(name.trim().to_owned());
    }
    user_ids.iter().find_map(|user_id| {
        let id = user_id.strip_prefix('@').unwrap_or(user_id);
        let local = id.split(':').next().unwrap_or(id);
        WHATSAPP_GHOST.captures(local).map(|caps| format!("+{}", &caps[1]))
    })
}

pub fn phone_key(text: &str) -> Option<String> {
    if !PHONE_LIKE.is_match(text.trim()) {
        return None;
    }
    let digits: Vec<char> = text.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 7 {
        return None;
    }
    let last: String = digits[digits.len().saturating_sub(9)..].iter().collect();
    Some(format!("phone:{last}"))
}

pub fn name_key(name: &str) -> Option<String> {
    let without_suffix = SUFFIX.replace_all(name, "");
    let decomposed: String = without_suffix.nfd().collect();
    let no_marks = COMBINING_MARKS.replace_all(&decomposed, "").to_lowercase();
    let normalised = NOT_LETTER_OR_DIGIT.replace_all(&no_marks, " ");
    let normalised = normalised.trim();
    (!normalised.is_empty() && !GENERIC_NAMES.contains(&normalised)).then(|| format!("name:{normalised}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(a: &BTreeSet<String>, b: &BTreeSet<String>) -> bool {
        a.intersection(b).next().is_some()
    }

    #[test]
    fn the_same_name_on_two_networks_matches_ignoring_case_accents_and_suffixes() {
        assert!(matches(&merge_keys(Some("Zoë Smith"), &[]), &merge_keys(Some("zoe smith (Signal)"), &[])));
        assert!(!matches(&merge_keys(Some("Zoë Smith"), &[]), &merge_keys(Some("Zoe Smithers"), &[])));
    }

    #[test]
    fn a_phone_number_matches_a_whatsapp_ghosts_number_in_any_format() {
        let whatsapp = merge_keys(Some("Mum"), &["@whatsapp_61400111222:example.com"]);
        let sms = merge_keys(Some("0400 111 222"), &["@gmessages_1.42:example.com"]);
        assert!(matches(&whatsapp, &sms));
    }

    #[test]
    fn the_phone_number_shown_is_the_name_when_it_is_one_else_a_ghosts() {
        assert_eq!(phone_number_in(Some(" +61 400 111 222 "), &[]).as_deref(), Some("+61 400 111 222"));
        assert_eq!(phone_number_in(Some("Mum"), &["@whatsapp_61400111222:s"]).as_deref(), Some("+61400111222"));
        assert_eq!(phone_number_in(Some("Mum"), &["@telegram_99:s"]), None);
        assert_eq!(phone_number_in(None, &[]), None);
    }

    #[test]
    fn placeholder_names_dont_match() {
        assert!(merge_keys(Some("Unknown user"), &[]).is_empty());
        assert!(merge_keys(None, &[]).is_empty());
    }
}
