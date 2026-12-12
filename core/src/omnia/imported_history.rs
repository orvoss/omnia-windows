//! Port of omnia-android's `ImportedHistory`: which warnings on a message omnia hides.
//!
//! The SDK's message shield (the "Not encrypted" or "unknown device" warning on a message) is kept except for
//! warnings that every message of some kind would carry:
//!
//! - "Not encrypted" on imported history: the import tools can't encrypt.
//! - Device and identity warnings ("sender doesn't match the device's owner", unknown or unverified device) on
//!   messages that came through a bridge: the bridge encrypts them with its own device, which isn't the sender's.
//!   Messages between people on Matrix keep them.
//!
//! Not ported: the Kotlin class that remembers the answer per strictness (`omniaMessageShieldProvider`'s cache) is
//! SDK glue.

use serde_json::Value;

use super::network::Network;

/// Content key that the server's import tools (`omnia import-messenger`) put on imported history.
pub const IMPORT_SOURCE_KEY: &str = "app.omnia.import_source";

/// Content key mautrix bridges put on your own messages that they copied in from the network (double puppeting).
pub const DOUBLE_PUPPET_SOURCE_KEY: &str = "fi.mau.double_puppet_source";

/// The kinds of message shield the SDK reports, without their `isCritical` flag (the glue passes that through).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shield {
    SentInClear,
    MismatchedSender,
    UnknownDevice,
    UnsignedDevice,
    UnverifiedIdentity,
    AuthenticityNotGuaranteed,
    VerificationViolation,
}

/// Whether to keep `shield` on a message from `sender`. `original_json` gives the event's JSON (it can cost a call
/// into the SDK, so it is only asked for when it matters).
pub fn keeps_shield(shield: Shield, sender: &str, original_json: impl FnOnce() -> Option<String>) -> bool {
    let drop = match shield {
        Shield::SentInClear => is_imported_history(original_json().as_deref()),
        Shield::MismatchedSender
        | Shield::UnknownDevice
        | Shield::UnsignedDevice
        | Shield::UnverifiedIdentity
        | Shield::AuthenticityNotGuaranteed => is_bridged(sender, original_json().as_deref()),
        Shield::VerificationViolation => false,
    };
    !drop
}

/// Whether an event from `sender` came through a bridge: sent by a bridge user, or copied in by double puppeting.
pub fn is_bridged(sender: &str, event_json: Option<&str>) -> bool {
    Network::of_user(sender).is_some() || has_content_key(event_json, DOUBLE_PUPPET_SOURCE_KEY)
}

/// Whether the event in `event_json` was imported by the server's import tools.
pub fn is_imported_history(event_json: Option<&str>) -> bool {
    has_content_key(event_json, IMPORT_SOURCE_KEY)
}

fn has_content_key(event_json: Option<&str>, key: &str) -> bool {
    let Some(json) = event_json.filter(|j| j.contains(key)) else { return false };
    serde_json::from_str::<Value>(json)
        .ok()
        .is_some_and(|event| event.get("content").and_then(Value::as_object).is_some_and(|c| c.contains_key(key)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GHOST: &str = "@whatsapp_61400000000:example.com";
    const PERSON: &str = "@dom:example.com";

    fn imported_json() -> String {
        format!(r#"{{"type":"m.room.message","content":{{"msgtype":"m.text","body":"hi","{IMPORT_SOURCE_KEY}":"messenger"}}}}"#)
    }

    fn normal_json() -> String {
        format!(r#"{{"type":"m.room.message","content":{{"msgtype":"m.text","body":"\"{IMPORT_SOURCE_KEY}\""}}}}"#)
    }

    fn shield_of(json: &str, shield: Shield, sender: &str) -> Option<Shield> {
        keeps_shield(shield, sender, || Some(json.to_owned())).then_some(shield)
    }

    #[test]
    fn imported_events_are_recognised_from_their_content() {
        assert!(is_imported_history(Some(&imported_json())));
        assert!(!is_imported_history(Some(&normal_json())));
        assert!(!is_imported_history(None));
        assert!(!is_imported_history(Some(&format!("not json {IMPORT_SOURCE_KEY}"))));
    }

    #[test]
    fn imported_events_lose_only_the_not_encrypted_warning() {
        assert_eq!(shield_of(&imported_json(), Shield::SentInClear, PERSON), None);
        assert_eq!(shield_of(&normal_json(), Shield::SentInClear, PERSON), Some(Shield::SentInClear));
        assert_eq!(shield_of(&imported_json(), Shield::UnknownDevice, PERSON), Some(Shield::UnknownDevice));
    }

    #[test]
    fn bridged_messages_lose_device_warnings_matrix_messages_keep_them() {
        let double_puppet = format!(r#"{{"type":"m.room.message","content":{{"body":"hi","{DOUBLE_PUPPET_SOURCE_KEY}":"mautrix-whatsapp"}}}}"#);
        assert_eq!(shield_of(&normal_json(), Shield::MismatchedSender, GHOST), None);
        assert_eq!(shield_of(&normal_json(), Shield::UnknownDevice, GHOST), None);
        assert_eq!(shield_of(&double_puppet, Shield::MismatchedSender, PERSON), None);
        assert_eq!(shield_of(&normal_json(), Shield::MismatchedSender, PERSON), Some(Shield::MismatchedSender));
        assert_eq!(shield_of(&normal_json(), Shield::SentInClear, GHOST), Some(Shield::SentInClear));
        assert_eq!(shield_of(&double_puppet, Shield::VerificationViolation, GHOST), Some(Shield::VerificationViolation));
    }
}
