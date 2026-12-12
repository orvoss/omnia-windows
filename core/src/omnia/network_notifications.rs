//! Port of omnia-android's `OmniaNetworkNotifications`: which of a network's messages notify.
//!
//! Stored in account data `network_notifications` as `{"networks": {"<bridge>": "mentions" | "off"}}`, so every omnia
//! client follows them. A network that isn't listed notifies for everything: the key is deleted rather than written
//! as `"all"`, though `"all"` is accepted when read.
//!
//! Networks are plain bridge names (`whatsapp`, `signal`, ...), not an enum, so this doesn't depend on the network
//! list; only the names in [`BRIDGES`] are read.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, object, object_at, overlay, text};

/// The bridges omnia knows, as named in account data.
pub const BRIDGES: [&str; 8] = ["whatsapp", "signal", "telegram", "gmessages", "instagram", "meta", "discord", "linkedin"];

/// Which of a network's messages notify.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NotifyLevel {
    All,
    MentionsOnly,
    Off,
}

impl NotifyLevel {
    fn key(self) -> &'static str {
        match self {
            NotifyLevel::All => "all",
            NotifyLevel::MentionsOnly => "mentions",
            NotifyLevel::Off => "off",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        [NotifyLevel::All, NotifyLevel::MentionsOnly, NotifyLevel::Off].into_iter().find(|level| level.key() == key)
    }
}

/// The level of each network that isn't set to notify for everything, by bridge name.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkNotifications {
    pub networks: BTreeMap<String, NotifyLevel>,
}

impl NetworkNotifications {
    /// Sets `bridge`'s level; `All` removes it.
    pub fn set(&mut self, bridge: &str, level: NotifyLevel) {
        if level == NotifyLevel::All {
            self.networks.remove(bridge);
        } else {
            self.networks.insert(bridge.to_owned(), level);
        }
    }

    /// `bridge`'s level.
    pub fn level_of(&self, bridge: &str) -> NotifyLevel {
        self.networks.get(bridge).copied().unwrap_or(NotifyLevel::All)
    }

    /// Whether a message on `bridge` (`None` for a plain Matrix chat) stays silent: the network is off, or set to
    /// mentions and this isn't one (or a reply).
    pub fn silences(&self, bridge: Option<&str>, is_mention_or_reply: bool) -> bool {
        match bridge.map(|b| self.level_of(b)) {
            Some(NotifyLevel::Off) => true,
            Some(NotifyLevel::MentionsOnly) => !is_mention_or_reply,
            Some(NotifyLevel::All) | None => false,
        }
    }
}

impl AccountDataType for NetworkNotifications {
    const EVENT_SUFFIX: &'static str = "network_notifications";

    fn parse(content: &Value) -> Self {
        let networks = object_at(content, "networks")
            .into_iter()
            .filter_map(|(bridge, level)| {
                let level = NotifyLevel::from_key(&text(Some(&level))?)?;
                // "all" is the same as not listed.
                (BRIDGES.contains(&bridge.as_str()) && level != NotifyLevel::All).then_some((bridge, level))
            })
            .collect();
        NetworkNotifications { networks }
    }

    fn write(&self, previous: &Value) -> Value {
        // Entries for networks this version doesn't know are kept; the known ones are rewritten from `self`.
        let mut networks = object_at(previous, "networks");
        networks.retain(|bridge, _| !BRIDGES.contains(&bridge.as_str()));
        for (bridge, level) in &self.networks {
            if *level != NotifyLevel::All {
                networks.insert(bridge.clone(), json!(level.key()));
            }
        }
        overlay(object(previous), [("networks", Some(Value::Object(networks)))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels() -> NetworkNotifications {
        NetworkNotifications {
            networks: [("telegram".to_owned(), NotifyLevel::MentionsOnly), ("discord".to_owned(), NotifyLevel::Off)].into(),
        }
    }

    #[test]
    fn settings_survive_being_stored_and_unknown_ones_are_ignored() {
        assert_eq!(NetworkNotifications::parse(&levels().write(&Value::Null)), levels());
        let parsed = NetworkNotifications::parse(&json!({"networks": {"telegram": "loud", "nowhere": "off", "signal": "off"}}));
        assert_eq!(parsed.networks, BTreeMap::from([("signal".to_owned(), NotifyLevel::Off)]));
        assert_eq!(NetworkNotifications::parse(&json!("not json")), NetworkNotifications::default());
    }

    #[test]
    fn a_network_notifies_for_everything_mentions_only_or_nothing() {
        let levels = levels();
        assert!(!levels.silences(Some("whatsapp"), false));
        assert!(levels.silences(Some("telegram"), false));
        assert!(!levels.silences(Some("telegram"), true));
        assert!(levels.silences(Some("discord"), true));
        assert!(!levels.silences(None, false));
    }

    #[test]
    fn all_is_accepted_when_read_but_never_written() {
        let parsed = NetworkNotifications::parse(&json!({"networks": {"signal": "all", "meta": "off"}}));
        assert_eq!(parsed.networks, BTreeMap::from([("meta".to_owned(), NotifyLevel::Off)]));
        assert_eq!(parsed.level_of("signal"), NotifyLevel::All);

        let mut set = levels();
        set.set("telegram", NotifyLevel::All);
        let written = set.write(&json!({"networks": {"telegram": "mentions"}}));
        assert_eq!(written, json!({"networks": {"discord": "off"}}));
    }

    #[test]
    fn a_malformed_event_reads_as_empty() {
        for content in [json!(null), json!({"networks": 3}), json!({"networks": ["off"]})] {
            assert_eq!(NetworkNotifications::parse(&content), NetworkNotifications::default());
        }
    }

    #[test]
    fn a_malformed_entry_is_skipped() {
        let parsed = NetworkNotifications::parse(&json!({"networks": {"signal": 5, "telegram": null, "meta": ["off"], "discord": "off"}}));
        assert_eq!(parsed.networks, BTreeMap::from([("discord".to_owned(), NotifyLevel::Off)]));
    }

    #[test]
    fn writing_keeps_unknown_top_level_keys_and_unknown_networks() {
        let previous = json!({"future": 1, "networks": {"telegram": "loud", "matrix2": "off", "signal": "off"}});
        let mut set = NetworkNotifications::parse(&previous);
        set.set("meta", NotifyLevel::MentionsOnly);
        assert_eq!(
            set.write(&previous),
            json!({"future": 1, "networks": {"matrix2": "off", "signal": "off", "meta": "mentions"}})
        );
    }
}
