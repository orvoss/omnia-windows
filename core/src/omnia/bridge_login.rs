//! Logging in to the networks through omnia's server, which forwards to the bridges' provisioning API (the
//! `provision` service at `<homeserver>/_omnia/provision/<bridge>/...`). Port of omnia-android's
//! `OmniaBridgeLogin` (the steps and their parsing) and `OmniaNetworkLoginModel` (the login window's state machine).
//! The HTTP side is `server::bridge_login`; this file has no I/O of its own, so the tests drive it with a fake.

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::task::AbortHandle;
use tracing::warn;

use super::network::Network;
use super::new_chat::BridgeContact;
use super::status::{LinkState, link_state_of};

/// One logged-in account on a bridged network, read from `v3/whoami` or Discord's `v1/ping`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeAccount {
    /// Bridge login ID (passed to `v3/logout/{id}`; `"discord"` or user ID for Discord v1).
    pub id: String,
    /// Human-readable label shown to the user (name, phone number, username, or ID).
    pub name: String,
    /// Optional secondary detail (phone/username/email or login ID when different from `name`).
    pub detail: Option<String>,
    /// Live connection state reported by the bridge for this login.
    pub state: LinkState,
    /// Bridge's status or error message for this login, if any.
    pub message: Option<String>,
}

/// One way to log in to a network (a bridge's login flow), e.g. `phone` or `qr`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginFlow {
    pub id: String,
    pub name: String,
    pub description: String,
}

/// What a `user_input` field is, which decides its input type and whether it's masked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldType {
    Username,
    Password,
    PhoneNumber,
    Email,
    TwoFactorCode,
    Token,
    Url,
    Domain,
    Select,
    CaptchaCode,
    Other,
}

impl FieldType {
    fn of(kind: Option<&str>) -> Self {
        match kind {
            Some("username") => Self::Username,
            Some("password") => Self::Password,
            Some("phone_number") => Self::PhoneNumber,
            Some("email") => Self::Email,
            Some("2fa_code") => Self::TwoFactorCode,
            Some("token") => Self::Token,
            Some("url") => Self::Url,
            Some("domain") => Self::Domain,
            Some("select") => Self::Select,
            Some("captcha_code") => Self::CaptchaCode,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputField {
    #[serde(rename = "type")]
    pub kind: FieldType,
    pub id: String,
    pub name: String,
    pub description: String,
    pub default_value: String,
    pub optional: bool,
    pub pattern: Option<String>,
    pub options: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DisplayKind {
    Qr,
    Emoji,
    Code,
    Nothing,
}

/// Where to find a cookies step's value: `kind` is `cookie`, `local_storage`, `request_header`, `request_body` or
/// `special`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieSource {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub request_url_regex: Option<String>,
    pub cookie_domain: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CookieField {
    pub id: String,
    pub required: bool,
    pub pattern: Option<String>,
    pub sources: Vec<CookieSource>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InitialCookie {
    pub name: String,
    pub value: String,
    pub domain: Option<String>,
    pub path: Option<String>,
    pub secure: bool,
    pub http_only: bool,
}

/// A step of a bridge login. Every step but `Unsupported` knows the login it belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LoginStep {
    UserInput { login_id: Option<String>, step_id: String, instructions: String, fields: Vec<InputField> },
    DisplayAndWait {
        login_id: Option<String>,
        step_id: String,
        instructions: String,
        kind: DisplayKind,
        data: String,
        image_url: Option<String>,
        can_cancel: bool,
    },
    Cookies {
        login_id: Option<String>,
        step_id: String,
        instructions: String,
        url: String,
        user_agent: Option<String>,
        initial_cookies: Vec<InitialCookie>,
        fields: Vec<CookieField>,
        extract_js: Option<String>,
        wait_for_url_pattern: Option<String>,
        hidden: bool,
    },
    Complete { login_id: Option<String>, instructions: String, user_login_id: Option<String> },
    /// A step the app can't do (`client_http`, `webauthn`, or one it doesn't know); the bot chat can.
    Unsupported { login_id: Option<String>, kind: String },
}

impl LoginStep {
    pub fn login_id(&self) -> Option<&str> {
        match self {
            LoginStep::UserInput { login_id, .. }
            | LoginStep::DisplayAndWait { login_id, .. }
            | LoginStep::Cookies { login_id, .. }
            | LoginStep::Complete { login_id, .. }
            | LoginStep::Unsupported { login_id, .. } => login_id.as_deref(),
        }
    }

    fn step_id(&self) -> &str {
        match self {
            LoginStep::UserInput { step_id, .. }
            | LoginStep::DisplayAndWait { step_id, .. }
            | LoginStep::Cookies { step_id, .. } => step_id,
            _ => "",
        }
    }
}

/// A bridge's error answer, or why it couldn't be reached. `message` is for the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeError {
    pub message: String,
    pub errcode: Option<String>,
    pub status: Option<u16>,
}

impl BridgeError {
    pub fn new(message: impl Into<String>) -> Self {
        BridgeError { message: message.into(), errcode: None, status: None }
    }
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BridgeError {}

pub type BridgeResult<T> = Result<T, BridgeError>;

/// The bridge logins of omnia's server (or a fake in tests).
#[async_trait]
pub trait BridgeLogins: Send + Sync {
    /// The bridges (`Network::bridge`) the server has set up for app logins, or `None` if it doesn't answer.
    async fn available(&self) -> Option<Vec<String>>;
    /// Clears cached availability checks so the next call re-queries the server.
    fn clear_cache(&self) {}
    /// Lists the individual logged-in accounts currently on `bridge` (`v3/whoami`, or `v1/ping` for Discord).
    async fn accounts(&self, _bridge: &str) -> BridgeResult<Vec<BridgeAccount>> {
        Err(BridgeError::new("not available"))
    }
    async fn flows(&self, bridge: &str) -> BridgeResult<Vec<LoginFlow>>;
    async fn start(&self, bridge: &str, flow_id: &str) -> BridgeResult<LoginStep>;
    async fn submit_user_input(&self, bridge: &str, login_id: &str, step_id: &str, values: &Map<String, Value>)
    -> BridgeResult<LoginStep>;
    async fn submit_cookies(&self, bridge: &str, login_id: &str, step_id: &str, values: &Map<String, Value>)
    -> BridgeResult<LoginStep>;
    /// Waits (a long poll, up to minutes) for the user to scan or tap, then gives the next step.
    async fn wait_display(&self, bridge: &str, login_id: &str, step_id: &str) -> BridgeResult<LoginStep>;
    async fn cancel_step(&self, bridge: &str, login_id: &str, step_id: &str) -> BridgeResult<LoginStep>;
    /// Best effort.
    async fn cancel_login(&self, bridge: &str, login_id: &str) -> BridgeResult<()>;
    /// Discord's older bridge: logs in with a Discord token.
    async fn discord_token(&self, token: &str) -> BridgeResult<()>;
    /// Logs out of every account of `bridge` (its `whoami` logins, each through `v3/logout`; Discord's older bridge
    /// through `v1/logout`). The bridge then stops bridging that network until the next login.
    async fn log_out(&self, _bridge: &str) -> BridgeResult<()> {
        Err(BridgeError::new("not available"))
    }
    /// Logs out of one specific account (`login_id`) on `bridge`.
    async fn log_out_account(&self, bridge: &str, _login_id: &str) -> BridgeResult<()> {
        self.log_out(bridge).await
    }

    /// Looks `identifier` (a phone number, username...) up on `bridge`'s network: who it is, and the chat with them if
    /// there is one.
    async fn resolve_identifier(&self, _bridge: &str, _identifier: &str) -> BridgeResult<BridgeContact> {
        Err(BridgeError::new("not available"))
    }
    /// Starts (or finds) the chat with `identifier` on `bridge`'s network; `dm_room_mxid` is the room to open.
    async fn create_dm(&self, _bridge: &str, _identifier: &str) -> BridgeResult<BridgeContact> {
        Err(BridgeError::new("not available"))
    }
    /// Searches `bridge`'s network for people matching `query`.
    async fn search_users(&self, _bridge: &str, _query: &str) -> BridgeResult<Vec<BridgeContact>> {
        Err(BridgeError::new("not available"))
    }
    /// The contacts `bridge`'s account has on its network.
    async fn contacts(&self, _bridge: &str) -> BridgeResult<Vec<BridgeContact>> {
        Err(BridgeError::new("not available"))
    }

    /// Whether the server runs omnia's login browser (its `login-browser` service): a browser on the server that a
    /// cookies step's website is signed in on instead of a webview on this computer, so the session the bridge gets
    /// was made on the same machine, IP and user agent as the bridge (Facebook locked the account otherwise).
    /// Only true when it can sign in to `bridge`'s website (an older server's can't do Discord's); an error when the
    /// server couldn't be asked, which doesn't mean it has none.
    async fn login_browser_available(&self, _bridge: &str) -> BridgeResult<bool> {
        Ok(false)
    }
    /// Opens `step`'s website in the login browser at `width` x `height` screen pixels (the window that shows it).
    async fn open_login_browser(
        &self,
        _bridge: &str,
        _step: &LoginStep,
        _width: u32,
        _height: u32,
        _density: f32,
    ) -> BridgeResult<LoginBrowserSession> {
        Err(BridgeError::new("not available"))
    }
    /// Waits (up to a minute) for the sign-in: the step's values once signed in, `None` while not yet.
    async fn await_login_browser(&self, _session_id: &str) -> BridgeResult<Option<Map<String, Value>>> {
        Err(BridgeError::new("not available"))
    }
    /// Best effort.
    async fn close_login_browser(&self, _session_id: &str) -> BridgeResult<()> {
        Ok(())
    }
}

/// A sign-in in omnia's login browser on the server: `view_url` is the page that shows it (no token needed, the
/// address is the credential).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoginBrowserSession {
    pub id: String,
    pub view_url: String,
}

/// The size, in screen pixels, of the window that shows the login browser (the server's screen is made this size).
pub const LOGIN_BROWSER_WIDTH: u32 = 900;
pub const LOGIN_BROWSER_HEIGHT: u32 = 720;
pub const LOGIN_BROWSER_DENSITY: f32 = 1.0;

/// Bridges whose cookies step signs in in omnia's login browser on the server, when it's set up, so the website sees
/// the sign-in on the IP the bridge then uses (owner, 2026-11-06 Messenger; 2026-11-10 Instagram and LinkedIn too).
pub const LOGIN_BROWSER_BRIDGES: &[&str] = &["meta", "instagram", "linkedin"];

/// The login browser's value with the account's token, after [`discord_browser_step`].
pub const DISCORD_TOKEN_FIELD: &str = "token";

/// Discord's website for the login browser: its older bridge has no login steps, so the server knows the page and reads
/// [`DISCORD_TOKEN_FIELD`] from it by itself (2026-12-31: Discord ends a login made on another computer as soon as the
/// bridge uses it).
fn discord_browser_step() -> LoginStep {
    LoginStep::Cookies {
        login_id: None,
        step_id: "discord".into(),
        instructions: String::new(),
        url: String::new(),
        user_agent: None,
        initial_cookies: Vec::new(),
        fields: Vec::new(),
        extract_js: None,
        wait_for_url_pattern: None,
        hidden: false,
    }
}

/// The body of the login browser's `open`: the step's website and what to read from it, and the window's size.
pub fn login_browser_open_body(bridge: &str, step: &LoginStep, width: u32, height: u32, density: f32) -> Value {
    let mut body = json!({"bridge": bridge, "width": width, "height": height, "density": density});
    if let LoginStep::Cookies { url, user_agent, fields, wait_for_url_pattern, .. } = step {
        body["url"] = json!(url);
        if let Some(agent) = user_agent {
            body["user_agent"] = json!(agent);
        }
        if let Some(pattern) = wait_for_url_pattern {
            body["wait_for_url_pattern"] = json!(pattern);
        }
        body["fields"] = fields
            .iter()
            .map(|field| {
                let sources = field.sources.iter().map(|source| {
                    let mut out = json!({"type": source.kind, "name": source.name});
                    if let Some(domain) = &source.cookie_domain {
                        out["cookie_domain"] = json!(domain);
                    }
                    // A field read from a request's headers (LinkedIn's): which requests to read it from.
                    if let Some(regex) = &source.request_url_regex {
                        out["request_url_regex"] = json!(regex);
                    }
                    out
                });
                let mut out = json!({"id": field.id, "required": field.required, "sources": sources.collect::<Vec<_>>()});
                // What a good value looks like.
                if let Some(pattern) = &field.pattern {
                    out["pattern"] = json!(pattern);
                }
                out
            })
            .collect();
    }
    body
}

/// The login browser's `open` answer: its session and the view's address (the `view` path is relative to the
/// service's address, `service_url`).
pub fn parse_login_browser_session(json: &str, service_url: &str) -> Option<LoginBrowserSession> {
    let root = root(json);
    let id = non_empty(&root, "session")?;
    let view = non_empty(&root, "view").unwrap_or_else(|| format!("view/{id}/"));
    Some(LoginBrowserSession { view_url: format!("{}/{}", service_url.trim_end_matches('/'), view), id })
}

/// The login browser's `wait` answer: the values once signed in (strings only), `None` while waiting.
pub fn parse_login_browser_values(json: &str) -> Option<Map<String, Value>> {
    let root = root(json);
    let values = root.get("values")?.as_object()?;
    Some(values.iter().filter(|(_, v)| v.is_string()).map(|(k, v)| (k.clone(), v.clone())).collect())
}

/// Per bridge, the login flows best for logging in on a computer, best first. Unlike the phone's (which can't scan
/// its own screen, so prefers phone numbers and codes), a computer shows a QR code the phone's app scans.
const PREFERRED_FLOWS: &[(&str, &[&str])] = &[
    ("whatsapp", &["qr", "phone"]),
    ("signal", &["qr"]),
    ("telegram", &["qr", "phone"]),
    ("gmessages", &["qr", "google"]),
    ("linkedin", &["cookies", "password"]),
    // Instagram's web login ("instagram-password"): the Android app's ("android") couldn't finish signing in.
    ("instagram", &["instagram-password", "android"]),
    // Messenger: the website logins only (its password logins got the account locked), facebook.com first.
    ("meta", &["facebook", "messenger"]),
];

/// Per bridge, flows never offered. Messenger's password logins pose as Messenger Lite (an app Meta discontinued) from
/// the server, and Facebook locked the account after each one (2026-11-06).
const HIDDEN_FLOWS: &[(&str, &[&str])] = &[("meta", &["messenger-lite-android", "messenger-lite"])];

/// Per bridge, the flow its Log in starts at once, without a choice, when the bridge offers it.
const DIRECT_FLOWS: &[(&str, &str)] = &[("meta", "facebook")];

fn direct_flow(bridge: &str) -> Option<&'static str> {
    DIRECT_FLOWS.iter().find(|(b, _)| *b == bridge).map(|(_, flow)| *flow)
}

fn preferred(bridge: &str) -> &'static [&'static str] {
    PREFERRED_FLOWS.iter().find(|(b, _)| *b == bridge).map_or(&[], |(_, flows)| flows)
}

/// The flows of `bridge`, the computer's best first: a flow listed in [`PREFERRED_FLOWS`] comes before the others,
/// in that order; the rest keep the bridge's order. [`HIDDEN_FLOWS`] are left out.
pub fn ordered_flows(bridge: &str, flows: Vec<LoginFlow>) -> Vec<LoginFlow> {
    let preferred = preferred(bridge);
    let hidden: &[&str] = HIDDEN_FLOWS.iter().find(|(b, _)| *b == bridge).map_or(&[], |(_, flows)| flows);
    let mut ranked: Vec<(usize, LoginFlow)> = flows
        .into_iter()
        .filter(|flow| !hidden.contains(&flow.id.as_str()))
        .enumerate()
        .map(|(index, flow)| {
            let rank = preferred.iter().position(|id| *id == flow.id).unwrap_or(preferred.len() + index);
            (rank, flow)
        })
        .collect();
    ranked.sort_by_key(|(rank, _)| *rank);
    ranked.into_iter().map(|(_, flow)| flow).collect()
}

/// The flow to mark "Recommended": the first of `ordered` that `bridge` has a preference for.
pub fn recommended_flow<'a>(bridge: &str, ordered: &'a [LoginFlow]) -> Option<&'a LoginFlow> {
    let preferred = preferred(bridge);
    ordered.iter().find(|flow| preferred.contains(&flow.id.as_str()))
}

fn string(object: &Map<String, Value>, key: &str) -> Option<String> {
    object.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn non_empty(object: &Map<String, Value>, key: &str) -> Option<String> {
    string(object, key).filter(|s| !s.is_empty())
}

fn flag(object: &Map<String, Value>, key: &str) -> bool {
    object.get(key).and_then(Value::as_bool) == Some(true)
}

fn objects<'a>(object: &'a Map<String, Value>, key: &str) -> impl Iterator<Item = &'a Map<String, Value>> {
    object.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_object)
}

fn strings(object: &Map<String, Value>, key: &str) -> Vec<String> {
    object.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
}

fn root(json: &str) -> Map<String, Value> {
    match serde_json::from_str(json) {
        Ok(Value::Object(object)) => object,
        _ => Map::new(),
    }
}

pub fn parse_flows(json: &str) -> Vec<LoginFlow> {
    objects(&root(json), "flows")
        .filter_map(|flow| {
            let id = string(flow, "id")?;
            Some(LoginFlow {
                name: string(flow, "name").unwrap_or_else(|| id.clone()),
                description: string(flow, "description").unwrap_or_default(),
                id,
            })
        })
        .collect()
}

/// The bridge names from the root's `{"ok": true, "bridges": [...]}`.
pub fn parse_bridges(json: &str) -> Vec<String> {
    strings(&root(json), "bridges")
}

fn non_blank(object: &Map<String, Value>, key: &str) -> Option<String> {
    string(object, key).filter(|s| !s.trim().is_empty())
}

/// The ids of the logins in a bridge's `v3/whoami` answer (`{"logins": [{"id": ...}]}`).
pub fn parse_login_ids(json: &str) -> Vec<String> {
    parse_whoami_accounts(json).into_iter().map(|account| account.id).collect()
}

/// The individual logins in a v3 bridge's `v3/whoami` response.
pub fn parse_whoami_accounts(json: &str) -> Vec<BridgeAccount> {
    objects(&root(json), "logins")
        .filter_map(|login| {
            let id = non_blank(login, "id")?;
            let profile = login
                .get("profile")
                .and_then(Value::as_object)
                .or_else(|| login.get("remote_profile").and_then(Value::as_object));
            let state_obj = login.get("state").and_then(Value::as_object);
            let remote_name = non_blank(login, "name")
                .or_else(|| state_obj.and_then(|s| non_blank(s, "remote_name")))
                .or_else(|| profile.and_then(|p| non_blank(p, "name")));
            let phone = profile.and_then(|p| non_blank(p, "phone"));
            let username = profile.and_then(|p| non_blank(p, "username"));
            let email = profile.and_then(|p| non_blank(p, "email"));
            let name = remote_name
                .or_else(|| username.clone())
                .or_else(|| phone.clone())
                .or_else(|| email.clone())
                .unwrap_or_else(|| id.clone());
            let detail = [phone, username, email, Some(id.clone())]
                .into_iter()
                .flatten()
                .find(|candidate| !candidate.trim().is_empty() && candidate != &name);
            let state_event = state_obj
                .and_then(|s| non_blank(s, "state_event").or_else(|| non_blank(s, "state")))
                .or_else(|| non_blank(login, "state_event"));
            let error_code = state_obj.and_then(|s| non_blank(s, "error"));
            let message = state_obj
                .and_then(|s| non_blank(s, "message").or_else(|| non_blank(s, "reason")))
                .or_else(|| non_blank(login, "state_reason"));
            Some(BridgeAccount {
                id,
                name,
                detail,
                state: link_state_of(state_event.as_deref(), error_code.as_deref()),
                message,
            })
        })
        .collect()
}

/// The logged-in Discord account from mautrix-discord's `v1/ping` response, or empty if not logged in.
pub fn parse_discord_ping_accounts(json: &str) -> Vec<BridgeAccount> {
    let root = root(json);
    let Some(discord) = root
        .get("discord")
        .and_then(Value::as_object)
        .or_else(|| root.get("Discord").and_then(Value::as_object))
    else {
        return Vec::new();
    };
    let id = non_blank(discord, "id");
    let logged_in = discord.get("logged_in").and_then(Value::as_bool);
    let connected = discord.get("connected").and_then(Value::as_bool) == Some(true);
    if logged_in == Some(false) && id.is_none() {
        return Vec::new();
    }
    let username = non_blank(discord, "username")
        .or_else(|| non_blank(discord, "tag"))
        .or_else(|| non_blank(discord, "name"));
    let account_id = id.clone().unwrap_or_else(|| "discord".to_owned());
    let name = username.or_else(|| id.clone()).unwrap_or_else(|| "Discord".to_owned());
    let detail = id.filter(|candidate| candidate != &name);
    let state = if connected {
        LinkState::Connected
    } else if logged_in == Some(true) {
        LinkState::Reconnecting
    } else if logged_in == Some(false) {
        LinkState::NeedsLogin
    } else {
        LinkState::Unknown
    };
    vec![BridgeAccount { id: account_id, name, detail, state, message: None }]
}

/// A step object; `fallback_login_id` is used when it carries no `login_id` (answers to later steps may not).
pub fn parse_step(json: &str, fallback_login_id: Option<&str>) -> LoginStep {
    let root = root(json);
    let login_id = string(&root, "login_id").or_else(|| fallback_login_id.map(str::to_owned));
    let step_id = string(&root, "step_id").unwrap_or_default();
    let instructions = string(&root, "instructions").unwrap_or_default();
    let kind = string(&root, "type").unwrap_or_default();
    let section = root.get(kind.as_str()).and_then(Value::as_object);
    match kind.as_str() {
        "user_input" => {
            let fields = section
                .map(|input| {
                    objects(input, "fields")
                        .filter_map(|field| {
                            let id = string(field, "id")?;
                            Some(InputField {
                                kind: FieldType::of(field.get("type").and_then(Value::as_str)),
                                name: string(field, "name").unwrap_or_else(|| id.clone()),
                                description: string(field, "description").unwrap_or_default(),
                                default_value: string(field, "default_value").unwrap_or_default(),
                                optional: flag(field, "optional"),
                                pattern: non_empty(field, "pattern"),
                                options: strings(field, "options"),
                                id,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            LoginStep::UserInput { login_id, step_id, instructions, fields }
        }
        "display_and_wait" => {
            let display = section.cloned().unwrap_or_default();
            LoginStep::DisplayAndWait {
                login_id,
                step_id,
                instructions,
                kind: match display.get("type").and_then(Value::as_str) {
                    Some("qr") => DisplayKind::Qr,
                    Some("emoji") => DisplayKind::Emoji,
                    Some("code") => DisplayKind::Code,
                    _ => DisplayKind::Nothing,
                },
                data: string(&display, "data").unwrap_or_default(),
                image_url: non_empty(&display, "image_url"),
                can_cancel: flag(&display, "can_cancel"),
            }
        }
        "cookies" => {
            // A cookies step without its details can't be shown.
            let Some(cookies) = section else { return LoginStep::Unsupported { login_id, kind } };
            LoginStep::Cookies {
                login_id,
                step_id,
                instructions,
                url: string(cookies, "url").unwrap_or_default(),
                user_agent: non_empty(cookies, "user_agent"),
                initial_cookies: objects(cookies, "initial_cookies")
                    .filter_map(|cookie| {
                        Some(InitialCookie {
                            name: string(cookie, "name")?,
                            value: string(cookie, "value").unwrap_or_default(),
                            domain: non_empty(cookie, "domain"),
                            path: non_empty(cookie, "path"),
                            secure: flag(cookie, "secure"),
                            http_only: flag(cookie, "http_only"),
                        })
                    })
                    .collect(),
                fields: objects(cookies, "fields")
                    .filter_map(|field| {
                        Some(CookieField {
                            id: string(field, "id")?,
                            required: flag(field, "required"),
                            pattern: non_empty(field, "pattern"),
                            sources: objects(field, "sources")
                                .filter_map(|source| {
                                    Some(CookieSource {
                                        kind: string(source, "type")?,
                                        name: string(source, "name").unwrap_or_default(),
                                        request_url_regex: non_empty(source, "request_url_regex"),
                                        cookie_domain: non_empty(source, "cookie_domain"),
                                    })
                                })
                                .collect(),
                        })
                    })
                    .collect(),
                extract_js: string(cookies, "extract_js").filter(|js| !js.trim().is_empty()),
                wait_for_url_pattern: non_empty(cookies, "wait_for_url_pattern"),
                hidden: flag(cookies, "hidden"),
            }
        }
        "complete" => LoginStep::Complete {
            login_id,
            instructions,
            user_login_id: section.and_then(|complete| string(complete, "user_login_id")),
        },
        _ => LoginStep::Unsupported { login_id, kind },
    }
}

/// The user-facing message of an error body (`{"errcode", "error"}`); `status` is used when it has none.
pub fn parse_error(body: Option<&str>, status: u16) -> BridgeError {
    let parsed = body.map(root).unwrap_or_default();
    BridgeError {
        message: non_empty(&parsed, "error")
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| format!("the server returned {status}")),
        errcode: string(&parsed, "errcode"),
        status: Some(status),
    }
}

/// A cookies step that hasn't been submitted yet.
fn cookies_content(step: &LoginStep, via_server: bool, view_url: Option<String>) -> LoginContent {
    LoginContent::Cookies { step: step.clone(), submitting: false, error: None, via_server, view_url }
}

/// What the login window shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LoginContent {
    Loading,
    /// `flows` best first; `recommended` is marked.
    Flows { flows: Vec<LoginFlow>, recommended: Option<String> },
    /// `error`: why the last submit was refused (the user can fix the fields and send again).
    Input { step: LoginStep, submitting: bool, error: Option<String> },
    Display { step: LoginStep, cancelling: bool },
    /// `via_server`: the website is signed in on in omnia's login browser on the server, shown by `view_url` once it's
    /// open, instead of a webview on this computer.
    Cookies { step: LoginStep, submitting: bool, error: Option<String>, via_server: bool, view_url: Option<String> },
    Complete { instructions: String },
    /// `message`: the bridge's own words, `None` when `unsupported` (a step the app can't do).
    Error { message: Option<String>, unsupported: bool },
    /// Discord's older bridge has no flows: log in on its website or paste a token.
    DiscordChoice,
    DiscordWeb { submitting: bool },
    DiscordToken { submitting: bool, error: Option<String> },
}

impl LoginContent {
    fn error(message: impl Into<String>) -> Self {
        LoginContent::Error { message: Some(message.into()), unsupported: false }
    }
}

/// What the user did in the login window.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LoginEvent {
    SelectFlow { flow_id: String },
    SubmitInput { values: Map<String, Value> },
    SubmitCookies { values: Map<String, Value> },
    /// Going back from a waiting step that can be cancelled.
    CancelDisplay,
    TryAgain,
    DiscordWeb,
    DiscordPaste,
    DiscordToken { token: String },
}

type Callback<T> = Box<dyn Fn(T) + Send + Sync>;

/// The state machine of one login to a network. Its work runs on the Tokio runtime; `on_change` gets every new
/// content, `on_exit` is called when the window should close by itself (going back from the only way to log in).
pub struct NetworkLogin {
    inner: Arc<Inner>,
}

struct Inner {
    network: Network,
    logins: Arc<dyn BridgeLogins>,
    on_change: Callback<LoginContent>,
    on_exit: Callback<()>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    content: Option<LoginContent>,
    flows: Vec<LoginFlow>,
    login_id: Option<String>,
    finished: bool,
    closed: bool,
    job: Option<AbortHandle>,
    /// The open sign-in in the server's login browser, closed with the login.
    browser_session: Option<String>,
}

impl NetworkLogin {
    pub fn new(
        network: Network,
        logins: Arc<dyn BridgeLogins>,
        on_change: impl Fn(LoginContent) + Send + Sync + 'static,
        on_exit: impl Fn(()) + Send + Sync + 'static,
    ) -> Self {
        let inner = Arc::new(Inner {
            network,
            logins,
            on_change: Box::new(on_change),
            on_exit: Box::new(on_exit),
            state: Mutex::new(State::default()),
        });
        inner.restart();
        NetworkLogin { inner }
    }

    pub fn network(&self) -> Network {
        self.inner.network
    }

    pub fn content(&self) -> LoginContent {
        self.inner.state.lock().unwrap_or_else(|e| e.into_inner()).content.clone().unwrap_or(LoginContent::Loading)
    }

    pub fn on_event(&self, event: LoginEvent) {
        self.inner.on_event(event);
    }

    /// Stops the work and cancels a login that isn't finished, best effort.
    pub fn close(&self) {
        let mut state = self.inner.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.closed {
            return;
        }
        state.closed = true;
        drop(state);
        self.inner.cancel_open_login();
    }
}

impl Drop for NetworkLogin {
    fn drop(&mut self) {
        self.close();
    }
}

impl Inner {
    fn bridge(&self) -> &'static str {
        self.network.bridge()
    }

    fn set(&self, content: LoginContent) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.closed {
            return;
        }
        state.content = Some(content.clone());
        drop(state);
        (self.on_change)(content);
    }

    fn current(&self) -> Option<LoginContent> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).content.clone()
    }

    fn set_job(&self, job: AbortHandle) {
        if let Some(old) = self.state.lock().unwrap_or_else(|e| e.into_inner()).job.replace(job) {
            old.abort();
        }
    }

    fn login_id_for(&self, step: &LoginStep) -> String {
        step.login_id().map(str::to_owned).or_else(|| self.state.lock().unwrap_or_else(|e| e.into_inner()).login_id.clone()).unwrap_or_default()
    }

    fn on_event(self: &Arc<Self>, event: LoginEvent) {
        let bridge = self.bridge();
        match event {
            LoginEvent::SelectFlow { flow_id } => {
                let logins = self.logins.clone();
                self.launch_flow(async move { logins.start(bridge, &flow_id).await });
            }
            LoginEvent::SubmitInput { values } => {
                let Some(LoginContent::Input { step, submitting: false, .. }) = self.current() else { return };
                self.set(LoginContent::Input { step: step.clone(), submitting: true, error: None });
                let (logins, login_id) = (self.logins.clone(), self.login_id_for(&step));
                let refused = step.clone();
                self.launch_step(
                    move |message| LoginContent::Input { step: refused.clone(), submitting: false, error: Some(message) },
                    async move { logins.submit_user_input(bridge, &login_id, step.step_id(), &values).await },
                );
            }
            LoginEvent::SubmitCookies { values } => {
                let Some(LoginContent::Cookies { step, submitting: false, via_server, view_url, .. }) = self.current() else {
                    return;
                };
                if self.network == Network::Discord {
                    // Its older bridge has no steps to submit to: it takes the token itself.
                    match values.get(DISCORD_TOKEN_FIELD).and_then(Value::as_str).filter(|t| !t.trim().is_empty()) {
                        Some(token) => self.on_event(LoginEvent::DiscordToken { token: token.to_owned() }),
                        None => self.set(LoginContent::Error { message: None, unsupported: false }),
                    }
                    return;
                }
                self.set(LoginContent::Cookies { step: step.clone(), submitting: true, error: None, via_server, view_url });
                let (logins, login_id) = (self.logins.clone(), self.login_id_for(&step));
                let refused = step.clone();
                self.launch_step(
                    move |message| {
                        if via_server {
                            // The login browser's sign-in is over by now: starting again is the way on.
                            LoginContent::error(message)
                        } else {
                            LoginContent::Cookies {
                                step: refused.clone(),
                                submitting: false,
                                error: Some(message),
                                via_server: false,
                                view_url: None,
                            }
                        }
                    },
                    async move { logins.submit_cookies(bridge, &login_id, step.step_id(), &values).await },
                );
            }
            LoginEvent::CancelDisplay => {
                let Some(LoginContent::Display { step, .. }) = self.current() else { return };
                if let Some(job) = self.state.lock().unwrap_or_else(|e| e.into_inner()).job.take() {
                    job.abort();
                }
                self.set(LoginContent::Display { step: step.clone(), cancelling: true });
                let this = self.clone();
                let login_id = step.login_id().map(str::to_owned).or_else(|| self.state.lock().unwrap_or_else(|e| e.into_inner()).login_id.clone());
                tokio::spawn(async move {
                    if let Some(id) = login_id {
                        let _ = this.logins.cancel_step(bridge, &id, step.step_id()).await;
                    }
                    // Back to the choice if there is one, else out of the window; the login is over either way.
                    let several = {
                        let mut state = this.state.lock().unwrap_or_else(|e| e.into_inner());
                        state.login_id = None;
                        state.flows.len() > 1
                    };
                    if several { this.set(this.flow_choice()) } else { (this.on_exit)(()) }
                });
            }
            LoginEvent::TryAgain => {
                self.cancel_open_login();
                self.restart();
            }
            LoginEvent::DiscordWeb => {
                // Discord ends a login made on this computer once the bridge uses it from the server (2026-12-30), so
                // it's made on the server; this computer's webview is only for servers whose login browser can't. A
                // server that couldn't be asked is an error: a login made here would only be ended.
                self.set(LoginContent::Loading);
                let this = self.clone();
                let job = tokio::spawn(async move {
                    match this.logins.login_browser_available(bridge).await {
                        Ok(true) => this.run_login_browser(discord_browser_step()).await,
                        Ok(false) => this.set(LoginContent::DiscordWeb { submitting: false }),
                        Err(e) => this.set(LoginContent::error(e.message)),
                    }
                });
                self.set_job(job.abort_handle());
            }
            LoginEvent::DiscordPaste => self.set(LoginContent::DiscordToken { submitting: false, error: None }),
            LoginEvent::DiscordToken { token } => {
                let token = token.trim().trim_matches('"').to_owned();
                if token.is_empty() {
                    return;
                }
                let current = self.current();
                let from_web = matches!(current, Some(LoginContent::DiscordWeb { .. } | LoginContent::Cookies { .. }));
                self.set(match current {
                    Some(LoginContent::DiscordWeb { .. }) => LoginContent::DiscordWeb { submitting: true },
                    Some(LoginContent::Cookies { step, via_server, view_url, .. }) => {
                        LoginContent::Cookies { step, submitting: true, error: None, via_server, view_url }
                    }
                    _ => LoginContent::DiscordToken { submitting: true, error: None },
                });
                let this = self.clone();
                let job = tokio::spawn(async move {
                    match this.logins.discord_token(&token).await {
                        Ok(()) => this.complete(String::new()),
                        Err(e) => {
                            warn!("Discord login was refused");
                            this.set(if from_web {
                                LoginContent::error(e.message)
                            } else {
                                LoginContent::DiscordToken { submitting: false, error: Some(e.message) }
                            });
                        }
                    }
                });
                self.set_job(job.abort_handle());
            }
        }
    }

    fn cancel_open_login(&self) {
        let (id, finished, job, browser) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (state.login_id.take(), state.finished, state.job.take(), state.browser_session.take())
        };
        if let Some(job) = job {
            job.abort();
        }
        if let Some(session) = browser {
            let logins = self.logins.clone();
            tokio::spawn(async move {
                let _ = logins.close_login_browser(&session).await;
            });
        }
        if let (Some(id), false) = (id, finished) {
            let (logins, bridge) = (self.logins.clone(), self.bridge());
            tokio::spawn(async move {
                if logins.cancel_login(bridge, &id).await.is_err() {
                    warn!("Couldn't cancel the {bridge} login");
                }
            });
        }
    }

    fn restart(self: &Arc<Self>) {
        if self.network == Network::Discord {
            // Discord's older bridge has no login flows.
            self.set(LoginContent::DiscordChoice);
            return;
        }
        self.set(LoginContent::Loading);
        let this = self.clone();
        let job = tokio::spawn(async move {
            let bridge = this.bridge();
            match this.logins.flows(bridge).await {
                Ok(received) => {
                    let ordered = ordered_flows(bridge, received);
                    this.state.lock().unwrap_or_else(|e| e.into_inner()).flows = ordered.clone();
                    let direct = direct_flow(bridge).filter(|id| ordered.iter().any(|f| f.id == *id));
                    match ordered.as_slice() {
                        [] => this.set(LoginContent::Error { message: None, unsupported: false }),
                        _ if direct.is_some() => {
                            let (logins, id) = (this.logins.clone(), direct.unwrap());
                            this.launch_flow(async move { logins.start(bridge, id).await });
                        }
                        [only] => {
                            let (logins, id) = (this.logins.clone(), only.id.clone());
                            this.launch_flow(async move { logins.start(bridge, &id).await });
                        }
                        _ => this.set(this.flow_choice()),
                    }
                }
                Err(e) => this.set(LoginContent::error(e.message)),
            }
        });
        self.set_job(job.abort_handle());
    }

    fn flow_choice(&self) -> LoginContent {
        let flows = self.state.lock().unwrap_or_else(|e| e.into_inner()).flows.clone();
        let recommended = recommended_flow(self.bridge(), &flows).map(|f| f.id.clone());
        LoginContent::Flows { flows, recommended }
    }

    fn launch_flow(self: &Arc<Self>, step: impl Future<Output = BridgeResult<LoginStep>> + Send + 'static) {
        self.set(LoginContent::Loading);
        self.launch_step(LoginContent::error, step);
    }

    /// Runs one request for a step; its answer is shown, or `on_failure` builds what a refusal shows.
    fn launch_step(
        self: &Arc<Self>,
        on_failure: impl Fn(String) -> LoginContent + Send + 'static,
        step: impl Future<Output = BridgeResult<LoginStep>> + Send + 'static,
    ) {
        let this = self.clone();
        let job = tokio::spawn(async move {
            match step.await {
                Ok(step) => this.show(step),
                Err(e) => this.set(on_failure(e.message)),
            }
        });
        self.set_job(job.abort_handle());
    }

    fn show(self: &Arc<Self>, step: LoginStep) {
        if let Some(id) = step.login_id() {
            self.state.lock().unwrap_or_else(|e| e.into_inner()).login_id = Some(id.to_owned());
        }
        match &step {
            LoginStep::UserInput { .. } => self.set(LoginContent::Input { step, submitting: false, error: None }),
            LoginStep::Cookies { .. } => self.show_cookies(step),
            LoginStep::Complete { instructions, .. } => self.complete(instructions.clone()),
            LoginStep::Unsupported { kind, .. } => {
                warn!("Unsupported login step {kind} on {}", self.bridge());
                self.set(LoginContent::Error { message: None, unsupported: true });
            }
            LoginStep::DisplayAndWait { .. } => {
                // The long poll starts as soon as the code shows; its answer is the next step.
                let (logins, bridge, login_id) = (self.logins.clone(), self.bridge(), self.login_id_for(&step));
                self.set(LoginContent::Display { step: step.clone(), cancelling: false });
                self.launch_step(LoginContent::error, async move {
                    logins.wait_display(bridge, &login_id, step.step_id()).await
                });
            }
        }
    }

    /// A cookies step: signed in on in the server's login browser when the server runs one and the network is on
    /// [`LOGIN_BROWSER_BRIDGES`], else in a webview on this computer. The login browser is opened at once; its
    /// values are submitted when it has them.
    fn show_cookies(self: &Arc<Self>, step: LoginStep) {
        let bridge = self.bridge();
        if !LOGIN_BROWSER_BRIDGES.contains(&bridge) {
            self.set(cookies_content(&step, false, None));
            return;
        }
        self.set(LoginContent::Loading);
        let this = self.clone();
        let job = tokio::spawn(async move {
            if this.logins.login_browser_available(bridge).await.unwrap_or(false) {
                this.run_login_browser(step).await;
            } else {
                this.set(cookies_content(&step, false, None));
            }
        });
        self.set_job(job.abort_handle());
    }

    /// Opens `step`'s website in the server's login browser, shows it, and submits its values once signed in.
    async fn run_login_browser(self: &Arc<Self>, step: LoginStep) {
        self.set(cookies_content(&step, true, None));
        let opened = self
            .logins
            .open_login_browser(self.bridge(), &step, LOGIN_BROWSER_WIDTH, LOGIN_BROWSER_HEIGHT, LOGIN_BROWSER_DENSITY)
            .await;
        let session = match opened {
            Ok(session) => session,
            Err(e) => return self.set(LoginContent::error(e.message)),
        };
        let closed = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !state.closed {
                state.browser_session = Some(session.id.clone());
            }
            state.closed
        };
        if closed {
            let _ = self.logins.close_login_browser(&session.id).await;
            return;
        }
        self.set(cookies_content(&step, true, Some(session.view_url.clone())));
        // Long polls until the website is signed in; its values then go to the bridge like a webview's.
        loop {
            match self.logins.await_login_browser(&session.id).await {
                Ok(Some(values)) => {
                    self.state.lock().unwrap_or_else(|e| e.into_inner()).browser_session = None;
                    return self.on_event(LoginEvent::SubmitCookies { values });
                }
                Ok(None) => {}
                Err(e) => {
                    self.state.lock().unwrap_or_else(|e| e.into_inner()).browser_session = None;
                    return self.set(LoginContent::error(e.message));
                }
            }
        }
    }

    fn complete(&self, instructions: String) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).finished = true;
        self.set(LoginContent::Complete { instructions });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;

    fn flow(id: &str) -> LoginFlow {
        LoginFlow { id: id.into(), name: id.into(), description: String::new() }
    }

    #[test]
    fn flows_and_the_roots_bridges_are_read() {
        let flows = parse_flows(
            r#"{"flows": [{"id": "qr", "name": "QR code", "description": "Scan it"}, {"id": "phone", "name": "Phone"}, {"name": "no id"}]}"#,
        );
        assert_eq!(
            flows,
            vec![
                LoginFlow { id: "qr".into(), name: "QR code".into(), description: "Scan it".into() },
                LoginFlow { id: "phone".into(), name: "Phone".into(), description: String::new() },
            ]
        );
        assert_eq!(parse_bridges(r#"{"ok": true, "bridges": ["whatsapp", "signal"]}"#), vec!["whatsapp", "signal"]);
    }

    #[test]
    fn whoami_gives_the_login_ids_to_log_out() {
        let json = r#"{"network": {"displayname": "WhatsApp"}, "logins": [{"id": "61400000000", "name": "+61 400", "state": {"state_event": "CONNECTED"}}, {"name": "no id"}]}"#;
        assert_eq!(parse_login_ids(json), vec!["61400000000".to_owned()]);
        assert!(parse_login_ids(r#"{"logins": null}"#).is_empty());
        assert!(parse_login_ids("{}").is_empty());
    }

    #[test]
    fn a_user_input_step_is_read() {
        let step = parse_step(
            r#"{"login_id": "l1", "type": "user_input", "step_id": "phone", "instructions": "Enter it",
                "user_input": {"fields": [
                  {"type": "phone_number", "id": "phone", "name": "Phone", "description": "With +", "pattern": "^\\+\\d+$"},
                  {"type": "select", "id": "kind", "name": "Kind", "default_value": "a", "optional": true, "options": ["a", "b"]},
                  {"type": "mystery", "id": "x"}
                ]}}"#,
            None,
        );
        let LoginStep::UserInput { login_id, step_id, fields, .. } = step else { panic!("{step:?}") };
        assert_eq!(login_id.as_deref(), Some("l1"));
        assert_eq!(step_id, "phone");
        assert_eq!(fields.iter().map(|f| f.kind).collect::<Vec<_>>(), [FieldType::PhoneNumber, FieldType::Select, FieldType::Other]);
        assert_eq!(fields[0].pattern.as_deref(), Some(r"^\+\d+$"));
        assert_eq!(fields[1].options, ["a", "b"]);
        assert!(fields[1].optional);
        assert_eq!(fields[1].default_value, "a");
    }

    #[test]
    fn a_display_and_wait_step_is_read_and_a_missing_login_id_falls_back() {
        let step = parse_step(
            r#"{"type": "display_and_wait", "step_id": "qr", "instructions": "Scan", "display_and_wait": {"type": "qr", "data": "abc", "can_cancel": true}}"#,
            Some("fallback"),
        );
        let LoginStep::DisplayAndWait { login_id, kind, data, can_cancel, .. } = step else { panic!("{step:?}") };
        assert_eq!(login_id.as_deref(), Some("fallback"));
        assert_eq!(kind, DisplayKind::Qr);
        assert_eq!(data, "abc");
        assert!(can_cancel);
        let emoji = parse_step(r#"{"type": "display_and_wait", "display_and_wait": {"type": "emoji", "data": "🐱"}}"#, None);
        let LoginStep::DisplayAndWait { kind, can_cancel, .. } = emoji else { panic!("{emoji:?}") };
        assert_eq!(kind, DisplayKind::Emoji);
        assert!(!can_cancel);
    }

    #[test]
    fn a_cookies_step_is_read() {
        let step = parse_step(
            r#"{"login_id": "l", "type": "cookies", "step_id": "c", "cookies": {
                 "url": "https://www.linkedin.com/login", "user_agent": "UA", "wait_for_url_pattern": "feed", "extract_js": "return 1",
                 "initial_cookies": [{"name": "a", "value": "b", "domain": ".x.com", "secure": true, "http_only": true}],
                 "fields": [{"id": "li_at", "required": true, "pattern": "^AQ", "sources": [
                    {"type": "cookie", "name": "li_at", "cookie_domain": ".linkedin.com"},
                    {"type": "request_header", "name": "Csrf-Token", "request_url_regex": "voyager"}]}]}}"#,
            None,
        );
        let LoginStep::Cookies { url, user_agent, wait_for_url_pattern, extract_js, hidden, initial_cookies, fields, .. } =
            step
        else {
            panic!("{step:?}")
        };
        assert_eq!(url, "https://www.linkedin.com/login");
        assert_eq!(user_agent.as_deref(), Some("UA"));
        assert_eq!(wait_for_url_pattern.as_deref(), Some("feed"));
        assert_eq!(extract_js.as_deref(), Some("return 1"));
        assert!(!hidden);
        assert!(initial_cookies[0].http_only);
        assert_eq!(initial_cookies.len(), 1);
        assert_eq!(fields.len(), 1);
        assert!(fields[0].required);
        assert_eq!(fields[0].sources.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["cookie", "request_header"]);
        assert_eq!(fields[0].sources[1].request_url_regex.as_deref(), Some("voyager"));
    }

    #[test]
    fn a_complete_step_is_read() {
        let step = parse_step(
            r#"{"login_id": "l", "type": "complete", "step_id": "done", "instructions": "Welcome", "complete": {"user_login_id": "u1"}}"#,
            None,
        );
        assert_eq!(
            step,
            LoginStep::Complete { login_id: Some("l".into()), instructions: "Welcome".into(), user_login_id: Some("u1".into()) }
        );
    }

    #[test]
    fn steps_the_app_cant_do_are_unsupported() {
        assert!(matches!(parse_step(r#"{"type": "client_http", "step_id": "x"}"#, None), LoginStep::Unsupported { .. }));
        assert_eq!(
            parse_step(r#"{"type": "something_new"}"#, None),
            LoginStep::Unsupported { login_id: None, kind: "something_new".into() }
        );
        // A cookies step without its details can't be shown either.
        assert!(matches!(parse_step(r#"{"type": "cookies"}"#, None), LoginStep::Unsupported { .. }));
        // Nor can an answer that isn't JSON.
        assert!(matches!(parse_step("<html>", None), LoginStep::Unsupported { .. }));
    }

    #[test]
    fn an_error_body_gives_the_bridges_message() {
        let error = parse_error(Some(r#"{"errcode": "FI.MAU.BAD", "error": "Wrong password"}"#), 400);
        assert_eq!(error.message, "Wrong password");
        assert_eq!(error.errcode.as_deref(), Some("FI.MAU.BAD"));
        assert_eq!(error.status, Some(400));
        assert_eq!(parse_error(Some("<html>"), 502).message, "the server returned 502");
        assert_eq!(parse_error(None, 500).message, "the server returned 500");
    }

    #[test]
    fn flows_are_ordered_with_the_computers_best_first() {
        let flows = vec![flow("qr"), flow("other"), flow("phone")];
        let ordered = ordered_flows("whatsapp", flows.clone());
        assert_eq!(ordered.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["qr", "phone", "other"]);
        assert_eq!(recommended_flow("whatsapp", &ordered).map(|f| f.id.as_str()), Some("qr"));
        // A bridge with no preference keeps its order and recommends nothing.
        let unknown = ordered_flows("unknown", flows.clone());
        assert_eq!(unknown.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["qr", "other", "phone"]);
        assert_eq!(recommended_flow("unknown", &flows), None);
        // Messenger: the website logins only (its password logins got the account locked), facebook.com first.
        let meta = vec![flow("messenger"), flow("facebook"), flow("messenger-lite"), flow("messenger-lite-android")];
        let meta = ordered_flows("meta", meta);
        assert_eq!(meta.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["facebook", "messenger"]);
        // Instagram's web login is recommended over the Android app's.
        let instagram = ordered_flows("instagram", vec![flow("android"), flow("instagram-password")]);
        assert_eq!(instagram.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["instagram-password", "android"]);
        assert_eq!(recommended_flow("instagram", &instagram).map(|f| f.id.as_str()), Some("instagram-password"));
    }

    /// The phone's `FakeLogins`: queued answers, and the calls made.
    #[derive(Default)]
    struct FakeLogins {
        flows: Vec<LoginFlow>,
        next: Mutex<VecDeque<BridgeResult<LoginStep>>>,
        hang_wait: bool,
        calls: Mutex<Vec<String>>,
        login_browser: bool,
        /// Why the server couldn't be asked for its login browser.
        login_browser_error: Option<&'static str>,
        /// What the login browser's waits answer, in turn: `None` while not signed in.
        browser_values: Mutex<VecDeque<Option<Map<String, Value>>>>,
    }

    impl FakeLogins {
        fn new(flows: &[&str], next: Vec<BridgeResult<LoginStep>>) -> Self {
            FakeLogins { flows: flows.iter().map(|id| flow(id)).collect(), next: Mutex::new(next.into()), ..Default::default() }
        }

        fn take(&self, call: String) -> BridgeResult<LoginStep> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(call);
            self.next.lock().unwrap_or_else(|e| e.into_inner()).pop_front().unwrap_or_else(|| Err(BridgeError::new("nothing queued")))
        }

        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
        }
    }

    #[async_trait]
    impl BridgeLogins for FakeLogins {
        async fn available(&self) -> Option<Vec<String>> {
            Some(vec!["whatsapp".into()])
        }
        async fn flows(&self, _: &str) -> BridgeResult<Vec<LoginFlow>> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push("flows".into());
            Ok(self.flows.clone())
        }
        async fn start(&self, _: &str, flow_id: &str) -> BridgeResult<LoginStep> {
            self.take(format!("start {flow_id}"))
        }
        async fn submit_user_input(&self, _: &str, login_id: &str, step_id: &str, _: &Map<String, Value>) -> BridgeResult<LoginStep> {
            self.take(format!("input {login_id}/{step_id}"))
        }
        async fn submit_cookies(&self, _: &str, _: &str, _: &str, _: &Map<String, Value>) -> BridgeResult<LoginStep> {
            self.take("cookies".into())
        }
        async fn wait_display(&self, _: &str, _: &str, step_id: &str) -> BridgeResult<LoginStep> {
            if self.hang_wait {
                self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(format!("wait {step_id}"));
                std::future::pending::<()>().await;
            }
            self.take(format!("wait {step_id}"))
        }
        async fn cancel_step(&self, _: &str, _: &str, _: &str) -> BridgeResult<LoginStep> {
            self.take("cancelStep".into())
        }
        async fn cancel_login(&self, _: &str, login_id: &str) -> BridgeResult<()> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(format!("cancelLogin {login_id}"));
            Ok(())
        }
        async fn discord_token(&self, _: &str) -> BridgeResult<()> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push("discord".into());
            Ok(())
        }
        async fn login_browser_available(&self, _: &str) -> BridgeResult<bool> {
            self.login_browser_error.map_or(Ok(self.login_browser), |e| Err(BridgeError::new(e)))
        }
        async fn open_login_browser(&self, bridge: &str, _: &LoginStep, width: u32, height: u32, _: f32) -> BridgeResult<LoginBrowserSession> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(format!("open {bridge} {width}x{height}"));
            Ok(LoginBrowserSession { id: "s1".into(), view_url: "https://h/view/s1/".into() })
        }
        async fn await_login_browser(&self, session_id: &str) -> BridgeResult<Option<Map<String, Value>>> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(format!("await {session_id}"));
            let next = self.browser_values.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            match next {
                Some(values) => Ok(values),
                // Nothing queued: still waiting, like the server's long poll.
                None => std::future::pending().await,
            }
        }
        async fn close_login_browser(&self, session_id: &str) -> BridgeResult<()> {
            self.calls.lock().unwrap_or_else(|e| e.into_inner()).push(format!("close {session_id}"));
            Ok(())
        }
    }

    fn input_step() -> LoginStep {
        LoginStep::UserInput { login_id: Some("l1".into()), step_id: "phone".into(), instructions: "Enter".into(), fields: vec![] }
    }

    fn qr_step() -> LoginStep {
        LoginStep::DisplayAndWait {
            login_id: Some("l1".into()),
            step_id: "qr".into(),
            instructions: "Scan".into(),
            kind: DisplayKind::Qr,
            data: "data".into(),
            image_url: None,
            can_cancel: true,
        }
    }

    fn login_model(network: Network, logins: &Arc<FakeLogins>) -> (NetworkLogin, Arc<std::sync::atomic::AtomicBool>) {
        let exited = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = exited.clone();
        let model = NetworkLogin::new(network, logins.clone(), |_| {}, move |()| {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        });
        (model, exited)
    }

    /// Lets the spawned steps run (the tests use a single-threaded runtime).
    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn several_flows_are_listed_with_the_recommended_one() {
        let logins = Arc::new(FakeLogins::new(&["phone", "qr"], vec![]));
        let (model, _) = login_model(Network::WhatsApp, &logins);
        settle().await;
        let LoginContent::Flows { flows, recommended } = model.content() else { panic!("{:?}", model.content()) };
        assert_eq!(flows.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["qr", "phone"]);
        assert_eq!(recommended.as_deref(), Some("qr"));
    }

    #[tokio::test]
    async fn a_single_flow_starts_at_once_and_a_wait_step_polls_for_its_answer() {
        let complete = LoginStep::Complete { login_id: Some("l1".into()), instructions: "Hi".into(), user_login_id: None };
        let logins = Arc::new(FakeLogins::new(&["qr"], vec![Ok(qr_step()), Ok(complete)]));
        let (model, _) = login_model(Network::Signal, &logins);
        settle().await;
        assert_eq!(model.content(), LoginContent::Complete { instructions: "Hi".into() });
        assert_eq!(logins.calls(), ["flows", "start qr", "wait qr"]);
        // A finished login isn't cancelled when the window closes.
        model.close();
        settle().await;
        assert!(!logins.calls().iter().any(|c| c.starts_with("cancelLogin")));
    }

    #[tokio::test]
    async fn input_is_submitted_and_a_refusal_keeps_the_form_with_the_message() {
        let logins =
            Arc::new(FakeLogins::new(&["phone"], vec![Ok(input_step()), Err(BridgeError::new("Wrong code")), Ok(input_step())]));
        let (model, _) = login_model(Network::WhatsApp, &logins);
        settle().await;
        assert_eq!(model.content(), LoginContent::Input { step: input_step(), submitting: false, error: None });
        model.on_event(LoginEvent::SubmitInput { values: Map::from_iter([("a".into(), "b".into())]) });
        settle().await;
        assert_eq!(
            model.content(),
            LoginContent::Input { step: input_step(), submitting: false, error: Some("Wrong code".into()) }
        );
        assert!(logins.calls().contains(&"input l1/phone".into()));
    }

    #[tokio::test]
    async fn closing_mid_login_cancels_it() {
        let logins = Arc::new(FakeLogins::new(&["phone"], vec![Ok(input_step())]));
        let (model, _) = login_model(Network::WhatsApp, &logins);
        settle().await;
        model.close();
        settle().await;
        assert!(logins.calls().contains(&"cancelLogin l1".into()));
    }

    #[tokio::test]
    async fn closing_during_a_wait_stops_it_and_cancels_the_login() {
        let logins = Arc::new(FakeLogins { hang_wait: true, ..FakeLogins::new(&["qr"], vec![Ok(qr_step())]) });
        let (model, _) = login_model(Network::Signal, &logins);
        settle().await;
        drop(model);
        settle().await;
        assert_eq!(logins.calls(), ["flows", "start qr", "wait qr", "cancelLogin l1"]);
    }

    #[tokio::test]
    async fn a_failure_and_an_unsupported_step_show_the_error() {
        let failing = Arc::new(FakeLogins::new(&["a"], vec![Err(BridgeError::new("Down"))]));
        let (model, _) = login_model(Network::WhatsApp, &failing);
        settle().await;
        assert_eq!(model.content(), LoginContent::Error { message: Some("Down".into()), unsupported: false });
        let unsupported = Arc::new(FakeLogins::new(
            &["a"],
            vec![Ok(LoginStep::Unsupported { login_id: Some("l1".into()), kind: "webauthn".into() })],
        ));
        let (other, _) = login_model(Network::WhatsApp, &unsupported);
        settle().await;
        assert_eq!(other.content(), LoginContent::Error { message: None, unsupported: true });
    }

    #[tokio::test]
    async fn going_back_from_the_only_flows_wait_step_exits() {
        let cancelled = LoginStep::Unsupported { login_id: Some("l1".into()), kind: "cancelled".into() };
        let logins = Arc::new(FakeLogins { hang_wait: true, ..FakeLogins::new(&["qr"], vec![Ok(qr_step()), Ok(cancelled)]) });
        let (model, exited) = login_model(Network::Signal, &logins);
        settle().await;
        assert!(matches!(model.content(), LoginContent::Display { .. }));
        model.on_event(LoginEvent::CancelDisplay);
        settle().await;
        assert!(exited.load(std::sync::atomic::Ordering::SeqCst));
        assert_eq!(logins.calls(), ["flows", "start qr", "wait qr", "cancelStep"]);
    }

    #[tokio::test]
    async fn discord_offers_a_web_login_or_a_pasted_token() {
        let logins = Arc::new(FakeLogins::default());
        let (model, _) = login_model(Network::Discord, &logins);
        assert_eq!(model.content(), LoginContent::DiscordChoice);
        model.on_event(LoginEvent::DiscordToken { token: "  tok  ".into() });
        settle().await;
        assert_eq!(model.content(), LoginContent::Complete { instructions: String::new() });
        assert_eq!(logins.calls(), ["discord"]);
    }

    #[tokio::test]
    async fn discord_signs_in_in_the_servers_login_browser() {
        let mut values = Map::new();
        values.insert("token".into(), Value::String("tok".into()));
        let logins = Arc::new(FakeLogins {
            login_browser: true,
            browser_values: Mutex::new(VecDeque::from([None, Some(values)])),
            ..Default::default()
        });
        let (model, _) = login_model(Network::Discord, &logins);
        model.on_event(LoginEvent::DiscordWeb);
        settle().await;
        assert_eq!(model.content(), LoginContent::Complete { instructions: String::new() });
        assert_eq!(logins.calls(), ["open discord 900x720", "await s1", "await s1", "discord"]);
    }

    #[tokio::test]
    async fn discord_signs_in_on_this_computer_only_when_the_server_cant() {
        let (model, _) = login_model(Network::Discord, &Arc::new(FakeLogins::default()));
        model.on_event(LoginEvent::DiscordWeb);
        settle().await;
        assert_eq!(model.content(), LoginContent::DiscordWeb { submitting: false });
        // A server that couldn't be asked isn't one that can't.
        let unreachable = FakeLogins { login_browser_error: Some("unreachable"), ..Default::default() };
        let (model, _) = login_model(Network::Discord, &Arc::new(unreachable));
        model.on_event(LoginEvent::DiscordWeb);
        settle().await;
        assert_eq!(model.content(), LoginContent::error("unreachable"));
    }

    fn cookies_step(url: &str) -> LoginStep {
        LoginStep::Cookies {
            login_id: Some("l1".into()),
            step_id: "cookies".into(),
            instructions: String::new(),
            url: url.into(),
            user_agent: Some("UA".into()),
            initial_cookies: Vec::new(),
            fields: vec![CookieField {
                id: "xs".into(),
                required: true,
                pattern: None,
                sources: vec![CookieSource {
                    kind: "cookie".into(),
                    name: "xs".into(),
                    request_url_regex: None,
                    cookie_domain: Some("facebook.com".into()),
                }],
            }],
            extract_js: None,
            wait_for_url_pattern: Some("^https://www\\.facebook\\.com/$".into()),
            hidden: false,
        }
    }

    #[test]
    fn the_login_browser_gets_the_cookies_step_and_gives_back_its_values() {
        let body = login_browser_open_body("meta", &cookies_step("https://www.facebook.com/"), 900, 720, 1.0);
        assert_eq!(body["bridge"], "meta");
        assert_eq!(body["url"], "https://www.facebook.com/");
        assert_eq!(body["user_agent"], "UA");
        assert_eq!(body["width"], 900);
        assert_eq!(body["fields"][0]["required"], true);
        assert_eq!(body["fields"][0]["sources"][0]["cookie_domain"], "facebook.com");
        assert_eq!(body["fields"][0]["sources"][0]["type"], "cookie");
        // Nothing is sent for a pattern or request URL regex the field doesn't have.
        assert!(body["fields"][0].get("pattern").is_none());
        assert!(body["fields"][0]["sources"][0].get("request_url_regex").is_none());

        // LinkedIn's fields are request headers: the server needs the request URL regex and the field's pattern.
        let mut linkedin = cookies_step("https://linkedin.com/login");
        if let LoginStep::Cookies { fields, .. } = &mut linkedin {
            *fields = vec![CookieField {
                id: "cookie".into(),
                required: true,
                pattern: Some(r"\bJSESSIONID=".into()),
                sources: vec![CookieSource {
                    kind: "request_header".into(),
                    name: "Cookie".into(),
                    request_url_regex: Some("https://www.linkedin.com".into()),
                    cookie_domain: None,
                }],
            }];
        }
        let body = login_browser_open_body("linkedin", &linkedin, 1080, 2200, 2.0);
        assert_eq!(body["fields"][0]["pattern"], r"\bJSESSIONID=");
        assert_eq!(body["fields"][0]["sources"][0]["request_url_regex"], "https://www.linkedin.com");

        let session = parse_login_browser_session(r#"{"session": "abc", "view": "view/abc/"}"#, "https://h:8448/_omnia/login-browser");
        assert_eq!(
            session,
            Some(LoginBrowserSession { id: "abc".into(), view_url: "https://h:8448/_omnia/login-browser/view/abc/".into() })
        );
        assert_eq!(parse_login_browser_session("{}", "https://h"), None);
        assert_eq!(parse_login_browser_values(r#"{"waiting": true}"#), None);
        let values = parse_login_browser_values(r#"{"values": {"xs": "1", "c_user": "2", "n": 3}}"#).unwrap();
        assert_eq!(values.len(), 2);
        assert_eq!(values["xs"], "1");
    }

    #[tokio::test]
    async fn messenger_signs_in_on_facebook_com_in_the_servers_login_browser() {
        let complete = LoginStep::Complete { login_id: Some("l1".into()), instructions: String::new(), user_login_id: None };
        let mut values = Map::new();
        values.insert("xs".into(), Value::String("1".into()));
        let logins = Arc::new(FakeLogins {
            login_browser: true,
            browser_values: Mutex::new(VecDeque::from([None, Some(values)])),
            // The password logins are never offered, and facebook.com starts without a choice.
            ..FakeLogins::new(
                &["messenger-lite-android", "messenger", "facebook"],
                vec![Ok(cookies_step("https://www.facebook.com/")), Ok(complete)],
            )
        });
        let (model, _) = login_model(Network::Meta, &logins);
        settle().await;
        assert_eq!(model.content(), LoginContent::Complete { instructions: String::new() });
        assert_eq!(logins.calls(), ["flows", "start facebook", "open meta 900x720", "await s1", "await s1", "cookies"]);
    }

    #[tokio::test]
    async fn the_login_browsers_view_is_shown_while_it_waits_and_closing_closes_it() {
        let logins = Arc::new(FakeLogins {
            login_browser: true,
            ..FakeLogins::new(&["cookies"], vec![Ok(cookies_step("https://www.linkedin.com/login"))])
        });
        let (model, _) = login_model(Network::LinkedIn, &logins);
        settle().await;
        let LoginContent::Cookies { via_server, view_url, .. } = model.content() else { panic!("{:?}", model.content()) };
        assert!(via_server);
        assert_eq!(view_url.as_deref(), Some("https://h/view/s1/"));
        model.close();
        settle().await;
        assert!(logins.calls().contains(&"close s1".to_owned()));
        assert!(logins.calls().contains(&"cancelLogin l1".to_owned()));
    }

    #[tokio::test]
    async fn without_a_login_browser_the_cookies_step_is_signed_in_on_this_computer() {
        let logins = Arc::new(FakeLogins::new(&["cookies"], vec![Ok(cookies_step("https://www.linkedin.com/login"))]));
        let (model, _) = login_model(Network::LinkedIn, &logins);
        settle().await;
        let LoginContent::Cookies { via_server, view_url, .. } = model.content() else { panic!("{:?}", model.content()) };
        assert!(!via_server);
        assert_eq!(view_url, None);
        assert_eq!(logins.calls(), ["flows", "start cookies"]);
        // A network that never uses it doesn't even ask.
        let signal = Arc::new(FakeLogins { login_browser: true, ..FakeLogins::new(&["qr"], vec![Ok(cookies_step("https://x.com/"))]) });
        let (model, _) = login_model(Network::Signal, &signal);
        settle().await;
        assert!(matches!(model.content(), LoginContent::Cookies { via_server: false, .. }));
    }

    #[test]
    fn whoami_accounts_parse_ids_profiles_states_and_errors() {
        let json = r#"{
            "network": {"displayname": "WhatsApp"},
            "logins": [
                {
                    "id": "61400000000",
                    "name": "Dom",
                    "profile": {"phone": "+61 400 000 000"},
                    "state": {"state_event": "CONNECTED"}
                },
                {
                    "id": "61411111111",
                    "state": {"state_event": "CONNECTED", "error": "wa-phone-offline", "message": "Phone offline"}
                },
                {
                    "id": "work-acct",
                    "remote_profile": {"username": "@work"},
                    "state": {"state": "BAD_CREDENTIALS", "reason": "Session expired"}
                },
                {"name": "no id"}
            ]
        }"#;
        assert_eq!(parse_login_ids(json), vec!["61400000000", "61411111111", "work-acct"]);
        assert_eq!(
            parse_whoami_accounts(json),
            vec![
                BridgeAccount {
                    id: "61400000000".into(),
                    name: "Dom".into(),
                    detail: Some("+61 400 000 000".into()),
                    state: LinkState::Connected,
                    message: None,
                },
                BridgeAccount {
                    id: "61411111111".into(),
                    name: "61411111111".into(),
                    detail: None,
                    state: LinkState::PhoneNeeded,
                    message: Some("Phone offline".into()),
                },
                BridgeAccount {
                    id: "work-acct".into(),
                    name: "@work".into(),
                    detail: Some("work-acct".into()),
                    state: LinkState::NeedsLogin,
                    message: Some("Session expired".into()),
                },
            ]
        );
        assert!(parse_whoami_accounts(r#"{"logins": null}"#).is_empty());
        assert!(parse_whoami_accounts("{}").is_empty());
    }

    #[test]
    fn discord_ping_parses_connected_reconnecting_and_logged_out() {
        assert_eq!(
            parse_discord_ping_accounts(r#"{"Discord": {"id": "12345", "username": "dom#0", "logged_in": true, "connected": true}}"#),
            vec![BridgeAccount {
                id: "12345".into(),
                name: "dom#0".into(),
                detail: Some("12345".into()),
                state: LinkState::Connected,
                message: None,
            }]
        );
        assert_eq!(
            parse_discord_ping_accounts(r#"{"discord": {"id": "12345", "logged_in": true, "connected": false}}"#),
            vec![BridgeAccount {
                id: "12345".into(),
                name: "12345".into(),
                detail: None,
                state: LinkState::Reconnecting,
                message: None,
            }]
        );
        assert!(
            parse_discord_ping_accounts(r#"{"Discord": {"logged_in": false, "connected": false}}"#).is_empty()
        );
        assert!(parse_discord_ping_accounts("{}").is_empty());
    }
}
