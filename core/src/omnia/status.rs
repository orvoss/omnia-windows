//! Port of omnia-android's `OmniaServiceStatus`: the status of each network, written by the server's status service
//! (omnia-server `scripts/omnia-status.py`) to account data `app.omnia.status`.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;

use super::account_data::{self, AccountDataType};
use super::network::Network;

/// A report older than this (ms) is stale: the status service rewrites it at least every 10 minutes.
const STALE_MS: i64 = 25 * 60 * 1000;

/// How a network's connection is doing, as its bridge last reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkState {
    Connected,
    /// Reconnecting by itself (a short drop).
    Reconnecting,
    /// Logged out, or its login stopped working: the user has to log in again.
    NeedsLogin,
    Error,
    /// No account logged in on this network.
    NotLoggedIn,
    /// The bridge on the server isn't answering.
    BridgeDown,
    /// Connected, but no message has come in for much longer than usual: the network may have stopped delivering.
    Quiet,
    /// Still working, but the phone it runs through needs the user soon, or it stops: WhatsApp's phone not seen for 12
    /// days (WhatsApp unlinks it after 14), Google Messages' phone not answering, or not the default SMS app.
    PhoneNeeded,
    Unknown,
}

impl LinkState {
    pub fn needs_attention(self) -> bool {
        matches!(self, LinkState::NeedsLogin | LinkState::Error | LinkState::BridgeDown | LinkState::Quiet | LinkState::PhoneNeeded)
    }
}

/// The bridges' error codes (the state's `error`) for a phone that needs the user before the login stops working
/// (mautrix-whatsapp's and mautrix-gmessages' `BridgeStateErrorCode`s). They come with a connected or reconnecting
/// state, which would otherwise look fine.
pub const PHONE_NEEDED_ERRORS: &[&str] = &["wa-phone-offline", "gm-phone-not-responding", "gm-not-default-sms-app"];

/// Maps a bridge's raw `state_event` / `state` string and optional `error` code to a [`LinkState`].
pub fn link_state_of(raw_state: Option<&str>, error: Option<&str>) -> LinkState {
    if matches!(raw_state, Some("CONNECTED" | "TRANSIENT_DISCONNECT" | "CONNECTING" | "BACKFILLING"))
        && error.is_some_and(|e| PHONE_NEEDED_ERRORS.contains(&e))
    {
        return LinkState::PhoneNeeded;
    }
    match raw_state {
        Some("CONNECTED" | "BACKFILLING") => LinkState::Connected,
        Some("TRANSIENT_DISCONNECT" | "CONNECTING") => LinkState::Reconnecting,
        Some("BAD_CREDENTIALS" | "LOGGED_OUT") => LinkState::NeedsLogin,
        Some("UNKNOWN_ERROR") => LinkState::Error,
        Some("NO_LOGIN") => LinkState::NotLoggedIn,
        _ => LinkState::Unknown,
    }
}

/// How omnia is doing overall, for the dot in the chat list's top bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    /// Every logged-in network is connected and the server is reporting.
    Good,
    /// Something is reconnecting or has gone quiet: probably fine, worth a look if it lasts.
    Warning,
    /// A network needs the user, a bridge is down, or the server (or the way to it) isn't answering.
    Problem,
    /// No status yet.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkHealth {
    pub state: LinkState,
    /// The bridge's explanation, e.g. "Session expired".
    pub message: Option<String>,
    /// The account on the network, e.g. a phone number or username.
    pub account: Option<String>,
    /// When it got into this state (ms).
    pub since: Option<i64>,
    /// When a message from someone on this network last reached the server (ms).
    pub last_message_at: Option<i64>,
    /// [`LinkState::Quiet`]: how often messages usually come in (ms).
    pub usual_gap_ms: Option<i64>,
}

impl NetworkHealth {
    /// A health with only a state.
    pub fn of(state: LinkState) -> Self {
        Self { state, message: None, account: None, since: None, last_message_at: None, usual_gap_ms: None }
    }
}

/// The status of every network the server reports on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub networks: BTreeMap<Network, NetworkHealth>,
    /// When the server's status service last wrote it (ms).
    pub checked_at: Option<i64>,
}

impl ServerStatus {
    /// Reads the status; `None` if the content isn't even an object (Kotlin: `parse` returns null), which a UI shows
    /// as "no status yet" ([`Health::Unknown`]) rather than as an empty report.
    pub fn parse_checked(content: &Value) -> Option<ServerStatus> {
        let json = content.as_object()?;
        let networks = json.get("networks").and_then(Value::as_object);
        let bridges = json.get("bridges").and_then(Value::as_object);
        let health = Network::ALL
            .into_iter()
            .filter_map(|network| {
                let entry = networks.and_then(|n| n.get(network.bridge())).and_then(Value::as_object);
                let bridge_up = bridges
                    .and_then(|b| b.get(network.bridge()))
                    .and_then(Value::as_object)
                    .and_then(|b| boolean(b.get("up")));
                if entry.is_none() && bridge_up.is_none() {
                    return None;
                }
                let get_string = |key: &str| entry.and_then(|e| account_data::string(e.get(key))).map(str::to_owned);
                let get_long = |key: &str| entry.and_then(|e| account_data::long(e.get(key)));
                let raw_state = entry.and_then(|e| account_data::string(e.get("state")));
                let raw_error = get_string("error");
                let state = if bridge_up == Some(false) {
                    LinkState::BridgeDown
                } else if raw_state == Some("CONNECTED")
                    && !raw_error.as_deref().is_some_and(|e| PHONE_NEEDED_ERRORS.contains(&e))
                    && get_long("quiet_since").is_some()
                {
                    LinkState::Quiet
                } else {
                    link_state_of(raw_state, raw_error.as_deref())
                };
                Some((
                    network,
                    NetworkHealth {
                        state,
                        message: get_string("message"),
                        account: get_string("account"),
                        since: if state == LinkState::Quiet { get_long("quiet_since") } else { get_long("since") },
                        last_message_at: get_long("last_message"),
                        usual_gap_ms: get_long("usual_gap"),
                    },
                ))
            })
            .collect();
        Some(ServerStatus { networks: health, checked_at: account_data::long(json.get("checked")) })
    }

    /// The status service hasn't reported for a while: it, Synapse or the server may be down.
    pub fn is_stale(&self, now: i64) -> bool {
        self.checked_at.is_none_or(|checked| now - checked > STALE_MS)
    }

    /// When it will count as stale (ms).
    pub fn stale_at(&self) -> Option<i64> {
        self.checked_at.map(|checked| checked + STALE_MS)
    }

    /// The worst of the networks someone is logged in to, and the server's own state.
    pub fn overall(&self, now: i64) -> Health {
        let states: Vec<LinkState> = self.networks.values().map(|h| h.state).collect();
        let any = |wanted: &[LinkState]| states.iter().any(|s| wanted.contains(s));
        if self.is_stale(now) || any(&[LinkState::NeedsLogin, LinkState::Error, LinkState::BridgeDown]) {
            Health::Problem
        } else if any(&[LinkState::Reconnecting, LinkState::Quiet, LinkState::PhoneNeeded]) {
            Health::Warning
        } else {
            Health::Good
        }
    }
}

/// Kotlin's `booleanOrNull`: a JSON boolean, or a string holding exactly `true` or `false`.
fn boolean(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(b) => Some(*b),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

impl AccountDataType for ServerStatus {
    const EVENT_SUFFIX: &'static str = "status";

    /// A malformed event reads as empty (no networks, never checked, so [`ServerStatus::is_stale`]). Use
    /// [`ServerStatus::parse_checked`] to tell it apart from a real report.
    fn parse(content: &Value) -> Self {
        Self::parse_checked(content).unwrap_or_default()
    }

    /// Clients never write the status: the server does. Whatever was there stays.
    fn write(&self, previous: &Value) -> Value {
        previous.clone()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn content() -> Value {
        json!({"networks": {
            "whatsapp": {"state": "CONNECTED", "account": "+61400000000", "since": 5},
            "instagram": {"state": "BAD_CREDENTIALS", "message": "Session expired"},
            "telegram": {"state": "TRANSIENT_DISCONNECT"},
            "linkedin": {"state": "NO_LOGIN"},
            "signal": {"state": "CONNECTED"}
         },
         "bridges": {"signal": {"up": false}, "whatsapp": {"up": true}},
         "checked": 1000})
    }

    #[test]
    fn each_networks_state_is_read_a_stopped_bridge_first() {
        let status = ServerStatus::parse_checked(&content()).unwrap();
        let whatsapp = NetworkHealth { account: Some("+61400000000".into()), since: Some(5), ..NetworkHealth::of(LinkState::Connected) };
        assert_eq!(status.networks[&Network::WhatsApp], whatsapp);
        let instagram = NetworkHealth { message: Some("Session expired".into()), ..NetworkHealth::of(LinkState::NeedsLogin) };
        assert_eq!(status.networks[&Network::Instagram], instagram);
        assert_eq!(status.networks[&Network::Telegram].state, LinkState::Reconnecting);
        assert_eq!(status.networks[&Network::LinkedIn].state, LinkState::NotLoggedIn);
        assert_eq!(status.networks[&Network::Signal].state, LinkState::BridgeDown);
        assert!(!status.networks.contains_key(&Network::Discord));
        assert_eq!(status.checked_at, Some(1000));
    }

    #[test]
    fn an_old_report_is_stale() {
        let status = ServerStatus::parse_checked(&content()).unwrap();
        assert!(!status.is_stale(1000 + 60_000));
        assert!(status.is_stale(1000 + 60 * 60_000));
        assert_eq!(ServerStatus::parse_checked(&json!("not json")), None);
        assert_eq!(status.stale_at(), Some(1000 + 25 * 60_000));
    }

    #[test]
    fn a_connected_network_that_has_gone_quiet_is_quiet_with_its_last_message() {
        let status = ServerStatus::parse_checked(&json!({"networks": {
            "gmessages": {"state": "CONNECTED", "since": 5, "last_message": 100, "quiet_since": 200, "usual_gap": 50},
            "whatsapp": {"state": "CONNECTED", "last_message": 300}}, "checked": 1000}))
        .unwrap();
        let quiet = NetworkHealth { since: Some(200), last_message_at: Some(100), usual_gap_ms: Some(50), ..NetworkHealth::of(LinkState::Quiet) };
        assert_eq!(status.networks[&Network::GoogleMessages], quiet);
        assert_eq!(status.networks[&Network::WhatsApp].state, LinkState::Connected);
        assert_eq!(status.networks[&Network::WhatsApp].last_message_at, Some(300));
        assert_eq!(status.overall(1000), Health::Warning);
    }

    #[test]
    fn a_phone_that_needs_the_user_soon_is_phone_needed_with_the_bridges_message() {
        let status = ServerStatus::parse_checked(&json!({"networks": {
            "whatsapp": {"state": "TRANSIENT_DISCONNECT", "error": "wa-phone-offline", "message": "Your phone hasn't been seen"},
            "gmessages": {"state": "CONNECTED", "error": "gm-not-default-sms-app"},
            "telegram": {"state": "TRANSIENT_DISCONNECT", "error": "tg-disconnected"},
            "signal": {"state": "BAD_CREDENTIALS", "error": "wa-phone-offline"}}, "checked": 1000}))
        .unwrap();
        let whatsapp = NetworkHealth { message: Some("Your phone hasn't been seen".into()), ..NetworkHealth::of(LinkState::PhoneNeeded) };
        assert_eq!(status.networks[&Network::WhatsApp], whatsapp);
        assert_eq!(status.networks[&Network::GoogleMessages].state, LinkState::PhoneNeeded);
        assert_eq!(status.networks[&Network::Telegram].state, LinkState::Reconnecting);
        // A logout is a logout, whatever the error says.
        assert_eq!(status.networks[&Network::Signal].state, LinkState::NeedsLogin);
        assert!(LinkState::PhoneNeeded.needs_attention());
    }

    #[test]
    fn overall_health_is_the_worst_of_the_networks_and_the_server() {
        let overall = |networks: Value, now: i64| {
            ServerStatus::parse_checked(&json!({"networks": networks, "checked": 1000})).unwrap().overall(now)
        };
        assert_eq!(overall(json!({"whatsapp": {"state": "CONNECTED"}, "linkedin": {"state": "NO_LOGIN"}}), 1000), Health::Good);
        assert_eq!(overall(json!({"whatsapp": {"state": "CONNECTED"}, "telegram": {"state": "TRANSIENT_DISCONNECT"}}), 1000), Health::Warning);
        assert_eq!(overall(json!({"telegram": {"state": "TRANSIENT_DISCONNECT"}, "meta": {"state": "LOGGED_OUT"}}), 1000), Health::Problem);
        assert_eq!(overall(json!({"whatsapp": {"state": "CONNECTED"}}), 1000 + 60 * 60_000), Health::Problem);
    }

    #[test]
    fn a_malformed_event_is_empty_and_a_malformed_entry_is_skipped() {
        for bad in [json!(null), json!("x"), json!([1])] {
            assert_eq!(ServerStatus::parse(&bad), ServerStatus::default());
        }
        let status = ServerStatus::parse(&json!({"networks": {
            "whatsapp": "x", "signal": {"state": 5}, "telegram": {"state": "CONNECTED"}, "discord": [1]},
            "bridges": {"telegram": "x", "meta": {"up": "false"}}, "checked": "7"}));
        assert!(!status.networks.contains_key(&Network::WhatsApp));
        assert_eq!(status.networks[&Network::Signal].state, LinkState::Unknown);
        assert_eq!(status.networks[&Network::Telegram].state, LinkState::Connected);
        assert!(!status.networks.contains_key(&Network::Discord));
        assert_eq!(status.networks[&Network::Meta].state, LinkState::BridgeDown);
        assert_eq!(status.checked_at, Some(7));
        let malformed_networks = ServerStatus::parse(&json!({"networks": "x", "bridges": 5}));
        assert!(malformed_networks.networks.is_empty());
    }

    #[test]
    fn the_status_is_never_written_by_clients() {
        let previous = content();
        assert_eq!(ServerStatus::default().write(&previous), previous);
    }
}
