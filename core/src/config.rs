//! Runtime server configuration.
//!
//! No personal server URL, domain, account-data namespace, or API key is compiled into omnia. The homeserver URL is
//! entered once on sign-in (or placed in `<data_dir>/server.json`), and `omnia-server`'s
//! `/_omnia/provision/client-config` endpoint supplies the server name, account-data namespace, and runtime API keys.
//! Integration tests (built with the `test-server` feature, which the app never enables) can point the core at a
//! throwaway local Synapse instead.

use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// Default account-data namespace when the server hasn't supplied one (and in unit/local tests).
pub const DEFAULT_NAMESPACE: &str = "app.omnia";

/// The device name other sessions see.
#[cfg(target_os = "windows")]
pub const DEVICE_NAME: &str = "omnia on Windows";
#[cfg(target_os = "macos")]
pub const DEVICE_NAME: &str = "omnia on macOS";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub const DEVICE_NAME: &str = "omnia on Linux";

/// Persisted server configuration (`<data_dir>/server.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    #[serde(default)]
    pub homeserver_url: String,
    #[serde(default)]
    pub server_name: String,
    #[serde(default)]
    pub namespace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub klipy_key: Option<String>,
}

/// JSON returned by `<homeserver>/_omnia/provision/client-config`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteClientConfig {
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub namespace: Option<String>,
    #[serde(default)]
    pub klipy_key: Option<String>,
}

static STATE: OnceLock<RwLock<Option<ServerConfig>>> = OnceLock::new();

fn state() -> &'static RwLock<Option<ServerConfig>> {
    STATE.get_or_init(|| RwLock::new(None))
}

/// Path to the optional/persisted server configuration file.
pub fn config_path() -> PathBuf {
    crate::matrix::store::data_dir().join("server.json")
}

fn load_from_disk_sync() -> ServerConfig {
    let path = config_path();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return ServerConfig::default();
    };
    match serde_json::from_str::<ServerConfig>(&text) {
        Ok(mut cfg) => {
            cfg.homeserver_url = cfg.homeserver_url.trim().trim_end_matches('/').to_owned();
            cfg.server_name = cfg.server_name.trim().to_owned();
            cfg.namespace = cfg.namespace.trim().trim_end_matches('.').to_owned();
            cfg.klipy_key = cfg.klipy_key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
            cfg
        }
        Err(e) => {
            warn!("Couldn't parse {}: {e}", path.display());
            ServerConfig::default()
        }
    }
}

fn current() -> ServerConfig {
    if let Some(cfg) = state().read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return cfg.clone();
    }
    let loaded = load_from_disk_sync();
    let mut guard = state().write().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert(loaded).clone()
}

/// Loads `<data_dir>/server.json` if it hasn't been loaded yet.
pub fn init() {
    let _ = current();
}

/// Replaces the in-memory runtime configuration (without writing to disk).
pub fn set_runtime_config(mut cfg: ServerConfig) {
    cfg.homeserver_url = cfg.homeserver_url.trim().trim_end_matches('/').to_owned();
    cfg.server_name = cfg.server_name.trim().to_owned();
    cfg.namespace = cfg.namespace.trim().trim_end_matches('.').to_owned();
    cfg.klipy_key = cfg.klipy_key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
    *state().write().unwrap_or_else(|e| e.into_inner()) = Some(cfg);
}

/// Saves `cfg` to `<data_dir>/server.json` and applies it in memory.
pub async fn save_config(mut cfg: ServerConfig) -> Result<()> {
    cfg.homeserver_url = cfg.homeserver_url.trim().trim_end_matches('/').to_owned();
    cfg.server_name = cfg.server_name.trim().to_owned();
    cfg.namespace = cfg.namespace.trim().trim_end_matches('.').to_owned();
    cfg.klipy_key = cfg.klipy_key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty());
    let json = serde_json::to_string_pretty(&cfg).context("serialising server.json")?;
    crate::matrix::store::write_private_file(&config_path(), &json).await?;
    set_runtime_config(cfg);
    Ok(())
}

/// Points the core at a test homeserver (`url`, `server_name`) for the rest of the process. Only for integration
/// tests; must be called before anything signs in.
#[cfg(feature = "test-server")]
pub fn use_test_server(url: &str, server_name: &str) {
    set_runtime_config(ServerConfig {
        homeserver_url: url.trim_end_matches('/').to_owned(),
        server_name: server_name.to_owned(),
        namespace: DEFAULT_NAMESPACE.to_owned(),
        klipy_key: None,
    });
}

/// The configured homeserver URL, or empty if not yet configured.
pub fn homeserver_url() -> String {
    current().homeserver_url
}

/// Whether a homeserver URL is configured.
pub fn is_configured() -> bool {
    !homeserver_url().is_empty()
}

/// The Matrix server name used in user IDs (e.g. `example.com`).
pub fn server_name() -> String {
    current().server_name
}

/// The account-data namespace prefix without trailing dot (e.g. `app.omnia`).
pub fn namespace() -> String {
    let ns = current().namespace;
    if ns.is_empty() { DEFAULT_NAMESPACE.to_owned() } else { ns }
}

/// Optional KLIPY key placed directly in `server.json`.
pub fn configured_klipy_key() -> Option<String> {
    current().klipy_key
}

/// Normalises a homeserver URL typed by the user (`https://host:port` or `host:port`).
pub fn normalize_homeserver_url(input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Enter your homeserver URL");
    }
    let candidate = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };
    let parsed = reqwest::Url::parse(&candidate).context("That doesn't look like a valid homeserver URL")?;
    match parsed.scheme() {
        "https" | "http" => {}
        _ => bail!("Homeserver URL must use https:// or http://"),
    }
    if parsed.host_str().is_none() {
        bail!("Homeserver URL is missing a host name");
    }
    Ok(parsed.as_str().trim_end_matches('/').to_owned())
}

/// Fetches `<homeserver>/_omnia/provision/client-config`. When `access_token` is supplied, the server also returns
/// authenticated runtime keys (such as `klipyKey`).
pub async fn fetch_client_config(homeserver: &str, access_token: Option<&str>) -> Result<RemoteClientConfig> {
    let url = format!("{}/_omnia/provision/client-config", homeserver.trim_end_matches('/'));
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(12))
        .build()
        .context("building HTTP client for client-config")?;
    let mut req = http.get(&url);
    if let Some(token) = access_token {
        req = req.bearer_auth(token);
    }
    let resp = req.send().await.context("reaching client-config")?;
    if !resp.status().is_success() {
        bail!("client-config returned HTTP {}", resp.status().as_u16());
    }
    resp.json::<RemoteClientConfig>().await.context("parsing client-config")
}

/// Configures the homeserver for sign-in, asking `/_omnia/provision/client-config` for `serverName` and `namespace`
/// when available and persisting `<data_dir>/server.json`.
pub async fn configure_for_login(homeserver: &str, user: &str) -> Result<ServerConfig> {
    let url = normalize_homeserver_url(homeserver)?;
    let existing = current();
    let same_server = existing.homeserver_url == url;

    let remote = match fetch_client_config(&url, None).await {
        Ok(cfg) => Some(cfg),
        Err(e) => {
            warn!("Couldn't fetch client-config before sign-in ({e:#}); using local fallback");
            None
        }
    };

    let typed_server = user
        .trim()
        .trim_start_matches('@')
        .split_once(':')
        .map(|(_, s)| s.trim().to_owned())
        .filter(|s| !s.is_empty());

    let host_fallback = reqwest::Url::parse(&url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();

    let server_name = remote
        .as_ref()
        .and_then(|r| r.server_name.clone())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or(typed_server)
        .or_else(|| same_server.then(|| existing.server_name.clone()).filter(|s| !s.is_empty()))
        .unwrap_or(host_fallback);

    let namespace = remote
        .as_ref()
        .and_then(|r| r.namespace.clone())
        .map(|s| s.trim().trim_end_matches('.').to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| same_server.then(|| existing.namespace.clone()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| DEFAULT_NAMESPACE.to_owned());

    let cfg = ServerConfig {
        homeserver_url: url,
        server_name,
        namespace,
        klipy_key: if same_server { existing.klipy_key } else { None },
    };
    save_config(cfg.clone()).await?;
    Ok(cfg)
}

/// Refreshes runtime configuration from `omnia-server` using the signed-in Matrix access token, updating
/// `server.json` and storing any server-supplied KLIPY key in the OS secret store.
pub async fn refresh_from_server(access_token: &str) -> Result<()> {
    let base = homeserver_url();
    if base.is_empty() {
        return Ok(());
    }
    let remote = fetch_client_config(&base, Some(access_token)).await?;
    let mut cfg = current();
    let mut changed = false;
    if let Some(name) = remote.server_name.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
        if cfg.server_name != name {
            cfg.server_name = name;
            changed = true;
        }
    }
    if let Some(ns) = remote.namespace.map(|s| s.trim().trim_end_matches('.').to_owned()).filter(|s| !s.is_empty()) {
        if cfg.namespace != ns {
            cfg.namespace = ns;
            changed = true;
        }
    }
    if changed {
        save_config(cfg).await?;
        info!("Updated runtime server config from server");
    }
    if let Some(key) = remote.klipy_key.map(|s| crate::gifs::clean_key(&s)).filter(|s| !s.is_empty()) {
        crate::matrix::store::save_klipy_key(&key).await?;
    }
    Ok(())
}

/// The user id for what was typed on the sign-in screen: `alice`, `@alice` or `@alice:<server_name>`.
/// Returns `None` for an empty name or one on another server.
pub fn user_id_for(typed: &str) -> Option<String> {
    let name = typed.trim().trim_start_matches('@');
    let (local, server) = match name.split_once(':') {
        Some((local, server)) => (local, Some(server)),
        None => (name, None),
    };
    let configured_server = server_name();
    if local.is_empty() {
        return None;
    }
    if configured_server.is_empty() {
        let server = server.filter(|s| !s.is_empty())?;
        return Some(format!("@{}:{server}", local.to_lowercase()));
    }
    if server.is_some_and(|s| s != configured_server) {
        return None;
    }
    Some(format!("@{}:{configured_server}", local.to_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set_example_server() {
        set_runtime_config(ServerConfig {
            homeserver_url: "https://homeserver.example:8448".into(),
            server_name: "example.com".into(),
            namespace: DEFAULT_NAMESPACE.into(),
            klipy_key: None,
        });
    }

    #[test]
    fn a_bare_name_gets_configured_server() {
        set_example_server();
        assert_eq!(user_id_for("alice").as_deref(), Some("@alice:example.com"));
        assert_eq!(user_id_for(" @Alice ").as_deref(), Some("@alice:example.com"));
    }

    #[test]
    fn a_full_id_on_configured_server_is_kept() {
        set_example_server();
        assert_eq!(user_id_for("@alice:example.com").as_deref(), Some("@alice:example.com"));
    }

    #[test]
    fn other_servers_and_empty_names_are_refused() {
        set_example_server();
        assert_eq!(user_id_for("@alice:matrix.org"), None);
        assert_eq!(user_id_for(""), None);
        assert_eq!(user_id_for("@"), None);
    }

    #[test]
    fn normalize_homeserver_handles_scheme_and_trailing_slash() {
        assert_eq!(
            normalize_homeserver_url("homeserver.example:8448/").unwrap(),
            "https://homeserver.example:8448"
        );
        assert_eq!(
            normalize_homeserver_url("  https://homeserver.example:8448/// ").unwrap(),
            "https://homeserver.example:8448"
        );
        assert!(normalize_homeserver_url("").is_err());
        assert!(normalize_homeserver_url("ftp://homeserver.example").is_err());
    }
}
