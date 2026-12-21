//! omnia-server's own HTTP services (`<homeserver>/_omnia/<service>/...`): media streaming, Telegram extras,
//! bridge provisioning. They take the session's Matrix access token as a bearer token, like the phone's
//! `OmniaHomeserverApi`.

pub mod bridge_login;
pub mod search;
pub mod translate;

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::Client;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// A way to call omnia-server's services as the signed-in user. Cheap to clone (the SDK's HTTP client is shared).
#[derive(Clone)]
pub struct ServerApi {
    http: reqwest::Client,
    base: String,
    token: String,
}

/// A service answered with something other than 2xx.
#[derive(Debug)]
pub struct HttpStatus(pub u16, pub String);

impl std::fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server answered {}: {}", self.0, self.1)
    }
}

impl std::error::Error for HttpStatus {}

impl ServerApi {
    pub fn new(client: &Client) -> Result<Self> {
        let token = client.access_token().ok_or_else(|| anyhow!("Not signed in"))?;
        Ok(ServerApi {
            http: client.http_client().clone(),
            base: crate::config::homeserver_url().trim_end_matches('/').to_owned(),
            token,
        })
    }

    /// `<homeserver>/_omnia/<path>` (`path` without a leading slash, e.g. `media/<server>/<id>`).
    pub fn url(&self, path: &str) -> String {
        format!("{}/_omnia/{}", self.base, path.trim_start_matches('/'))
    }

    /// The homeserver's own API (`<homeserver>/_matrix/...`), for calls the SDK doesn't wrap.
    pub fn matrix_url(&self, path: &str) -> String {
        format!("{}/_matrix/{}", self.base, path.trim_start_matches('/'))
    }

    /// A request with the bearer token, for anything the helpers below don't cover (ranges, streaming).
    pub fn request(&self, method: reqwest::Method, url: &str) -> reqwest::RequestBuilder {
        self.http.request(method, url).bearer_auth(&self.token)
    }

    /// The HTTP client without omnia's token, for other services (Gemini).
    pub fn plain_client(&self) -> &reqwest::Client {
        &self.http
    }

    /// POSTs `body` as JSON to `<homeserver>/_omnia/<path>` and reads the JSON answer.
    pub async fn post_json<B: Serialize + ?Sized, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let response = self.request(reqwest::Method::POST, &self.url(path)).json(body).send().await.context("reaching omnia's server")?;
        read_json(response).await
    }

    /// GETs `<homeserver>/_omnia/<path>` and reads the JSON answer.
    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let response = self.request(reqwest::Method::GET, &self.url(path)).send().await.context("reaching omnia's server")?;
        read_json(response).await
    }
}

/// Whether a call that failed with `error` may work later: the server couldn't be reached, or is busy or broken (not a
/// refusal, which would only be repeated).
pub fn is_temporary(error: &anyhow::Error) -> bool {
    match error.downcast_ref::<HttpStatus>() {
        Some(HttpStatus(code, _)) => matches!(code, 408 | 429) || *code >= 500,
        None => error.downcast_ref::<reqwest::Error>().is_some_and(|e| !e.is_builder() && !e.is_decode()),
    }
}

/// `text` as one URL path segment (room and event ids have `!`, `$`, `:` and `/` in them).
pub fn segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The JSON of a 2xx answer; anything else is an [`HttpStatus`] error (find it with `downcast_ref`).
pub async fn read_json<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let status = response.status();
    if !status.is_success() {
        let text = response.text().await.unwrap_or_default();
        bail!(HttpStatus(status.as_u16(), text.chars().take(300).collect()));
    }
    response.json().await.context("reading the server's answer")
}
