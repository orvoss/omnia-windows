//! Reading and writing omnia's account data, and keeping it live (see omnia-server's `docs/ACCOUNT_DATA.md`).
//!
//! Each type lives in a [`Store`]: its parsed value and the raw content it came from (so a write keeps keys this
//! version doesn't know). A write replaces the whole event, so it first fetches the type from the server: a change
//! another device made that hasn't reached this one yet is kept, not overwritten (when the server can't be asked, it
//! reads this computer's own store, and when that fails too the write is refused; a write that fails is undone). The SDK can't observe custom
//! account data, so omnia's server sends each device a to-device poke naming the type that changed ([`poke_type`]);
//! the store then fetches it from the server, which already has it (the local store may not yet: the poke can arrive
//! before the sync that brings the data). Everything is also fetched on a timer in case pokes are lost, a few at a
//! time ([`POLL_CONCURRENCY`]); a type the server said it doesn't have (404) is left out of those timed fetches until a
//! poke names it, it's written here, or the sync reconnects (most of omnia's types are never written by most users).
//!
//! Like omnia-android's `OmniaLiveSync`, but the phone reads its local store and so skips reads for
//! [`WRITE_SETTLE_MS`] after a write (a stale sync could undo it), which also drops another device's change made in
//! that minute until the next poll. Here only the start-up read comes from the local store (so omnia works offline),
//! with the settle time; every later read asks the server, which is never stale.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use matrix_sdk::{
    Client,
    ruma::{
        events::{AnyGlobalAccountDataEventContent, AnyToDeviceEvent, GlobalAccountDataEventType},
        serde::Raw,
    },
};
use serde_json::Value;
use tracing::{info, warn};

use crate::events::{CoreEvent, Sink};
use crate::omnia::account_data::{AccountDataType, WRITE_SETTLE_MS, short_name};

/// The to-device event omnia's server sends when one of the user's omnia types changes: `{"type": "<event type>"}`.
pub fn poke_type() -> String {
    crate::omnia::account_data::event_type("account_data")
}
/// The server is asked for everything this long after the session starts (the local store may be behind).
pub const FIRST_FETCH_AFTER: Duration = Duration::from_secs(2);
/// Re-read everything this often until the first poke, which shows the server sends them...
pub const POLL_INTERVAL: Duration = Duration::from_secs(30);
/// ...and this often after it.
pub const POLL_FALLBACK_INTERVAL: Duration = Duration::from_secs(300);
/// How many types are fetched from the server at once when fetching them all.
pub const POLL_CONCURRENCY: usize = 6;

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or_default()
}

/// One omnia account data type: its current value, kept in step with the server.
pub struct Store<T: AccountDataType> {
    state: Mutex<State<T>>,
    /// Held across a read-change-write so two changes made here can't interleave.
    write_lock: tokio::sync::Mutex<()>,
    /// Woken whenever the value changes (the chat list re-arranges on it).
    changed: Option<Arc<tokio::sync::Notify>>,
    /// Called with the value whenever it changes (the ad filter follows its settings so).
    on_change: Option<fn(&T)>,
}

struct State<T> {
    value: T,
    /// The content `value` came from (or was last written as); `Null` if there's none yet.
    raw: Value,
    last_write_at: i64,
    /// Whether the event has been read (or written) at least once, even if it doesn't exist yet.
    loaded: bool,
    /// Whether the server's 404 for it has been logged (once per session).
    missing_logged: bool,
    /// The server's last answer was 404 and nothing has said it changed since (a poke, a write here, a reconnect):
    /// the timed fetches skip it.
    missing_on_server: bool,
}

impl<T: AccountDataType> Default for Store<T> {
    fn default() -> Self {
        Self {
            state: Mutex::new(State {
                value: T::default(),
                raw: Value::Null,
                last_write_at: 0,
                loaded: false,
                missing_logged: false,
                missing_on_server: false,
            }),
            write_lock: Default::default(),
            changed: None,
            on_change: None,
        }
    }
}

impl<T: AccountDataType> Store<T> {
    /// A store that wakes `changed` whenever its value changes.
    pub fn notifying(changed: Arc<tokio::sync::Notify>) -> Self {
        Self { changed: Some(changed), ..Self::default() }
    }

    /// Also calls `on_change` with the value whenever it changes.
    pub fn with_hook(mut self, on_change: fn(&T)) -> Self {
        self.on_change = Some(on_change);
        self
    }

    /// The current value (the type's default until it has been read).
    pub fn get(&self) -> T {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).value.clone()
    }

    /// The content the value came from (`Null` if there's none yet): what [`AccountDataType::parse`] dropped too.
    pub fn raw(&self) -> Value {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).raw.clone()
    }

    /// Whether the type has been read at least once (an event that doesn't exist counts as read).
    pub fn is_loaded(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).loaded
    }

    /// Re-reads the type from the local store, unless it was written here in the last [`WRITE_SETTLE_MS`].
    /// Tells the UI when the value changed. A missing event leaves the value as it is.
    pub async fn refresh(&self, client: &Client, sink: &Sink) -> Result<()> {
        if now_ms() - self.state.lock().unwrap_or_else(|e| e.into_inner()).last_write_at < WRITE_SETTLE_MS {
            return Ok(());
        }
        let event_type = T::event_type();
        let raw = read(client, &event_type).await?;
        self.take_read(raw, Some(now_ms()), sink);
        Ok(())
    }

    /// Fetches the type from the server (never stale, so no settle time) and tells the UI when it changed.
    pub async fn fetch(&self, client: &Client, sink: &Sink) -> Result<()> {
        // Not while a change made here is being written: the fetch could see the server just before it.
        let _writing = self.write_lock.lock().await;
        let event_type = T::event_type();
        let raw = fetch(client, &event_type).await?;
        self.take_read(raw, None, sink);
        Ok(())
    }

    /// Takes in content read from the local store at `read_at`, or from the server (`None`); `raw` is `None` when the
    /// event doesn't exist.
    fn take_read(&self, raw: Option<Value>, read_at: Option<i64>, sink: &Sink) {
        let changed = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            // A write may have happened while reading.
            if read_at.is_some_and(|at| at - state.last_write_at < WRITE_SETTLE_MS) {
                return;
            }
            state.loaded = true;
            if read_at.is_none() {
                // Only the server's answer says whether it's there: this computer's store can be behind.
                state.missing_on_server = raw.is_none();
            }
            let Some(raw) = raw else {
                // The server answers 404 ("Account data not found", which the SDK logs without the type) for a type
                // no client has written yet; the value stays as it is.
                if read_at.is_none() && !state.missing_logged {
                    state.missing_logged = true;
                    info!("{} isn't on the server yet", T::event_type());
                }
                return;
            };
            if raw == state.raw {
                return;
            }
            let value = T::parse(&raw);
            state.raw = raw;
            let changed = value != state.value;
            state.value = value;
            changed
        };
        if changed {
            self.emit(sink);
        }
    }

    /// Changes the value with `change` and writes the whole event. The new value shows at once; if the write fails
    /// it is put back as it was (the phone's `setOmniaAccountData` hardening) and the error is returned.
    pub async fn update(&self, client: &Client, sink: &Sink, change: impl FnOnce(&mut T)) -> Result<T> {
        self.update_via(client, sink, change).await
    }

    /// [`Self::update`] against any [`Remote`] (a fake one in the tests).
    async fn update_via(&self, remote: &impl Remote, sink: &Sink, change: impl FnOnce(&mut T)) -> Result<T> {
        let _writing = self.write_lock.lock().await;
        // The change goes over the server's copy, so another device's change this one hasn't seen yet isn't lost. When
        // the server can't be asked, over this computer's own store (not the copy in memory, which may never have been
        // read: a write from it would drop keys another client added). When that can't be read either, nothing is
        // written: a write from a guess could undo the other devices' changes.
        let event_type = T::event_type();
        match remote.fetch(&event_type).await {
            Ok(raw) => self.take_read(raw, None, sink),
            Err(e) => {
                warn!("Couldn't fetch {event_type} before changing it: {e:#}");
                let raw = remote.read(&event_type).await.with_context(|| format!("not changing {event_type} without reading it first"))?;
                // Ignored while within the settle time of a write made here: this computer's copy is newer than the store's.
                self.take_read(raw, Some(now_ms()), sink);
            }
        }
        let (value, content, previous) = {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let previous = (state.value.clone(), state.raw.clone(), state.last_write_at, state.loaded);
            let mut value = state.value.clone();
            change(&mut value);
            let content = value.write(&state.raw);
            state.value = value.clone();
            state.raw = content.clone();
            state.last_write_at = now_ms();
            state.loaded = true;
            (value, content, previous)
        };
        self.emit(sink);
        if let Err(e) = remote.write(&event_type, &content).await {
            {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                (state.value, state.raw, state.last_write_at, state.loaded) = previous;
            }
            self.emit(sink);
            return Err(e);
        }
        // It's on the server now: back on the timer.
        self.forget_missing();
        Ok(value)
    }

    /// Whether the server's last answer was 404, with nothing since to say it changed.
    fn missing_on_server(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).missing_on_server
    }

    fn forget_missing(&self) {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).missing_on_server = false;
    }

    fn emit(&self, sink: &Sink) {
        if let Some(changed) = &self.changed {
            changed.notify_one();
        }
        if self.on_change.is_none() && !T::SENT_TO_UI {
            return;
        }
        let value = self.get();
        if let Some(on_change) = self.on_change {
            on_change(&value);
        }
        if !T::SENT_TO_UI {
            return;
        }
        let event_type = T::event_type();
        let name = short_name(&event_type).unwrap_or(&event_type);
        match serde_json::to_value(&value) {
            Ok(value) => sink(CoreEvent::AccountData { name: name.to_owned(), value }),
            Err(e) => warn!("Couldn't send {name} to the UI: {e}"),
        }
    }
}

/// Where a store reads and writes its event: the account (the real one), or a fake in the tests.
trait Remote: Send + Sync {
    /// From the server: never stale (`None`: there's no such event).
    fn fetch(&self, event_type: &str) -> impl Future<Output = Result<Option<Value>>> + Send;
    /// From this computer's own store: what sync last brought.
    fn read(&self, event_type: &str) -> impl Future<Output = Result<Option<Value>>> + Send;
    fn write(&self, event_type: &str, content: &Value) -> impl Future<Output = Result<()>> + Send;
}

impl Remote for Client {
    async fn fetch(&self, event_type: &str) -> Result<Option<Value>> {
        fetch(self, event_type).await
    }
    async fn read(&self, event_type: &str) -> Result<Option<Value>> {
        read(self, event_type).await
    }
    async fn write(&self, event_type: &str, content: &Value) -> Result<()> {
        write(self, event_type, content).await
    }
}

/// A [`Store`] of any type, so the live sync can refresh them all by event type.
pub trait AnyStore: Send + Sync {
    fn event_type(&self) -> String;
    fn refresh_boxed<'a>(&'a self, client: &'a Client, sink: &'a Sink) -> BoxFuture<'a, Result<()>>;
    fn fetch_boxed<'a>(&'a self, client: &'a Client, sink: &'a Sink) -> BoxFuture<'a, Result<()>>;
    /// Sends the current value to the UI (after the UI (re)loads).
    fn emit_current(&self, sink: &Sink);
    /// Whether the timed fetches skip it: the server said it doesn't have it, and nothing has said that changed.
    fn skips_timed_fetch(&self) -> bool {
        false
    }
    /// Fetches it on the next timed fetch again (a poke named it, or the sync reconnected).
    fn forget_missing(&self) {}
}

impl<T: AccountDataType> AnyStore for Store<T> {
    fn event_type(&self) -> String {
        T::event_type()
    }
    fn refresh_boxed<'a>(&'a self, client: &'a Client, sink: &'a Sink) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.refresh(client, sink))
    }
    fn fetch_boxed<'a>(&'a self, client: &'a Client, sink: &'a Sink) -> BoxFuture<'a, Result<()>> {
        Box::pin(self.fetch(client, sink))
    }
    fn emit_current(&self, sink: &Sink) {
        self.emit(sink);
    }
    fn skips_timed_fetch(&self) -> bool {
        self.missing_on_server()
    }
    fn forget_missing(&self) {
        Store::forget_missing(self);
    }
}

/// Which of `stores` a fetch of them all asks for: every one at the start (`timed` false), and on the timer those the
/// server hasn't said it doesn't have.
fn fetch_targets(stores: &[Arc<dyn AnyStore>], timed: bool) -> Vec<Arc<dyn AnyStore>> {
    stores.iter().filter(|s| !timed || !s.skips_timed_fetch()).cloned().collect()
}

/// Fetches `stores` from the server, [`POLL_CONCURRENCY`] at a time.
async fn fetch_all(client: Client, sink: Sink, stores: Vec<Arc<dyn AnyStore>>) {
    use futures_util::StreamExt as _;
    // Boxed first: a stream of the async blocks themselves trips rustc's higher-ranked `Send` inference in `spawn`.
    let fetches: Vec<BoxFuture<'static, ()>> = stores
        .into_iter()
        .map(|store| {
            let (client, sink) = (client.clone(), sink.clone());
            Box::pin(async move {
                if let Err(e) = store.fetch_boxed(&client, &sink).await {
                    warn!("Couldn't fetch {}: {e:#}", store.event_type());
                }
            }) as BoxFuture<'static, ()>
        })
        .collect();
    futures_util::stream::iter(fetches).buffer_unordered(POLL_CONCURRENCY).collect::<Vec<()>>().await;
}

/// Has every store fetched on the next timed fetch, whatever the server said before: after the sync reconnects.
pub fn forget_missing(stores: &[Arc<dyn AnyStore>]) {
    for store in stores {
        store.forget_missing();
    }
}

/// Which poked types are being fetched, so a burst of pokes for one type (they queue up while the computer sleeps) takes
/// at most two fetches: the one running, and one more for whatever changed after it started.
#[derive(Default)]
struct PokedFetches {
    /// The types being fetched, and whether each was poked again since its fetch started.
    running: std::collections::HashMap<String, bool>,
}

impl PokedFetches {
    /// Whether to fetch the poked type now (otherwise it's fetched again when its running fetch ends).
    fn poked(&mut self, event_type: &str) -> bool {
        match self.running.get_mut(event_type) {
            Some(again) => {
                *again = true;
                false
            }
            None => {
                self.running.insert(event_type.to_owned(), false);
                true
            }
        }
    }

    /// Whether to fetch the type again now that its fetch has ended.
    fn ended(&mut self, event_type: &str) -> bool {
        self.running.remove(event_type) == Some(true) && self.poked(event_type)
    }
}

/// Keeps `stores` live until dropped: fetches a type from the server when the server pokes it, every store
/// [`FIRST_FETCH_AFTER`] the start, and every store on a timer. `after_poll` runs after each timed fetch, the first
/// time after [`POLL_INTERVAL`], so a new session has synced its rooms first (it makes the note to self).
pub async fn run_live_sync<F, Fut>(client: Client, sink: Sink, stores: Arc<[Arc<dyn AnyStore>]>, mut after_poll: F)
where
    F: FnMut() -> Fut + Send,
    Fut: Future<Output = ()> + Send,
{
    let Some(own_user) = client.user_id().map(|u| u.to_string()) else { return };
    let (poke_tx, mut pokes) = tokio::sync::mpsc::unbounded_channel::<String>();
    let handle = client.add_event_handler(move |event: Raw<AnyToDeviceEvent>| {
        let poked = poked_type(&event, &own_user);
        let poke_tx = poke_tx.clone();
        async move {
            if let Some(poked) = poked {
                let _ = poke_tx.send(poked);
            }
        }
    });
    let _guard = client.event_handler_drop_guard(handle);

    let mut poked_once = false;
    let mut first_fetch = Some(tokio::time::Instant::now() + FIRST_FETCH_AFTER);
    let mut next_poll = tokio::time::Instant::now() + POLL_INTERVAL;
    // Each ends with the poked type it fetched (`None`: the first fetch of them all).
    let mut fetches = tokio::task::JoinSet::<Option<String>>::new();
    let mut poked_fetches = PokedFetches::default();
    let fetch_poked = |fetches: &mut tokio::task::JoinSet<Option<String>>, store: Arc<dyn AnyStore>| {
        let (client, sink) = (client.clone(), sink.clone());
        fetches.spawn(async move {
            let event_type = store.event_type();
            if let Err(e) = store.fetch_boxed(&client, &sink).await {
                warn!("Couldn't fetch {event_type}: {e:#}");
            }
            Some(event_type)
        });
    };
    loop {
        tokio::select! {
            Some(poked) = pokes.recv() => {
                poked_once = true;
                let Some(store) = stores.iter().find(|s| s.event_type() == poked).cloned() else { continue };
                // It changed on the server: back on the timer too, whatever this fetch finds.
                store.forget_missing();
                if poked_fetches.poked(&poked) {
                    fetch_poked(&mut fetches, store);
                }
            }
            () = tokio::time::sleep_until(first_fetch.unwrap_or(next_poll)), if first_fetch.is_some() => {
                first_fetch = None;
                let all = fetch_all(client.clone(), sink.clone(), fetch_targets(&stores, false));
                fetches.spawn(async move {
                    all.await;
                    None
                });
            }
            () = tokio::time::sleep_until(next_poll) => {
                fetch_all(client.clone(), sink.clone(), fetch_targets(&stores, true)).await;
                after_poll().await;
                next_poll = tokio::time::Instant::now() + if poked_once { POLL_FALLBACK_INTERVAL } else { POLL_INTERVAL };
            }
            Some(ended) = fetches.join_next(), if !fetches.is_empty() => match ended {
                Ok(Some(event_type)) => {
                    if poked_fetches.ended(&event_type)
                        && let Some(store) = stores.iter().find(|s| s.event_type() == event_type).cloned()
                    {
                        fetch_poked(&mut fetches, store);
                    }
                }
                Ok(None) => {}
                Err(e) => {
                    // It can't say which type it was, so none is held back.
                    warn!("A fetch of omnia's account data died: {e}");
                    poked_fetches = PokedFetches::default();
                }
            }
        }
    }
}

/// Reads a global account data event's content from the local store (what sync last brought).
pub async fn read(client: &Client, event_type: &str) -> Result<Option<Value>> {
    let raw = client
        .account()
        .account_data_raw(GlobalAccountDataEventType::from(event_type))
        .await
        .with_context(|| format!("reading {event_type}"))?;
    Ok(raw.map(|raw| {
        raw.deserialize_as_unchecked::<Value>().unwrap_or_else(|e| {
            // Lenient: a malformed event reads as empty.
            warn!("{event_type} isn't JSON: {e}");
            Value::Null
        })
    }))
}

/// Fetches a global account data event's content from the server (`None`: there's none).
pub async fn fetch(client: &Client, event_type: &str) -> Result<Option<Value>> {
    let raw = client
        .account()
        .fetch_account_data(GlobalAccountDataEventType::from(event_type))
        .await
        .with_context(|| format!("fetching {event_type}"))?;
    Ok(raw.map(|raw| {
        raw.deserialize_as_unchecked::<Value>().unwrap_or_else(|e| {
            warn!("{event_type} isn't JSON: {e}");
            Value::Null
        })
    }))
}

/// Writes a global account data event's whole content.
pub async fn write(client: &Client, event_type: &str, content: &Value) -> Result<()> {
    let raw: Raw<AnyGlobalAccountDataEventContent> =
        Raw::from_json(serde_json::value::to_raw_value(content).context("encoding account data")?);
    client
        .account()
        .set_account_data_raw(GlobalAccountDataEventType::from(event_type), raw)
        .await
        .with_context(|| format!("saving {event_type}"))?;
    Ok(())
}

/// The event type a to-device poke names, if `event` is a poke from `own_user` (anyone else's is ignored).
pub fn poked_type(event: &Raw<AnyToDeviceEvent>, own_user: &str) -> Option<String> {
    let event: Value = event.deserialize_as_unchecked().ok()?;
    if event.get("type")?.as_str()? != poke_type() || event.get("sender")?.as_str()? != own_user {
        return None;
    }
    let poked = event.get("content")?.get("type")?.as_str()?;
    (short_name(poked).is_some() || poked == super::linked_pairs::KEY).then(|| poked.to_owned())
}

#[cfg(test)]
mod tests {
    use serde::Serialize;
    use serde_json::json;

    use super::*;

    #[derive(Clone, Debug, Default, PartialEq, Serialize)]
    struct Names(Vec<String>);

    impl AccountDataType for Names {
        const EVENT_SUFFIX: &'static str = "test";
        fn parse(content: &Value) -> Self {
            Names(crate::omnia::account_data::strings(content.get("names")).into_iter().map(str::to_owned).collect())
        }
        fn write(&self, previous: &Value) -> Value {
            crate::omnia::account_data::overlay(
                crate::omnia::account_data::object(previous),
                [("names", Some(json!(self.0)))],
            )
        }
    }

    fn counting_sink() -> (Sink, Arc<Mutex<Vec<CoreEvent>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let s = seen.clone();
        (Arc::new(move |e| s.lock().unwrap_or_else(|e| e.into_inner()).push(e)), seen)
    }

    #[test]
    fn a_burst_of_pokes_takes_two_fetches() {
        let mut fetches = PokedFetches::default();
        assert!(fetches.poked("a"));
        for _ in 0..200 {
            assert!(!fetches.poked("a"));
        }
        assert!(fetches.poked("b"), "another type doesn't wait");
        assert!(fetches.ended("a"), "it changed since the first fetch started");
        assert!(!fetches.ended("a"));
        assert!(!fetches.ended("b"));
        assert!(fetches.poked("a"), "a later poke fetches at once");
    }

    #[test]
    fn a_read_parses_and_tells_the_ui_once() {
        let store = Store::<Names>::default();
        let (sink, seen) = counting_sink();
        store.take_read(Some(json!({"names": ["a"]})), Some(now_ms()), &sink);
        store.take_read(Some(json!({"names": ["a"]})), Some(now_ms()), &sink);
        assert_eq!(store.get(), Names(vec!["a".into()]));
        assert_eq!(seen.lock().unwrap_or_else(|e| e.into_inner()).len(), 1);
        assert!(store.is_loaded());
    }

    #[test]
    fn the_room_map_wakes_the_list_but_isnt_sent_to_the_ui() {
        let changed = Arc::new(tokio::sync::Notify::new());
        let store = Store::<crate::omnia::rooms::RoomMap>::notifying(changed.clone());
        let (sink, seen) = counting_sink();
        store.take_read(Some(json!({"version": 1, "rooms": {"!a:s": {"n": "whatsapp", "t": 5}}})), Some(now_ms()), &sink);
        assert!(store.get().get("!a:s").is_some());
        assert!(seen.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert!(futures_util::FutureExt::now_or_never(changed.notified()).is_some());
    }

    #[test]
    fn a_missing_event_counts_as_loaded_and_keeps_the_value() {
        let store = Store::<Names>::default();
        let (sink, seen) = counting_sink();
        store.take_read(None, Some(now_ms()), &sink);
        assert!(store.is_loaded());
        assert_eq!(store.get(), Names::default());
        assert!(seen.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    }

    #[test]
    fn reads_within_the_settle_time_of_a_write_are_ignored() {
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.state.lock().unwrap_or_else(|e| e.into_inner()).last_write_at = now_ms();
        store.take_read(Some(json!({"names": ["stale"]})), Some(now_ms()), &sink);
        assert_eq!(store.get(), Names::default());
        store.take_read(Some(json!({"names": ["new"]})), Some(now_ms() + WRITE_SETTLE_MS), &sink);
        assert_eq!(store.get(), Names(vec!["new".into()]));
    }

    #[test]
    fn the_servers_copy_is_taken_even_just_after_a_write() {
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.state.lock().unwrap_or_else(|e| e.into_inner()).last_write_at = now_ms();
        store.take_read(Some(json!({"names": ["from the phone"]})), None, &sink);
        assert_eq!(store.get(), Names(vec!["from the phone".into()]));
    }

    /// A [`Remote`] with a server copy, a local copy and a switch for each call to fail; keeps what's written.
    #[derive(Default)]
    struct FakeRemote {
        server: Mutex<Option<Result<Option<Value>, &'static str>>>,
        local: Mutex<Option<Result<Option<Value>, &'static str>>>,
        fail_write: std::sync::atomic::AtomicBool,
        written: Mutex<Vec<Value>>,
    }

    impl FakeRemote {
        fn answer(slot: &Mutex<Option<Result<Option<Value>, &'static str>>>) -> Result<Option<Value>> {
            match slot.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                Some(Ok(value)) => Ok(value),
                Some(Err(e)) => Err(anyhow::anyhow!(e)),
                None => Ok(None),
            }
        }
    }

    impl Remote for FakeRemote {
        async fn fetch(&self, _: &str) -> Result<Option<Value>> {
            Self::answer(&self.server)
        }
        async fn read(&self, _: &str) -> Result<Option<Value>> {
            Self::answer(&self.local)
        }
        async fn write(&self, _: &str, content: &Value) -> Result<()> {
            if self.fail_write.load(std::sync::atomic::Ordering::Relaxed) {
                anyhow::bail!("offline");
            }
            self.written.lock().unwrap_or_else(|e| e.into_inner()).push(content.clone());
            Ok(())
        }
    }

    fn add(name: &'static str) -> impl FnOnce(&mut Names) {
        move |n| n.0.push(name.to_owned())
    }

    #[tokio::test]
    async fn a_write_goes_over_the_servers_copy_not_a_stale_local_one() {
        // This computer's store is stale (empty); the server already has another device's change and a newer key.
        let remote = FakeRemote::default();
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"names": ["desktop"], "future": 2}))));
        *remote.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"names": []}))));
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.update_via(&remote, &sink, add("phone")).await.unwrap();
        assert_eq!(remote.written.lock().unwrap_or_else(|e| e.into_inner()).clone(), vec![json!({"names": ["desktop", "phone"], "future": 2})]);
        assert_eq!(store.get(), Names(vec!["desktop".into(), "phone".into()]));
    }

    #[tokio::test]
    async fn without_the_server_a_write_goes_over_this_computers_store_and_keeps_its_unknown_keys() {
        let remote = FakeRemote::default();
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("offline"));
        *remote.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"names": ["old"], "future": 1}))));
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.update_via(&remote, &sink, add("new")).await.unwrap();
        assert_eq!(remote.written.lock().unwrap_or_else(|e| e.into_inner()).clone(), vec![json!({"names": ["old", "new"], "future": 1})]);
    }

    #[tokio::test]
    async fn a_write_is_refused_when_neither_the_server_nor_the_store_can_be_read() {
        let remote = FakeRemote::default();
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("offline"));
        *remote.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("store closed"));
        let store = Store::<Names>::default();
        let (sink, seen) = counting_sink();
        assert!(store.update_via(&remote, &sink, add("new")).await.is_err());
        assert!(remote.written.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert_eq!(store.get(), Names::default());
        assert!(seen.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
    }

    #[tokio::test]
    async fn a_failed_write_is_undone_and_the_next_one_still_works() {
        let remote = FakeRemote::default();
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"names": ["old"], "future": 1}))));
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.update_via(&remote, &sink, add("added")).await.unwrap();
        assert_eq!(store.get(), Names(vec!["old".into(), "added".into()]));

        remote.fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"names": ["old", "added"], "future": 1}))));
        assert!(store.update_via(&remote, &sink, |n| n.0.retain(|x| x != "old")).await.is_err());
        assert_eq!(store.get(), Names(vec!["old".into(), "added".into()]));
        assert_eq!(store.raw(), json!({"names": ["old", "added"], "future": 1}));

        remote.fail_write.store(false, std::sync::atomic::Ordering::Relaxed);
        store.update_via(&remote, &sink, add("again")).await.unwrap();
        assert_eq!(remote.written.lock().unwrap_or_else(|e| e.into_inner()).last().unwrap(), &json!({"names": ["old", "added", "again"], "future": 1}));
    }

    #[tokio::test]
    async fn a_failed_write_tells_the_ui_the_old_value_again() {
        let remote = FakeRemote::default();
        remote.fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
        let store = Store::<Names>::default();
        let (sink, seen) = counting_sink();
        assert!(store.update_via(&remote, &sink, add("x")).await.is_err());
        let seen = seen.lock().unwrap_or_else(|e| e.into_inner());
        // The new value, then the old one back.
        assert_eq!(seen.len(), 2);
        assert!(matches!(&seen[1], CoreEvent::AccountData { value, .. } if *value == json!([])));
    }

    #[tokio::test]
    async fn ending_a_mute_keeps_a_room_muted_since_this_computers_store_last_synced() {
        // The phone's `expireDue keeps a freshly muted room even when the SDK cache is still stale`: with the server
        // out of reach the store here is all there is, and it still shows the old list (sync hasn't echoed the writes).
        use crate::omnia::muted_until::MutedUntil;
        let later = 9_000_000_000_000i64;
        let remote = FakeRemote::default();
        *remote.server.lock().unwrap_or_else(|e| e.into_inner()) = Some(Err("offline"));
        *remote.local.lock().unwrap_or_else(|e| e.into_inner()) = Some(Ok(Some(json!({"rooms": {"!a:x": 1000}}))));
        let store = Store::<MutedUntil>::default();
        let (sink, _) = counting_sink();
        store.take_read(Some(json!({"rooms": {"!a:x": 1000}})), Some(0), &sink);
        store.update_via(&remote, &sink, |m| m.mute(&["!b:x".to_owned()], Some(later))).await.unwrap();
        store.update_via(&remote, &sink, |m| m.mute(&["!c:x".to_owned()], Some(5_000))).await.unwrap();
        let due = store.get().due(6_000);
        assert_eq!(due, vec!["!a:x".to_owned(), "!c:x".to_owned()]);
        store.update_via(&remote, &sink, |m| m.unmute(&due)).await.unwrap();
        assert_eq!(store.get().rooms, std::collections::BTreeMap::from([("!b:x".to_owned(), later)]));
        assert_eq!(remote.written.lock().unwrap_or_else(|e| e.into_inner()).last().unwrap(), &json!({"rooms": {"!b:x": later}}));
    }

    #[test]
    fn only_the_servers_404_marks_a_type_missing_and_its_copy_clears_it() {
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        // This computer's store having nothing says nothing about the server.
        store.take_read(None, Some(now_ms()), &sink);
        assert!(!store.skips_timed_fetch());
        store.take_read(None, None, &sink);
        assert!(store.skips_timed_fetch(), "the server's 404");
        store.take_read(Some(json!({"names": ["a"]})), Some(now_ms() + WRITE_SETTLE_MS), &sink);
        assert!(store.skips_timed_fetch(), "a local read doesn't clear it");
        store.take_read(Some(json!({"names": ["a"]})), None, &sink);
        assert!(!store.skips_timed_fetch(), "the server has it now");
        store.take_read(None, None, &sink);
        AnyStore::forget_missing(&store);
        assert!(!store.skips_timed_fetch(), "a poke or reconnect forgets it");
    }

    #[tokio::test]
    async fn a_write_here_puts_a_missing_type_back_on_the_timer() {
        let remote = FakeRemote::default();
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        store.take_read(None, None, &sink);
        assert!(store.skips_timed_fetch());
        // The write's own fetch still finds nothing (the server has no copy yet); the write makes it.
        store.update_via(&remote, &sink, add("first")).await.unwrap();
        assert!(!store.skips_timed_fetch());
    }

    #[tokio::test]
    async fn a_failed_write_leaves_a_missing_type_off_the_timer() {
        let remote = FakeRemote::default();
        remote.fail_write.store(true, std::sync::atomic::Ordering::Relaxed);
        let store = Store::<Names>::default();
        let (sink, _) = counting_sink();
        assert!(store.update_via(&remote, &sink, add("x")).await.is_err());
        assert!(store.skips_timed_fetch(), "still not on the server");
    }

    #[test]
    fn timed_fetches_skip_missing_types_but_the_first_fetch_asks_for_all() {
        let (sink, _) = counting_sink();
        let present = Arc::new(Store::<Names>::default());
        present.take_read(Some(json!({"names": []})), None, &sink);
        let missing = Arc::new(Store::<Names>::default());
        missing.take_read(None, None, &sink);
        let unread = Arc::new(Store::<Names>::default());
        let stores: Vec<Arc<dyn AnyStore>> = vec![present.clone(), missing.clone(), unread.clone()];
        let ptr = |s: &Arc<dyn AnyStore>| Arc::as_ptr(s) as *const ();
        let targets = |timed| fetch_targets(&stores, timed).iter().map(ptr).collect::<Vec<_>>();
        assert_eq!(targets(false), stores.iter().map(ptr).collect::<Vec<_>>());
        assert_eq!(targets(true), vec![ptr(&stores[0]), ptr(&stores[2])]);
        forget_missing(&stores);
        assert_eq!(targets(true).len(), 3, "after a reconnect");
    }

    fn to_device(json: Value) -> Raw<AnyToDeviceEvent> {
        Raw::from_json(serde_json::value::to_raw_value(&json).unwrap())
    }

    #[test]
    fn pokes_from_the_user_name_a_type() {
        let hidden = crate::omnia::account_data::event_type("hidden");
        let poke = to_device(json!({"type": poke_type(), "sender": "@me:x", "content": {"type": hidden}}));
        assert_eq!(poked_type(&poke, "@me:x").as_deref(), Some(hidden.as_str()));
    }

    #[test]
    fn a_poke_can_name_the_linked_telegram_pairs() {
        let poke = to_device(json!({"type": poke_type(), "sender": "@me:x", "content": {"type": "omnia.telegram_pairs"}}));
        assert_eq!(poked_type(&poke, "@me:x").as_deref(), Some("omnia.telegram_pairs"));
    }

    #[test]
    fn pokes_from_anyone_else_or_for_other_types_are_ignored() {
        let hidden = crate::omnia::account_data::event_type("hidden");
        let poke = to_device(json!({"type": poke_type(), "sender": "@evil:x", "content": {"type": hidden}}));
        assert_eq!(poked_type(&poke, "@me:x"), None);
        let poke = to_device(json!({"type": poke_type(), "sender": "@me:x", "content": {"type": "m.direct"}}));
        assert_eq!(poked_type(&poke, "@me:x"), None);
        let other = to_device(json!({"type": "m.room_key", "sender": "@me:x", "content": {"type": hidden}}));
        assert_eq!(poked_type(&other, "@me:x"), None);
    }
}
