//! Website sign-ins (the phone's `OmniaLoginWebViews` and `OmniaGoogleSignIn`): a separate window shows the network's
//! own sign-in page, and omnia takes what the bridge needs from it once the user has signed in.
//!
//! - **Cookies** steps of the login window (LinkedIn, Messenger's and Instagram's web logins, Google Messages'
//!   "Google account" flow, ...): the step's fields from cookies (HttpOnly too), local storage, request headers the
//!   page's scripts set, and the step's `extract_js`; sent by themselves once every required one is there and the page
//!   is at the step's `wait_for_url_pattern`, or with Done in the login window.
//! - **Browser**: a cookies step signed in on in omnia's login browser on the server (Messenger, Instagram, LinkedIn,
//!   when the server runs one): the window shows the server's page (a noVNC view of Chromium on the server); the core
//!   waits for the sign-in on the server and submits the cookies itself, so nothing is read here.
//! - **Discord**: the account token, from the `Authorization` of Discord's own API requests.
//! - **Google**: Google Messages without omnia's login window: the Google account's cookies once Messages for web
//!   opens, sent to the bridge bot after `login google`.
//!
//! The window is private (incognito), so the app never keeps a session of the network, and has no access to omnia's
//! commands: its pages are the network's, not omnia's. The pure parts are in `omnia_core::omnia::login_cookies`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use omnia_core::omnia::bridge_login::{
    CookieField, LOGIN_BROWSER_HEIGHT, LOGIN_BROWSER_WIDTH, LoginContent, LoginEvent, LoginStep,
};
use omnia_core::omnia::login_cookies::{self as cookies, SeenHeader};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::webview::{Cookie, PageLoadEvent};
use tauri::{AppHandle, Emitter, Manager, Runtime, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use url::Url;

use crate::AppState;

const CHECK_INTERVAL: Duration = Duration::from_secs(2);
const EVAL_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum WebLogin {
    Cookies,
    Browser,
    Discord,
    Google,
}

/// What the main window hears about the sign-in window, as the `loginWeb` event.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
enum WebLoginEvent {
    /// The window is open. `ready`: a cookies step has every value it needs (Done can send them).
    Open { kind: WebLogin, ready: bool },
    /// The window closed: by the user, or by itself once it had what it needed (then sent).
    Closed { kind: WebLogin },
    /// Google Messages: the cookies went to the bot, whose chat this is.
    GoogleSent { room_id: String },
    Failed { kind: WebLogin, message: String },
}

/// The sign-in window that's open, if any.
#[derive(Default)]
pub struct LoginWeb {
    next: AtomicU64,
    open: Mutex<Option<Running>>,
}

struct Running {
    label: String,
    kind: WebLogin,
    /// A cookies step's values once all it needs is there, for Done.
    collected: Arc<Mutex<Option<HashMap<String, String>>>>,
    /// Wakes the watcher early (a page finished loading, or stop).
    poke: Sender<Poke>,
}

enum Poke {
    PageLoaded,
    Stop,
}

/// What a cookies step looks for.
struct CookiesStep {
    url: String,
    fields: Vec<CookieField>,
    extract_js: Option<String>,
    wait_for_url_pattern: Option<String>,
}

fn emit(app: &AppHandle, event: WebLoginEvent) {
    if let Err(e) = app.emit_to("main", "loginWeb", &event) {
        tracing::warn!("Couldn't tell the window about the sign-in: {e}");
    }
}

/// Opens the sign-in window for `kind` (closing one that's open). A cookies step is the login window's current one.
#[tauri::command]
pub async fn open_login_web(app: AppHandle, state: State<'_, AppState>, kind: WebLogin) -> Result<(), String> {
    close(&app);
    let omnia = state.session().await?;
    let (url, user_agent, initial, hidden, step, header_names) = match kind {
        WebLogin::Cookies => {
            let Some(LoginContent::Cookies {
                step:
                    LoginStep::Cookies {
                        url,
                        user_agent,
                        initial_cookies,
                        fields,
                        extract_js,
                        wait_for_url_pattern,
                        hidden,
                        ..
                    },
                ..
            }) = omnia.network_login_content()
            else {
                return Err("The login isn't waiting for a website sign-in".into());
            };
            let names = cookies::header_names(&fields);
            let initial = initial_cookies
                .iter()
                .map(|c| (cookies::initial_cookie_url(c, &url), c.clone()))
                .collect::<Vec<_>>();
            let step = CookiesStep { url: url.clone(), fields, extract_js, wait_for_url_pattern };
            (url, user_agent, initial, hidden, Some(step), names)
        }
        WebLogin::Browser => {
            let Some(LoginContent::Cookies { view_url: Some(view_url), .. }) = omnia.network_login_content() else {
                return Err("The server's login browser isn't open".into());
            };
            (view_url, None, Vec::new(), false, None, Vec::new())
        }
        WebLogin::Discord => {
            (cookies::DISCORD_LOGIN_URL.to_owned(), None, Vec::new(), false, None, vec!["authorization".to_owned()])
        }
        WebLogin::Google => (cookies::GOOGLE_MESSAGES_SIGN_IN_URL.to_owned(), None, Vec::new(), false, None, Vec::new()),
    };
    let url = Url::parse(&url).map_err(|_| format!("The sign-in page's address isn't valid: {url}"))?;

    let web = app.state::<LoginWeb>();
    let label = format!("login-web-{}", web.next.fetch_add(1, Ordering::Relaxed));
    let (poke, pokes) = channel();
    let on_load = poke.clone();
    let title = match kind {
        WebLogin::Google => "Sign in to Google Messages",
        WebLogin::Discord => "Log in to Discord",
        WebLogin::Cookies | WebLogin::Browser => "Sign in",
    };
    // The login browser's screen is made this size, so the page shows it whole.
    let (width, height) = match kind {
        WebLogin::Browser => (LOGIN_BROWSER_WIDTH as f64, LOGIN_BROWSER_HEIGHT as f64),
        _ => (960.0, 780.0),
    };
    // With cookies to set first, the page loads once they are.
    let start = if initial.is_empty() { url.clone() } else { Url::parse("about:blank").unwrap() };
    let mut builder = WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(start))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(420.0, 500.0)
        .resizable(kind != WebLogin::Browser)
        .center()
        .incognito(true)
        .visible(!hidden)
        .initialization_script(cookies::init_script(&header_names))
        .on_page_load(move |_, payload| {
            if payload.event() == PageLoadEvent::Finished {
                let _ = on_load.send(Poke::PageLoaded);
            }
        });
    if let Some(agent) = &user_agent {
        builder = builder.user_agent(agent);
    }
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main).map_err(|e| e.to_string())?;
    }
    let window = builder.build().map_err(|e| format!("Couldn't open the sign-in window: {e}"))?;
    if !initial.is_empty() {
        for (cookie_url, c) in &initial {
            let domain = c.domain.clone().or_else(|| Url::parse(cookie_url).ok().and_then(|u| u.host_str().map(str::to_owned)));
            let mut cookie = Cookie::build((c.name.clone(), c.value.clone()))
                .path(c.path.clone().unwrap_or_else(|| "/".into()))
                .secure(c.secure)
                .http_only(c.http_only);
            if let Some(domain) = domain {
                cookie = cookie.domain(domain);
            }
            if let Err(e) = window.set_cookie(cookie.build()) {
                tracing::warn!("Couldn't set a sign-in cookie: {e}");
            }
        }
        window.navigate(url.clone()).map_err(|e| e.to_string())?;
    }

    let collected = Arc::new(Mutex::new(None));
    *web.open.lock().unwrap_or_else(|e| e.into_inner()) = Some(Running { label: label.clone(), kind, collected: collected.clone(), poke });
    emit(&app, WebLoginEvent::Open { kind, ready: false });
    let watcher = Watcher { app: app.clone(), label, kind, step, collected, pokes };
    std::thread::Builder::new()
        .name("login-web".into())
        .spawn(move || watcher.run())
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Sends what a cookies step's window collected (its Done), if it has everything.
#[tauri::command]
pub async fn login_web_done(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let values = {
        let web = app.state::<LoginWeb>();
        let open = web.open.lock().unwrap_or_else(|e| e.into_inner());
        open.as_ref().filter(|r| r.kind == WebLogin::Cookies).and_then(|r| r.collected.lock().unwrap_or_else(|e| e.into_inner()).clone())
    };
    let Some(values) = values else { return Err("The sign-in isn't finished yet".into()) };
    close(&app);
    submit_cookies(&*state.session().await?, values)
}

/// Closes the sign-in window, if one is open.
#[tauri::command]
pub fn close_login_web(app: AppHandle) {
    close(&app);
}

fn close(app: &AppHandle) {
    let running = app.state::<LoginWeb>().open.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(running) = running {
        let _ = running.poke.send(Poke::Stop);
        if let Some(window) = app.get_webview_window(&running.label) {
            let _ = window.destroy();
        }
    }
}

/// Forgets the window `label` if it's the open one (it closed by itself). Returns whether it was.
fn forget(app: &AppHandle, label: &str) -> bool {
    let web = app.state::<LoginWeb>();
    let mut open = web.open.lock().unwrap_or_else(|e| e.into_inner());
    if open.as_ref().is_some_and(|r| r.label == label) {
        *open = None;
        true
    } else {
        false
    }
}

fn submit_cookies(omnia: &omnia_core::Omnia, values: HashMap<String, String>) -> Result<(), String> {
    let values: Map<String, Value> = values.into_iter().map(|(k, v)| (k, Value::String(v))).collect();
    omnia.network_login_event(LoginEvent::SubmitCookies { values }).map_err(|e| e.to_string())
}

/// Watches one sign-in window on its own thread: reading cookies blocks until the webview answers, which must not
/// happen on the main thread (it deadlocks on Windows) or the async runtime's.
struct Watcher {
    app: AppHandle,
    label: String,
    kind: WebLogin,
    step: Option<CookiesStep>,
    collected: Arc<Mutex<Option<HashMap<String, String>>>>,
    pokes: Receiver<Poke>,
}

/// What the watcher has seen so far; headers and `extract_js`'s result outlive the page they came from.
#[derive(Default)]
struct Seen {
    headers: Vec<SeenHeader>,
    extracted: HashMap<String, String>,
    local_storage: HashMap<String, String>,
    url: String,
}

enum Outcome {
    Waiting,
    Cookies(HashMap<String, String>),
    DiscordToken(String),
    Google(Map<String, Value>),
}

impl Watcher {
    fn run(self) {
        let mut seen = Seen::default();
        let mut ready = false;
        loop {
            match self.pokes.recv_timeout(CHECK_INTERVAL) {
                Ok(Poke::Stop) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(Poke::PageLoaded) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            }
            let Some(window) = self.app.get_webview_window(&self.label) else {
                // Closed by the user.
                if forget(&self.app, &self.label) {
                    emit(&self.app, WebLoginEvent::Closed { kind: self.kind });
                }
                return;
            };
            if self.kind == WebLogin::Browser {
                continue; // The core takes the sign-in from the server; this only notices the window closing.
            }
            self.look(&window, &mut seen);
            let outcome = self.outcome(&window, &seen, &mut ready);
            if matches!(outcome, Outcome::Waiting) {
                continue;
            }
            // Done: the window goes, then what it found is sent.
            if !forget(&self.app, &self.label) {
                return; // Closed meanwhile.
            }
            let _ = window.destroy();
            emit(&self.app, WebLoginEvent::Closed { kind: self.kind });
            self.finish(outcome);
            return;
        }
    }

    /// Reads the page: its URL, local storage, the headers its scripts set and `extract_js`'s result.
    fn look<R: Runtime>(&self, window: &WebviewWindow<R>, seen: &mut Seen) {
        let (names, extract_js) = match &self.step {
            Some(step) => (
                cookies::local_storage_names(&step.fields),
                step.extract_js.as_deref().filter(|_| seen.extracted.is_empty()),
            ),
            None => (Vec::new(), None),
        };
        let (tx, rx) = channel();
        if window.eval_with_callback(cookies::page_script(&names, extract_js), move |r| drop(tx.send(r))).is_err() {
            return;
        }
        let Ok(result) = rx.recv_timeout(EVAL_TIMEOUT) else { return };
        let page = cookies::parse_page(&result);
        if page.url.is_empty() {
            return;
        }
        if page.url != seen.url {
            // The address without its query, which can carry codes.
            tracing::debug!("Sign-in window at {}", page.url.split(['?', '#']).next().unwrap_or_default());
        }
        seen.url = page.url;
        seen.local_storage = page.local_storage;
        seen.headers.extend(page.headers);
        let excess = seen.headers.len().saturating_sub(200);
        seen.headers.drain(..excess);
        if seen.extracted.is_empty() {
            seen.extracted = page.extracted;
        }
    }

    fn outcome<R: Runtime>(&self, window: &WebviewWindow<R>, seen: &Seen, ready: &mut bool) -> Outcome {
        match self.kind {
            WebLogin::Browser => Outcome::Waiting,
            WebLogin::Discord => cookies::discord_token(&seen.headers).map_or(Outcome::Waiting, Outcome::DiscordToken),
            WebLogin::Google => {
                if !seen.url.starts_with(cookies::GOOGLE_MESSAGES_URL) {
                    return Outcome::Waiting;
                }
                cookies::google_messages_cookies(&cookies_for(window, cookies::GOOGLE_MESSAGES_URL))
                    .map_or(Outcome::Waiting, Outcome::Google)
            }
            WebLogin::Cookies => {
                let Some(step) = &self.step else { return Outcome::Waiting };
                let headers = cookies::header_values(&step.fields, &seen.headers);
                let read = |url: &str| cookies_for(window, url);
                let found = cookies::Seen {
                    cookies: &read,
                    local_storage: &seen.local_storage,
                    headers: &headers,
                    extracted: &seen.extracted,
                };
                let values = cookies::collect(&step.fields, &step.url, &found);
                let now_ready = cookies::missing(&step.fields, &values).is_empty();
                *self.collected.lock().unwrap_or_else(|e| e.into_inner()) = now_ready.then(|| values.clone());
                if now_ready != *ready {
                    *ready = now_ready;
                    emit(&self.app, WebLoginEvent::Open { kind: self.kind, ready: now_ready });
                }
                let at_end = step.wait_for_url_pattern.as_deref().is_none_or(|p| cookies::matches(Some(p), &seen.url));
                if now_ready && at_end { Outcome::Cookies(values) } else { Outcome::Waiting }
            }
        }
    }

    fn finish(&self, outcome: Outcome) {
        let (app, kind) = (self.app.clone(), self.kind);
        tauri::async_runtime::spawn(async move {
            let omnia = match app.state::<AppState>().session().await {
                Ok(omnia) => omnia,
                Err(message) => return emit(&app, WebLoginEvent::Failed { kind, message }),
            };
            let result = match outcome {
                Outcome::Waiting => Ok(()),
                Outcome::Cookies(values) => submit_cookies(&omnia, values),
                Outcome::DiscordToken(token) => {
                    omnia.network_login_event(LoginEvent::DiscordToken { token }).map_err(|e| e.to_string())
                }
                Outcome::Google(found) => match omnia.google_messages_login(found).await {
                    Ok(room_id) => {
                        emit(&app, WebLoginEvent::GoogleSent { room_id });
                        Ok(())
                    }
                    Err(e) => Err(e.to_string()),
                },
            };
            if let Err(message) = result {
                tracing::warn!("A website sign-in couldn't be sent: {message}");
                emit(&app, WebLoginEvent::Failed { kind, message });
            }
        });
    }
}

/// The cookies the webview would send to `url`, HttpOnly ones too.
fn cookies_for<R: Runtime>(window: &WebviewWindow<R>, url: &str) -> HashMap<String, String> {
    let Ok(url) = Url::parse(url) else { return HashMap::new() };
    match window.cookies_for_url(url.clone()) {
        Ok(list) => {
            tracing::debug!("{} sign-in cookies for {}", list.len(), url.host_str().unwrap_or_default());
            list.into_iter().map(|c| (c.name().to_owned(), c.value().to_owned())).collect()
        }
        Err(e) => {
            tracing::warn!("Couldn't read the sign-in window's cookies: {e}");
            HashMap::new()
        }
    }
}
