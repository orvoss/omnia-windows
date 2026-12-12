//! New chat with someone new on a bridged network (the phone's `OmniaNewChatPresenter`): which networks, the network's
//! contacts and search, and starting the chat through the bridge's provisioning API. The pure parts are in
//! `omnia::new_chat`.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Result, anyhow};
use matrix_sdk::ruma::RoomId;
use serde::Serialize;
use tracing::warn;

use super::Omnia;
use crate::omnia::bridge_login::BridgeLogins;
use crate::omnia::network::Network;
use crate::omnia::new_chat::{self, BridgeContact};

/// A search needs at least this many characters.
const MIN_SEARCH_LENGTH: usize = 2;

/// The contacts of the networks looked at, so typing only filters them.
#[derive(Default)]
pub(super) struct NewChat {
    contacts: Mutex<HashMap<String, Vec<BridgeContact>>>,
}

/// A network a chat can be started on.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewChatNetwork {
    pub network: Network,
    /// Takes a phone number (else a username or name): for the field's hint and keyboard.
    pub phone: bool,
}

fn network(bridge: &str) -> Result<Network> {
    Network::from_bridge(bridge).ok_or_else(|| anyhow!("Unknown network {bridge}"))
}

impl Omnia {
    /// The networks a new chat can be started on: empty when the server has no provision service (the entry is
    /// then not shown).
    pub async fn new_chat_networks(&self) -> Vec<NewChatNetwork> {
        let available = self.login_networks().await;
        let available = (!available.is_empty()).then_some(available);
        new_chat::new_chat_networks(available.as_deref(), &self.data.status.get())
            .into_iter()
            .map(|network| NewChatNetwork { network, phone: new_chat::is_phone_network(network) })
            .collect()
    }

    /// The contacts `bridge`'s account has on its network (kept for [`Omnia::new_chat_people`]); a network that can't
    /// list them gives none.
    pub async fn new_chat_contacts(&self, bridge: &str) -> Result<Vec<BridgeContact>> {
        network(bridge)?;
        let contacts = match self.bridge_logins()?.contacts(bridge).await {
            Ok(contacts) => contacts,
            Err(e) => {
                warn!("No contacts from {bridge}: {}", e.message);
                Vec::new()
            }
        };
        self.new_chat.contacts.lock().unwrap_or_else(|e| e.into_inner()).insert(bridge.to_owned(), contacts.clone());
        Ok(contacts)
    }

    /// The contacts that match `query`, then the network's own search results (from two characters on); a network
    /// that can't search just shows the contacts.
    pub async fn new_chat_people(&self, bridge: &str, query: &str) -> Result<Vec<BridgeContact>> {
        network(bridge)?;
        let known = self.new_chat.contacts.lock().unwrap_or_else(|e| e.into_inner()).get(bridge).cloned().unwrap_or_default();
        let matches = new_chat::matching(&known, query);
        let query = query.trim();
        if query.chars().count() < MIN_SEARCH_LENGTH {
            return Ok(matches);
        }
        let found = self.bridge_logins()?.search_users(bridge, query).await.unwrap_or_else(|e| {
            warn!("Search on {bridge} failed: {}", e.message);
            Vec::new()
        });
        Ok(new_chat::merge_contacts(matches, found))
    }

    /// Opens the chat with `contact`, or with what was `typed` when there is no contact: the chat that exists, else
    /// one the bridge starts. Returns its room id, once this device knows the room. A failure is a sentence the user
    /// can act on.
    pub async fn start_network_chat(&self, bridge: &str, typed: Option<String>, contact: Option<BridgeContact>) -> Result<String> {
        let net = network(bridge)?;
        let (identifier, existing) = match &contact {
            Some(c) => (c.dm_identifier().unwrap_or_default().to_owned(), c.dm_room_mxid.clone()),
            None => (new_chat::normalize_identifier(net, typed.as_deref().unwrap_or_default()), None),
        };
        let room_id = match existing {
            Some(room) => room,
            None => {
                if identifier.is_empty() {
                    return Err(anyhow!("Type a number or username first."));
                }
                match self.bridge_logins()?.create_dm(bridge, &identifier).await {
                    Ok(made) => made.dm_room_mxid.ok_or_else(|| anyhow!(new_chat::NewChatError::Other { message: None }.text(net.display_name())))?,
                    Err(e) => return Err(anyhow!(new_chat::new_chat_error(&e).text(net.display_name()))),
                }
            }
        };
        self.wait_for_room(&room_id).await;
        Ok(room_id)
    }

    /// A chat the bridge has just made reaches this device with the next sync: waits for it (a few seconds).
    async fn wait_for_room(&self, room_id: &str) {
        let Ok(id) = RoomId::parse(room_id) else { return };
        for _ in 0..30 {
            if self.client.get_room(&id).is_some() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    }
}
