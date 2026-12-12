//! Port of omnia-android's `OmniaDisplayNames`.
//!
//! The WhatsApp bridge names its people "Alice (WA)" by default. omnia's chats already show the network (badge,
//! notifications), so the suffix is dropped from every name the app gets from the SDK: people, chats named after
//! them ("Alice (WA), Bob (WA)") and notification senders.

const WHATSAPP_SUFFIX: &str = "(WA)";

/// `name` without the bridge's "(WA)" suffix; a name that is only the suffix is left as it is.
pub fn clean(name: &str) -> String {
    if !name.contains(WHATSAPP_SUFFIX) {
        return name.to_owned();
    }
    // Same as Kotlin's `Regex("""\s*\(WA\)""").replace(name, "").trim()`.
    let mut out = String::with_capacity(name.len());
    let mut rest = name;
    while let Some(at) = rest.find(WHATSAPP_SUFFIX) {
        out.push_str(rest[..at].trim_end());
        rest = &rest[at + WHATSAPP_SUFFIX.len()..];
    }
    out.push_str(rest);
    let cleaned = out.trim();
    if cleaned.is_empty() { name.to_owned() } else { cleaned.to_owned() }
}

/// Whether a chat is named after `sender`, the sender of its latest message (a bridged one-to-one chat): their names are
/// the same once the bridge's suffix is dropped, ignoring case. Such a chat's previews don't start with the sender's name.
pub fn is_named_after(chat_name: &str, sender: &str) -> bool {
    !chat_name.is_empty() && !sender.is_empty() && clean(sender).to_lowercase() == clean(chat_name).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::{clean, is_named_after};

    #[test]
    fn a_chat_named_after_the_sender_is_found() {
        assert!(is_named_after("Erin", "Erin"));
        assert!(is_named_after("erin", "Erin (WA)"));
        assert!(is_named_after("Erin (WA)", "ERIN"));
        assert!(!is_named_after("Erin", "Sam"));
        assert!(!is_named_after("Book club", "Erin"));
        assert!(!is_named_after("", ""));
    }

    #[test]
    fn the_whatsapp_suffix_is_dropped() {
        assert_eq!(clean("Alice (WA)"), "Alice");
    }

    #[test]
    fn the_suffix_is_dropped_from_every_name_in_a_chat_named_after_its_people() {
        assert_eq!(clean("Alice (WA), Bob (WA) and Carol"), "Alice, Bob and Carol");
    }

    #[test]
    fn other_names_are_left_alone() {
        assert_eq!(clean("Alice"), "Alice");
        assert_eq!(clean("Dr (Wa) Who"), "Dr (Wa) Who");
    }

    #[test]
    fn a_name_that_is_only_the_suffix_is_kept() {
        assert_eq!(clean("(WA)"), "(WA)");
    }
}
