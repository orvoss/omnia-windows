//! Port of omnia-android's `OmniaNewChat` and the new-chat parts of `OmniaBridgeLoginParsing`: starting a chat with
//! someone new on a bridged network (a WhatsApp number, a Telegram username...) through the bridge's provisioning API
//! (`resolve_identifier`, `create_dm`, `search_users`, `contacts`).

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::bridge_login::BridgeError;
use super::network::Network;
use super::status::{LinkState, ServerStatus};

/// A person on a network, as a bridge's `resolve_identifier`, `create_dm`, `search_users` and `contacts` answers give
/// them (every field is optional there). `dm_room_mxid` is the chat with them when it exists; `mxid` their ghost user.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeContact {
    pub id: Option<String>,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub identifiers: Vec<String>,
    pub mxid: Option<String>,
    pub dm_room_mxid: Option<String>,
}

impl BridgeContact {
    /// What to give `create_dm` to message them: their first identifier (phone number, username), else their id.
    pub fn dm_identifier(&self) -> Option<&str> {
        self.identifiers.iter().map(String::as_str).find(|i| !i.trim().is_empty()).or_else(|| self.id.as_deref().filter(|i| !i.trim().is_empty()))
    }

    /// The name to show: the bridge's, else an identifier.
    pub fn display_name(&self) -> String {
        self.name.as_deref().filter(|n| !n.trim().is_empty()).or_else(|| self.dm_identifier()).unwrap_or_default().to_owned()
    }
}

fn text(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

fn contact_of(object: &Map<String, Value>) -> BridgeContact {
    BridgeContact {
        id: text(object, "id"),
        name: text(object, "name"),
        avatar_url: text(object, "avatar_url"),
        identifiers: object
            .get("identifiers")
            .and_then(Value::as_array)
            .map(|list| list.iter().filter_map(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned).collect())
            .unwrap_or_default(),
        mxid: text(object, "mxid"),
        dm_room_mxid: text(object, "dm_room_mxid"),
    }
}

fn root(json: &str) -> Map<String, Value> {
    match serde_json::from_str(json) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

/// One person of a new-chat answer (`{"id", "name", "avatar_url", "identifiers", "mxid", "dm_room_mxid"}`, all optional).
pub fn parse_contact(json: &str) -> BridgeContact {
    contact_of(&root(json))
}

/// The people in the array `key` of an answer: `search_users`' `results`, `contacts`' `contacts`.
pub fn parse_contacts(json: &str, key: &str) -> Vec<BridgeContact> {
    root(json).get(key).and_then(Value::as_array).map(|list| list.iter().filter_map(Value::as_object).map(contact_of).collect()).unwrap_or_default()
}

/// The body of `search_users`.
pub fn search_body(query: &str) -> Value {
    json!({ "query": query })
}

/// Phone number networks (WhatsApp, Signal, Google Messages' SMS and RCS) take a number; the others a username or name.
pub fn is_phone_network(network: Network) -> bool {
    matches!(network, Network::WhatsApp | Network::Signal | Network::GoogleMessages)
}

/// The networks a new chat can be started on: those of `available` (the bridges the server's provision service has)
/// that the user is logged in to, in omnia's order. Discord is left out (its bridge is the older one without `v3`).
/// With no status yet, or a network it doesn't mention, the network is offered, as the bridge answers for itself.
pub fn new_chat_networks(available: Option<&[String]>, status: &ServerStatus) -> Vec<Network> {
    let Some(available) = available else { return Vec::new() };
    Network::ALL
        .into_iter()
        .filter(|network| {
            let state = status.networks.get(network).map(|health| health.state);
            *network != Network::Discord
                && available.iter().any(|bridge| bridge == network.bridge())
                && state != Some(LinkState::NotLoggedIn)
                && state != Some(LinkState::NeedsLogin)
        })
        .collect()
}

/// Why a new chat couldn't be looked up or started, in words the user can act on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NewChatError {
    BridgeDown,
    NotFound,
    NotLoggedIn,
    /// The bridge's own message.
    Other { message: Option<String> },
}

/// A bridge error told apart (the phone's `omniaNewChatError`). A failure with no HTTP status never reached the
/// server, which is the same as the bridge not answering.
pub fn new_chat_error(error: &BridgeError) -> NewChatError {
    let code = error.errcode.as_deref().unwrap_or_default().to_uppercase();
    match error.status {
        _ if code.contains("NOT_LOGGED") => NewChatError::NotLoggedIn,
        _ if code == "M_NOT_FOUND" => NewChatError::NotFound,
        Some(404) => NewChatError::NotFound,
        Some(502..=504) | None => NewChatError::BridgeDown,
        Some(_) => NewChatError::Other { message: Some(error.message.clone()).filter(|m| !m.is_empty()) },
    }
}

impl NewChatError {
    /// The sentence to show for `network_name` (the phone's strings).
    pub fn text(&self, network_name: &str) -> String {
        match self {
            NewChatError::BridgeDown => format!("{network_name} isn't answering right now. Try again in a minute."),
            NewChatError::NotFound => format!("Couldn't find that person on {network_name}. Check the number or username."),
            NewChatError::NotLoggedIn => format!("You're not logged in to {network_name}. Log in from Accounts."),
            NewChatError::Other { message: Some(message) } => format!("Couldn't start the chat: {message}"),
            NewChatError::Other { message: None } => "Couldn't start the chat.".to_owned(),
        }
    }
}

/// What the user typed, as the bridge wants it: a phone number without spaces, dashes or brackets (a leading `+`
/// stays), a username without its `@`.
pub fn normalize_identifier(network: Network, typed: &str) -> String {
    let typed = typed.trim();
    if is_phone_network(network) {
        typed.chars().filter(|c| c.is_ascii_digit() || *c == '+').collect()
    } else {
        typed.strip_prefix('@').unwrap_or(typed).to_owned()
    }
}

/// The contacts (and search results) that match `query` by name or identifier; all of them when it's blank.
pub fn matching(contacts: &[BridgeContact], query: &str) -> Vec<BridgeContact> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return contacts.to_vec();
    }
    let digits: String = needle.chars().filter(char::is_ascii_digit).collect();
    let has = |haystack: &str| haystack.to_lowercase().contains(&needle);
    contacts
        .iter()
        .filter(|c| {
            c.name.as_deref().is_some_and(has)
                || c.id.as_deref().is_some_and(has)
                || c.identifiers.iter().any(|i| has(i) || (digits.len() >= 3 && i.chars().filter(char::is_ascii_digit).collect::<String>().contains(&digits)))
        })
        .cloned()
        .collect()
}

/// `first`'s people, then those of `second` that aren't in it already (by id, else identifier).
pub fn merge_contacts(first: Vec<BridgeContact>, second: Vec<BridgeContact>) -> Vec<BridgeContact> {
    fn key(c: &BridgeContact) -> String {
        c.id.clone().or_else(|| c.dm_identifier().map(str::to_owned)).or_else(|| c.mxid.clone()).or_else(|| c.name.clone()).unwrap_or_default()
    }
    let mut seen: std::collections::HashSet<String> = first.iter().map(key).collect();
    let mut out = first;
    out.extend(second.into_iter().filter(|c| seen.insert(key(c))));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::status::NetworkHealth;

    fn contact(id: &str, name: &str, identifiers: &[&str], dm: Option<&str>) -> BridgeContact {
        BridgeContact {
            id: Some(id.into()),
            name: Some(name.into()),
            identifiers: identifiers.iter().map(|s| (*s).to_owned()).collect(),
            dm_room_mxid: dm.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn a_contact_is_read_with_every_field_optional() {
        let full = parse_contact(
            r#"{"id": "61400", "name": "Ann", "avatar_url": "mxc://x/y", "identifiers": ["tel:+61400", "", "ann"], "mxid": "@whatsapp_61400:s", "dm_room_mxid": "!r:s"}"#,
        );
        assert_eq!(
            full,
            BridgeContact {
                id: Some("61400".into()),
                name: Some("Ann".into()),
                avatar_url: Some("mxc://x/y".into()),
                identifiers: vec!["tel:+61400".into(), "ann".into()],
                mxid: Some("@whatsapp_61400:s".into()),
                dm_room_mxid: Some("!r:s".into()),
            }
        );
        assert_eq!(full.dm_identifier(), Some("tel:+61400"));
        let bare = parse_contact(r#"{"id": "7"}"#);
        assert_eq!(bare, BridgeContact { id: Some("7".into()), ..Default::default() });
        assert_eq!(bare.dm_identifier(), Some("7"));
        assert_eq!(bare.display_name(), "7");
        assert_eq!(parse_contact("{}").dm_identifier(), None);
    }

    #[test]
    fn search_results_and_contacts_are_read_from_their_arrays() {
        let json = r#"{"results": [{"id": "a", "name": "A"}, {"name": "B", "identifiers": ["b"]}], "contacts": [{"id": "c"}]}"#;
        let names: Vec<String> = parse_contacts(json, "results").iter().map(BridgeContact::display_name).collect();
        assert_eq!(names, ["A", "B"]);
        assert_eq!(parse_contacts(json, "contacts")[0].id.as_deref(), Some("c"));
        assert!(parse_contacts(r#"{"results": null}"#, "results").is_empty());
        assert!(parse_contacts("{}", "results").is_empty());
    }

    #[test]
    fn the_search_body_and_an_error_answer_are_built_and_read() {
        assert_eq!(search_body("+61 \"x\"")["query"], "+61 \"x\"");
        let error = crate::omnia::bridge_login::parse_error(Some(r#"{"errcode": "M_NOT_FOUND", "error": "No such user"}"#), 404);
        assert_eq!(error.errcode.as_deref(), Some("M_NOT_FOUND"));
        assert_eq!(error.message, "No such user");
        assert_eq!(error.status, Some(404));
    }

    #[test]
    fn networks_are_the_available_ones_the_user_is_logged_in_to_without_discord() {
        let available: Vec<String> = ["whatsapp", "signal", "telegram", "discord"].map(String::from).to_vec();
        let mut status = ServerStatus::default();
        status.networks.insert(Network::WhatsApp, NetworkHealth::of(LinkState::Connected));
        status.networks.insert(Network::Signal, NetworkHealth::of(LinkState::NotLoggedIn));
        status.networks.insert(Network::Telegram, NetworkHealth::of(LinkState::BridgeDown));
        assert_eq!(new_chat_networks(Some(&available), &status), [Network::WhatsApp, Network::Telegram]);
        // Logged out counts as not logged in.
        status.networks.insert(Network::Telegram, NetworkHealth::of(LinkState::NeedsLogin));
        assert_eq!(new_chat_networks(Some(&available), &status), [Network::WhatsApp]);
    }

    #[test]
    fn without_a_status_every_available_network_but_discord_is_offered_and_without_the_service_none() {
        let available: Vec<String> = ["whatsapp", "signal", "telegram", "discord"].map(String::from).to_vec();
        assert_eq!(new_chat_networks(Some(&available), &ServerStatus::default()), [Network::WhatsApp, Network::Signal, Network::Telegram]);
        assert!(new_chat_networks(None, &ServerStatus::default()).is_empty());
    }

    #[test]
    fn phone_networks_get_a_phone_keyboard() {
        assert!(is_phone_network(Network::WhatsApp));
        assert!(is_phone_network(Network::GoogleMessages));
        assert!(!is_phone_network(Network::Telegram));
        assert!(!is_phone_network(Network::Meta));
    }

    #[test]
    fn typed_identifiers_are_cleaned_for_the_network() {
        assert_eq!(normalize_identifier(Network::WhatsApp, " +61 (400) 111-222 "), "+61400111222");
        assert_eq!(normalize_identifier(Network::Telegram, " @ann_lee "), "ann_lee");
        assert_eq!(normalize_identifier(Network::LinkedIn, "Ann Lee"), "Ann Lee");
    }

    #[test]
    fn errors_are_told_apart() {
        let error = |code: Option<&str>, status: Option<u16>| BridgeError { message: "x".into(), errcode: code.map(str::to_owned), status };
        assert_eq!(new_chat_error(&error(Some("M_NOT_FOUND"), Some(404))), NewChatError::NotFound);
        assert_eq!(new_chat_error(&error(Some("FI.MAU.NOT_LOGGED_IN"), Some(400))), NewChatError::NotLoggedIn);
        assert_eq!(new_chat_error(&error(None, Some(502))), NewChatError::BridgeDown);
        assert_eq!(new_chat_error(&error(None, None)), NewChatError::BridgeDown);
        let other = BridgeError { message: "Nope".into(), errcode: Some("M_UNKNOWN".into()), status: Some(500) };
        assert_eq!(new_chat_error(&other), NewChatError::Other { message: Some("Nope".into()) });
        assert_eq!(NewChatError::NotFound.text("WhatsApp"), "Couldn't find that person on WhatsApp. Check the number or username.");
    }

    #[test]
    fn contacts_are_filtered_by_name_or_digits_and_merged_without_repeats() {
        let ann = contact("1", "Ann Lee", &["+61 400 111 222"], None);
        let bob = contact("2", "Bob", &["bob"], Some("!r:s"));
        let all = vec![ann.clone(), bob.clone()];
        assert_eq!(matching(&all, ""), all);
        assert_eq!(matching(&all, "ann"), std::slice::from_ref(&ann));
        assert_eq!(matching(&all, "400 111"), std::slice::from_ref(&ann));
        assert_eq!(matching(&all, "+61400111222"), std::slice::from_ref(&ann));
        let again = BridgeContact { name: Some("Ann again".into()), ..ann.clone() };
        assert_eq!(merge_contacts(vec![ann.clone()], vec![again, bob.clone()]), [ann, bob]);
    }
}
