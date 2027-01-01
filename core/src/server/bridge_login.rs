//! The bridges' provisioning API through omnia-server's `provision` service
//! (`<homeserver>/_omnia/provision/<bridge>/v3/login/...`), like the phone's `OmniaServerBridgeLogins`. Bodies are
//! never logged: they carry phone numbers, codes and cookies.

use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Map, Value, json};
use tracing::warn;

use super::{ServerApi, segment};
use crate::omnia::new_chat::{BridgeContact, parse_contact, parse_contacts, search_body};
use crate::omnia::bridge_login::{
    BridgeAccount, BridgeError, BridgeLogins, BridgeResult, LoginBrowserSession, LoginFlow, LoginStep, login_browser_open_body, parse_bridges,
    parse_discord_ping_accounts, parse_error, parse_flows, parse_login_browser_session, parse_login_browser_values, parse_login_ids,
    parse_step, parse_whoami_accounts,
};

/// A QR or emoji step waits until it's scanned; the server gives up after 11 minutes.
const WAIT_TIMEOUT: Duration = Duration::from_secs(11 * 60 + 30);
const STEP_TIMEOUT: Duration = Duration::from_secs(60);
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

pub struct ServerLogins {
    api: ServerApi,
    /// Only a positive answer is kept: the server may be unreachable now and fine later.
    available: Mutex<Option<Vec<String>>>,
    /// The bridges the login browser service signs in to, kept like `available`.
    login_browser: Mutex<Vec<String>>,
}

impl ServerLogins {
    pub fn new(api: ServerApi) -> Self {
        ServerLogins { api, available: Mutex::new(None), login_browser: Mutex::new(Vec::new()) }
    }

    /// The answer's body, or a [`BridgeError`] with the bridge's own message.
    async fn request(&self, method: reqwest::Method, path: &str, body: Option<Value>, timeout: Duration) -> BridgeResult<String> {
        self.request_at(method, &format!("provision/{path}"), body, timeout).await
    }

    /// Like `request`, for any of omnia-server's services (`path` starts with its name, e.g. `login-browser/open`).
    async fn request_at(&self, method: reqwest::Method, path: &str, body: Option<Value>, timeout: Duration) -> BridgeResult<String> {
        let service = path.split('/').take(2).collect::<Vec<_>>().join("/");
        let mut request = self.api.request(method, &self.api.url(path)).timeout(timeout);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.map_err(|e| {
            warn!("Bridge login request to {service} failed: {}", if e.is_timeout() { "timed out" } else { "unreachable" });
            BridgeError::new(if e.is_timeout() { "omnia's server took too long to answer" } else { "couldn't reach omnia's server" })
        })?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(|_| BridgeError::new("couldn't read omnia's server's answer"))?;
        if (200..300).contains(&status) {
            Ok(text)
        } else {
            warn!("Bridge login request to {service} failed with {status}");
            Err(parse_error(Some(&text), status))
        }
    }

    async fn step(
        &self,
        bridge: &str,
        login_id: &str,
        step_id: &str,
        kind: &str,
        values: &Map<String, Value>,
        timeout: Duration,
    ) -> BridgeResult<LoginStep> {
        let path = format!("{bridge}/v3/login/step/{}/{}/{kind}", segment(login_id), segment(step_id));
        let body = self.request(reqwest::Method::POST, &path, Some(Value::Object(values.clone())), timeout).await?;
        Ok(parse_step(&body, Some(login_id)))
    }
}

#[async_trait]
impl BridgeLogins for ServerLogins {
    async fn available(&self) -> Option<Vec<String>> {
        if let Some(cached) = self.available.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return Some(cached);
        }
        let bridges = match self.request(reqwest::Method::GET, "", None, Duration::from_secs(8)).await {
            Ok(body) => parse_bridges(&body),
            Err(e) => {
                warn!("omnia's server has no app logins: {e}");
                return None;
            }
        };
        if !bridges.is_empty() {
            *self.available.lock().unwrap_or_else(|e| e.into_inner()) = Some(bridges.clone());
        }
        Some(bridges)
    }

    fn clear_cache(&self) {
        *self.available.lock().unwrap_or_else(|e| e.into_inner()) = None;
        self.login_browser.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    async fn accounts(&self, bridge: &str) -> BridgeResult<Vec<BridgeAccount>> {
        if bridge == "discord" {
            let body = self.request(reqwest::Method::GET, "discord/v1/ping", None, DEFAULT_TIMEOUT).await?;
            Ok(parse_discord_ping_accounts(&body))
        } else {
            let body = self.request(reqwest::Method::GET, &format!("{bridge}/v3/whoami"), None, DEFAULT_TIMEOUT).await?;
            Ok(parse_whoami_accounts(&body))
        }
    }

    async fn flows(&self, bridge: &str) -> BridgeResult<Vec<LoginFlow>> {
        let body = self.request(reqwest::Method::GET, &format!("{bridge}/v3/login/flows"), None, DEFAULT_TIMEOUT).await?;
        Ok(parse_flows(&body))
    }

    async fn start(&self, bridge: &str, flow_id: &str) -> BridgeResult<LoginStep> {
        let path = format!("{bridge}/v3/login/start/{}", segment(flow_id));
        let body = self.request(reqwest::Method::POST, &path, Some(json!({})), STEP_TIMEOUT).await?;
        Ok(parse_step(&body, None))
    }

    async fn submit_user_input(&self, bridge: &str, login_id: &str, step_id: &str, values: &Map<String, Value>) -> BridgeResult<LoginStep> {
        self.step(bridge, login_id, step_id, "user_input", values, STEP_TIMEOUT).await
    }

    async fn submit_cookies(&self, bridge: &str, login_id: &str, step_id: &str, values: &Map<String, Value>) -> BridgeResult<LoginStep> {
        self.step(bridge, login_id, step_id, "cookies", values, STEP_TIMEOUT).await
    }

    async fn wait_display(&self, bridge: &str, login_id: &str, step_id: &str) -> BridgeResult<LoginStep> {
        self.step(bridge, login_id, step_id, "display_and_wait", &Map::new(), WAIT_TIMEOUT).await
    }

    async fn cancel_step(&self, bridge: &str, login_id: &str, step_id: &str) -> BridgeResult<LoginStep> {
        self.step(bridge, login_id, step_id, "cancel", &Map::new(), STEP_TIMEOUT).await
    }

    async fn cancel_login(&self, bridge: &str, login_id: &str) -> BridgeResult<()> {
        let path = format!("{bridge}/v3/login/cancel/{}", segment(login_id));
        self.request(reqwest::Method::POST, &path, Some(json!({})), Duration::from_secs(10)).await.map(|_| ())
    }

    async fn discord_token(&self, token: &str) -> BridgeResult<()> {
        // The server watches the new login for a while before it says it worked.
        self.request(reqwest::Method::POST, "discord/v1/login/token", Some(json!({"token": token})), STEP_TIMEOUT)
            .await
            .map(|_| ())
    }

    async fn resolve_identifier(&self, bridge: &str, identifier: &str) -> BridgeResult<BridgeContact> {
        let path = format!("{bridge}/v3/resolve_identifier/{}", segment(identifier));
        self.request(reqwest::Method::GET, &path, None, Duration::from_secs(45)).await.map(|body| parse_contact(&body))
    }

    async fn create_dm(&self, bridge: &str, identifier: &str) -> BridgeResult<BridgeContact> {
        let path = format!("{bridge}/v3/create_dm/{}", segment(identifier));
        self.request(reqwest::Method::POST, &path, Some(json!({})), Duration::from_secs(90)).await.map(|body| parse_contact(&body))
    }

    async fn search_users(&self, bridge: &str, query: &str) -> BridgeResult<Vec<BridgeContact>> {
        let path = format!("{bridge}/v3/search_users");
        let body = self.request(reqwest::Method::POST, &path, Some(search_body(query)), Duration::from_secs(45)).await?;
        Ok(parse_contacts(&body, "results"))
    }

    async fn contacts(&self, bridge: &str) -> BridgeResult<Vec<BridgeContact>> {
        let body = self.request(reqwest::Method::GET, &format!("{bridge}/v3/contacts"), None, Duration::from_secs(45)).await?;
        Ok(parse_contacts(&body, "contacts"))
    }

    async fn login_browser_available(&self, bridge: &str) -> BridgeResult<bool> {
        if self.login_browser.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|b| b == bridge) {
            return Ok(true);
        }
        let bridges = match self.request_at(reqwest::Method::GET, "login-browser/", None, Duration::from_secs(8)).await {
            // Its health check lists the bridges it signs in to, like `provision`'s.
            Ok(body) => parse_bridges(&body),
            // Not found: the server doesn't run it.
            Err(e) if e.status == Some(404) => return Ok(false),
            Err(e) => return Err(e),
        };
        let listed = bridges.iter().any(|b| b == bridge);
        *self.login_browser.lock().unwrap_or_else(|e| e.into_inner()) = bridges;
        Ok(listed)
    }

    async fn open_login_browser(
        &self,
        bridge: &str,
        step: &LoginStep,
        width: u32,
        height: u32,
        density: f32,
    ) -> BridgeResult<LoginBrowserSession> {
        let body = login_browser_open_body(bridge, step, width, height, density);
        let answer = self.request_at(reqwest::Method::POST, "login-browser/open", Some(body), Duration::from_secs(60)).await?;
        parse_login_browser_session(&answer, &self.api.url("login-browser"))
            .ok_or_else(|| BridgeError::new("the login browser gave no session"))
    }

    async fn await_login_browser(&self, session_id: &str) -> BridgeResult<Option<Map<String, Value>>> {
        let path = format!("login-browser/session/{}/wait", segment(session_id));
        let answer = self.request_at(reqwest::Method::POST, &path, Some(json!({})), Duration::from_secs(90)).await?;
        Ok(parse_login_browser_values(&answer))
    }

    async fn close_login_browser(&self, session_id: &str) -> BridgeResult<()> {
        let path = format!("login-browser/session/{}/close", segment(session_id));
        self.request_at(reqwest::Method::POST, &path, Some(json!({})), Duration::from_secs(10)).await.map(|_| ())
    }

    async fn log_out(&self, bridge: &str) -> BridgeResult<()> {
        if bridge == "discord" {
            return self.request(reqwest::Method::POST, "discord/v1/logout", Some(json!({})), DEFAULT_TIMEOUT).await.map(|_| ());
        }
        let body = self.request(reqwest::Method::GET, &format!("{bridge}/v3/whoami"), None, DEFAULT_TIMEOUT).await?;
        for id in parse_login_ids(&body) {
            let path = format!("{bridge}/v3/logout/{}", segment(&id));
            self.request(reqwest::Method::POST, &path, Some(json!({})), DEFAULT_TIMEOUT).await?;
        }
        Ok(())
    }

    async fn log_out_account(&self, bridge: &str, login_id: &str) -> BridgeResult<()> {
        if bridge == "discord" {
            return self.request(reqwest::Method::POST, "discord/v1/logout", Some(json!({})), DEFAULT_TIMEOUT).await.map(|_| ());
        }
        let path = format!("{bridge}/v3/logout/{}", segment(login_id));
        self.request(reqwest::Method::POST, &path, Some(json!({})), DEFAULT_TIMEOUT).await.map(|_| ())
    }
}
