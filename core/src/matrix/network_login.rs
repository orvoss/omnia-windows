//! Logging in to the networks: the login window (one at a time, its state machine in `omnia::bridge_login`, its
//! content sent as `CoreEvent::NetworkLogin`) and the bridge bot's chat for networks the server hasn't set up for
//! app logins, like the phone's `OmniaAccountsPresenter`.

use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
use matrix_sdk::ruma::events::room::message::RoomMessageEventContent;
use tracing::warn;

use super::Omnia;
use crate::CoreEvent;
use crate::omnia::bridge_login::{BridgeAccount, BridgeLogins, LoginEvent, NetworkLogin};
use crate::omnia::network::Network;
use crate::server::bridge_login::ServerLogins;

/// The login window's state, kept on the session.
#[derive(Default)]
pub(super) struct Logins {
    server: std::sync::OnceLock<Arc<ServerLogins>>,
    open: std::sync::Mutex<Option<NetworkLogin>>,
}

/// What to send the bridge bot to log in: Messenger and Instagram start their password logins straight away (no
/// cookies to copy); the others list their login options or start their only one.
fn login_command(network: Network) -> &'static str {
    match network {
        Network::Meta => "login messenger-lite-android",
        Network::Instagram => "login android",
        _ => "login",
    }
}

fn network(bridge: &str) -> Result<Network> {
    Network::from_bridge(bridge).ok_or_else(|| anyhow!("Unknown network {bridge}"))
}

impl Omnia {
    pub(super) fn bridge_logins(&self) -> Result<Arc<ServerLogins>> {
        if let Some(logins) = self.logins.server.get() {
            return Ok(logins.clone());
        }
        let logins = Arc::new(ServerLogins::new(self.server_api()?));
        Ok(self.logins.server.get_or_init(|| logins).clone())
    }

    /// The bridges (`Network::bridge`) the server has set up for logging in from the app. Empty when it doesn't
    /// answer: the Accounts screen then logs in through the bots' chats.
    pub async fn login_networks(&self) -> Vec<String> {
        match self.bridge_logins() {
            Ok(logins) => logins.available().await.unwrap_or_default(),
            Err(_) => Vec::new(),
        }
    }

    /// Clears cached bridge availability and re-queries the server.
    pub async fn refresh_login_networks(&self) -> Vec<String> {
        match self.bridge_logins() {
            Ok(logins) => {
                logins.clear_cache();
                logins.available().await.unwrap_or_default()
            }
            Err(_) => Vec::new(),
        }
    }

    /// Lists the live logged-in accounts on `bridge` (`v3/whoami` or Discord's `v1/ping`).
    pub async fn network_accounts(&self, bridge: &str) -> Result<Vec<BridgeAccount>> {
        network(bridge)?;
        self.bridge_logins()?.accounts(bridge).await.map_err(|e| anyhow!(e.message))
    }

    /// Logs out of every account of `bridge` through its provisioning API; a failure carries the bridge's message.
    pub async fn log_out_of_network(&self, bridge: &str) -> Result<()> {
        network(bridge)?;
        self.bridge_logins()?.log_out(bridge).await.map_err(|e| anyhow!(e.message))
    }

    /// Logs out of one specific account (`login_id`) of `bridge` through its provisioning API.
    pub async fn log_out_of_account(&self, bridge: &str, login_id: &str) -> Result<()> {
        network(bridge)?;
        self.bridge_logins()?.log_out_account(bridge, login_id).await.map_err(|e| anyhow!(e.message))
    }

    /// Opens the login window for `bridge` (closing one that's open); its content comes as `CoreEvent::NetworkLogin`.
    pub fn open_network_login(&self, bridge: &str) -> Result<()> {
        let network = network(bridge)?;
        let logins: Arc<dyn BridgeLogins> = self.bridge_logins()?;
        // The old window's login is cancelled first, so its last events can't land in the new one.
        self.close_network_login();
        let (on_change, on_exit) = (self.sink.clone(), self.sink.clone());
        let login = NetworkLogin::new(
            network,
            logins,
            move |content| on_change(CoreEvent::NetworkLogin { network: bridge_name(network), content }),
            move |()| on_exit(CoreEvent::NetworkLoginClosed { network: bridge_name(network) }),
        );
        *self.logins.open.lock().unwrap_or_else(|e| e.into_inner()) = Some(login);
        Ok(())
    }

    pub fn network_login_event(&self, event: LoginEvent) -> Result<()> {
        let open = self.logins.open.lock().unwrap_or_else(|e| e.into_inner());
        open.as_ref().context("No login is open")?.on_event(event);
        Ok(())
    }

    /// What the open login window shows, if one is open.
    pub fn network_login_content(&self) -> Option<crate::omnia::bridge_login::LoginContent> {
        self.logins.open.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(NetworkLogin::content)
    }

    /// Closes the login window; a login that isn't finished is cancelled on the server.
    pub fn close_network_login(&self) {
        let login = self.logins.open.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(login) = login {
            login.close();
        }
    }

    /// The chat with `bridge`'s bot (found or made), after sending it the login command if `login`. Returns the
    /// room id, to open it.
    pub async fn open_bridge_chat(&self, bridge: &str, login: bool) -> Result<String> {
        let network = network(bridge)?;
        let messages: &[&str] = if login { &[login_command(network)] } else { &[] };
        self.bridge_chat_with(network, messages).await
    }

    /// Logs in to Google Messages with the Google account's cookies (from the Google sign-in window): the bot takes
    /// the message after `login google` as the cookies, then asks for the emoji. Returns the bot chat's room id.
    pub async fn google_messages_login(&self, cookies: serde_json::Map<String, serde_json::Value>) -> Result<String> {
        let reply = serde_json::Value::Object(cookies).to_string();
        self.bridge_chat_with(Network::GoogleMessages, &["login google", &reply]).await
    }

    /// The chat with `network`'s bot (found or made), after sending it `messages` in order.
    async fn bridge_chat_with(&self, network: Network, messages: &[&str]) -> Result<String> {
        let bot = format!("@{}bot:{}", network.bridge(), crate::config::server_name());
        let room_id = self.start_dm(&bot).await?;
        if !messages.is_empty() {
            let room = self.room(&room_id)?;
            for message in messages {
                if let Err(e) = room.send(RoomMessageEventContent::text_plain(*message)).await {
                    warn!("Couldn't send {bot} a login message: {e}");
                    break;
                }
            }
        }
        Ok(room_id)
    }
}

fn bridge_name(network: Network) -> &'static str {
    network.bridge()
}
