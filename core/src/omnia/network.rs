//! Port of omnia-android's `OmniaNetwork` and the colours and logos of `NetworkBadge`.
//!
//! A chat network bridged into omnia by a mautrix bridge. The bridge's name is its name on the omnia server: its bot
//! is `@<bridge>bot` and its ghost users (the people on that network) are `@<bridge>_<id>`.

use serde::Serialize;

/// A chat network. Serialises as its bridge name (`"whatsapp"`, `"gmessages"`...), the same string account data uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
pub enum Network {
    #[serde(rename = "whatsapp")]
    WhatsApp,
    #[serde(rename = "signal")]
    Signal,
    #[serde(rename = "telegram")]
    Telegram,
    #[serde(rename = "gmessages")]
    GoogleMessages,
    #[serde(rename = "instagram")]
    Instagram,
    /// The Meta bridge, which only does Facebook Messenger since v26.08 (Instagram is its own bridge).
    #[serde(rename = "meta")]
    Meta,
    #[serde(rename = "discord")]
    Discord,
    #[serde(rename = "linkedin")]
    LinkedIn,
}

/// Everything the UI needs to draw a network's badge: a rounded square in the app's own colours (a gradient for
/// Instagram and Messenger, else `color`) with the logo `icon` in white over it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInfo {
    pub network: Network,
    /// The bridge's name on the server, e.g. `"gmessages"`.
    pub bridge: &'static str,
    /// What to show the user, e.g. `"Google Messages"`.
    pub display_name: &'static str,
    /// The network's colour, `#AARRGGBB`.
    pub color: &'static str,
    /// Colour stops of the app icon's gradient, `#AARRGGBB`, running from the bottom left to the top right; if
    /// there is none, the badge is `color`.
    pub gradient: Option<&'static [&'static str]>,
    /// Which logo to draw: `ic_omnia_network_<icon>` in omnia-android's drawables.
    pub icon: &'static str,
}

const INSTAGRAM_GRADIENT: &[&str] = &["#FFFEDA75", "#FFFA7E1E", "#FFD62976", "#FF962FBF", "#FF4F5BD5"];
const MESSENGER_GRADIENT: &[&str] = &["#FF0099FF", "#FFA033FF", "#FFFF5280", "#FFFF7061"];

impl Network {
    /// Every network, in the order omnia lists them.
    pub const ALL: [Network; 8] = [
        Network::WhatsApp,
        Network::Signal,
        Network::Telegram,
        Network::GoogleMessages,
        Network::Instagram,
        Network::Meta,
        Network::Discord,
        Network::LinkedIn,
    ];

    /// The bridge's name on the server: its bot is `@<bridge>bot`, its ghosts `@<bridge>_<id>`.
    pub fn bridge(self) -> &'static str {
        self.info().bridge
    }

    /// What to show the user.
    pub fn display_name(self) -> &'static str {
        self.info().display_name
    }

    /// The badge data for the UI.
    pub fn info(self) -> NetworkInfo {
        let (bridge, display_name, color, icon, gradient): (_, _, _, _, Option<&'static [&'static str]>) = match self {
            Network::WhatsApp => ("whatsapp", "WhatsApp", "#FF25D366", "whatsapp", None),
            Network::Signal => ("signal", "Signal", "#FF3A76F0", "signal", None),
            Network::Telegram => ("telegram", "Telegram", "#FF26A5E4", "telegram", None),
            Network::GoogleMessages => ("gmessages", "Google Messages", "#FF1A73E8", "googlemessages", None),
            Network::Instagram => ("instagram", "Instagram", "#FFE4405F", "instagram", Some(INSTAGRAM_GRADIENT)),
            Network::Meta => ("meta", "Messenger", "#FF0866FF", "messenger", Some(MESSENGER_GRADIENT)),
            Network::Discord => ("discord", "Discord", "#FF5865F2", "discord", None),
            Network::LinkedIn => ("linkedin", "LinkedIn", "#FF0A66C2", "linkedin", None),
        };
        NetworkInfo { network: self, bridge, display_name, color, gradient, icon }
    }

    /// The badge data of every network, for the UI to fetch once.
    pub fn all_info() -> Vec<NetworkInfo> {
        Self::ALL.iter().map(|n| n.info()).collect()
    }

    /// The network with this bridge name, if any.
    pub fn from_bridge(bridge: &str) -> Option<Network> {
        Self::ALL.into_iter().find(|n| n.bridge() == bridge)
    }

    /// The network whose bridge bot or ghost user `user_id` is, if any.
    pub fn of_user(user_id: &str) -> Option<Network> {
        let local = localpart(user_id);
        Self::ALL.into_iter().find(|network| {
            local == format!("{}bot", network.bridge())
                || network.ghost_prefixes().iter().any(|prefix| {
                    local.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('_'))
                })
        })
    }

    /// The Meta bridge names Messenger users `@facebook_<id>` (its own template), not after the bridge.
    fn ghost_prefixes(self) -> &'static [&'static str] {
        match self {
            Network::Meta => &["meta", "facebook"],
            Network::WhatsApp => &["whatsapp"],
            Network::Signal => &["signal"],
            Network::Telegram => &["telegram"],
            Network::GoogleMessages => &["gmessages"],
            Network::Instagram => &["instagram"],
            Network::Discord => &["discord"],
            Network::LinkedIn => &["linkedin"],
        }
    }

    /// Whether ads from `user_id` can be reported: a bridge's person, or the Telegram bridge bot (it posts Telegram's
    /// sponsored messages); other bots only post the bridge's own notices.
    pub fn is_reportable_ad_sender(user_id: &str) -> bool {
        !Self::is_bridge_bot(user_id) || Self::of_user(user_id) == Some(Network::Telegram)
    }

    /// Whether `user_id` is a bridge's bot, rather than a ghost user or a person on omnia.
    pub fn is_bridge_bot(user_id: &str) -> bool {
        let local = localpart(user_id);
        Self::ALL.into_iter().any(|n| local == format!("{}bot", n.bridge()))
    }

    /// The network a room is bridged from. Bridges create their portal rooms, so the creator is the best signal;
    /// the room's heroes (some of its members) cover rooms created by someone else.
    pub fn of_room<C: AsRef<str>, H: AsRef<str>>(creators: &[C], heroes: &[H]) -> Option<Network> {
        creators
            .iter()
            .find_map(|u| Self::of_user(u.as_ref()))
            .or_else(|| heroes.iter().find_map(|u| Self::of_user(u.as_ref())))
    }
}

/// `@local:server` to `local`; like Kotlin's `removePrefix("@").substringBefore(':')`.
fn localpart(user_id: &str) -> &str {
    let id = user_id.strip_prefix('@').unwrap_or(user_id);
    id.split(':').next().unwrap_or(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bridge_bots_and_ghosts_are_recognised() {
        assert_eq!(Network::of_user("@whatsappbot:example.com"), Some(Network::WhatsApp));
        assert_eq!(Network::of_user("@whatsapp_61400000000:example.com"), Some(Network::WhatsApp));
        assert_eq!(Network::of_user("@gmessages_1.42:example.com"), Some(Network::GoogleMessages));
        assert_eq!(Network::of_user("@linkedinbot:example.com"), Some(Network::LinkedIn));
        assert_eq!(Network::of_user("@facebook_100000000000042:example.com"), Some(Network::Meta));
    }

    #[test]
    fn ordinary_users_are_not_a_network() {
        assert_eq!(Network::of_user("@dom:example.com"), None);
        assert_eq!(Network::of_user("@signalfan:matrix.org"), None);
    }

    #[test]
    fn room_creator_wins_over_heroes() {
        let network = Network::of_room(&["@telegrambot:example.com"], &["@signal_abc:example.com"]);
        assert_eq!(network, Some(Network::Telegram));
    }

    #[test]
    fn heroes_are_used_when_a_person_created_the_room() {
        let network = Network::of_room(
            &["@dom:example.com"],
            &["@dom:example.com", "@discord_123:example.com"],
        );
        assert_eq!(network, Some(Network::Discord));
        assert_eq!(Network::of_room::<&str, &str>(&[], &[]), None);
    }

    #[test]
    fn bridge_names_round_trip_and_serialise_as_the_bridge_name() {
        for network in Network::ALL {
            assert_eq!(Network::from_bridge(network.bridge()), Some(network));
            assert_eq!(serde_json::to_value(network).unwrap(), serde_json::json!(network.bridge()));
        }
        assert_eq!(Network::from_bridge("nope"), None);
    }

    #[test]
    fn bots_are_told_from_ghosts() {
        assert!(Network::is_reportable_ad_sender("@telegrambot:example.com"));
        assert!(Network::is_reportable_ad_sender("@telegram_1:example.com"));
        assert!(!Network::is_reportable_ad_sender("@whatsappbot:example.com"));
        assert!(Network::is_bridge_bot("@telegrambot:example.com"));
        assert!(!Network::is_bridge_bot("@telegram_1:example.com"));
        assert!(!Network::is_bridge_bot("@dom:example.com"));
    }

    #[test]
    fn badge_data_is_serialised_camel_case() {
        let ig = serde_json::to_value(Network::Instagram.info()).unwrap();
        assert_eq!(ig["displayName"], "Instagram");
        assert_eq!(ig["network"], "instagram");
        assert_eq!(ig["gradient"].as_array().unwrap().len(), 5);
        assert_eq!(serde_json::to_value(Network::Signal.info()).unwrap()["gradient"], serde_json::Value::Null);
        assert_eq!(Network::Meta.display_name(), "Messenger");
        assert_eq!(Network::GoogleMessages.info().color, "#FF1A73E8");
    }
}
