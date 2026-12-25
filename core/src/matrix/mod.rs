//! The Matrix side: session, sync, chat list, timeline and recovery, on matrix-rust-sdk.

pub mod account;
pub mod account_data;
pub mod appearance;
mod cache_warm;
pub mod chat;
mod chat_list_shown;
pub mod composer;
mod describe;
pub mod details;
pub mod media;
mod facts;
mod gone_rooms;
pub mod kept;
pub mod linked_pairs;
mod list_typing;
mod note_to_self;
pub mod notifications;
pub mod links;
pub mod merged;
mod message_times;
mod warm;
pub mod notification_defaults;
pub mod omnia_data;
pub mod profile;
pub mod relay;
mod reels;
pub mod room_list;
pub mod search;
pub mod network_login;
pub mod new_chat;
pub mod send_later;
pub mod sent_in;
mod snooze;
pub mod spaces;
pub mod stream;
pub mod store;
mod tasks;
pub mod telegram;
mod telegram_comments;
pub mod themes;
pub mod timeline;
pub mod translation;
pub mod verification;
pub mod whatsapp_stories;

use std::sync::Arc;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use matrix_sdk::search_index::SearchIndexStoreKind;
use matrix_sdk::{
    Client, Room, SessionMeta, SessionTokens,
    authentication::matrix::MatrixSession,
    encryption::{BackupDownloadStrategy, EncryptionSettings, VerificationState},
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    notification_settings::RoomNotificationMode,
    ruma::{
        OwnedMxcUri, OwnedRoomId, RoomId, UInt, api::client::receipt::create_receipt::v3::ReceiptType,
        events::room::MediaSource,
    },
    sliding_sync::VersionBuilder,
};
use matrix_sdk_ui::{
    room_list_service::{
        RoomListLoadingState,
        filters::{new_filter_all, new_filter_non_left, new_filter_not, new_filter_space},
    },
    sync_service::{self, SyncService},
    timeline::{RoomExt, Timeline},
};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;
use tracing::{info, warn};

use crate::config::{DEVICE_NAME, homeserver_url, user_id_for};
use crate::diff::ListDiff;
use crate::events::{CoreEvent, Sink};
use crate::omnia::arrange::{self, ChatRow, ListFilter, Selection, View};
use crate::omnia::muted_until::MuteDuration;
use crate::omnia::network::Network;
use omnia_data::{OmniaData, SettingsChange};
use store::StoredSession;

/// Every room is loaded (like the phone), so sorting by latest message and filtering by network see them all.
const ALL_ROOMS: usize = 1_000_000;
/// The least time between two arrangements of the chat list during a busy sync (each one is complete).
const ARRANGE_SPACING: Duration = Duration::from_millis(200);
/// Events asked for per back pagination.
const PAGINATION_EVENTS: u16 = 40;

/// Every room's row as last arranged, shared by the chat list task (which replaces it), chat search and the relay.
pub(crate) type LatestRows = Arc<std::sync::Mutex<Arc<[ChatRow]>>>;

/// A signed-in omnia session. Dropping it stops everything it started.
pub struct Omnia {
    client: Client,
    sync: Arc<SyncService>,
    sink: Sink,
    /// Everything the session runs in the background, stopped when it signs out or is dropped.
    tasks: Arc<tasks::Tasks>,
    data: Arc<OmniaData>,
    selection: Arc<std::sync::Mutex<Selection>>,
    /// Rooms whose rows the room list task should build again (their notification mode changed, which the SDK's
    /// room list doesn't report). Taken by the task when it starts.
    rebuild_rows: tokio::sync::mpsc::UnboundedSender<Vec<OwnedRoomId>>,
    rebuild_rows_rx: std::sync::Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<Vec<OwnedRoomId>>>>,
    /// Each chat's last message time, for ordering the list when its latest event isn't a message.
    message_times: Arc<message_times::KeptMessageTimes>,
    /// Rooms the server says the user is no longer in, left out of the chat list.
    gone_rooms: Arc<gone_rooms::GoneRooms>,
    /// Every room's row as last arranged, for [`Omnia::every_chat`] and chat search: shared, so a search keystroke
    /// takes a pointer to it, not a copy of every row.
    latest_rows: LatestRows,
    /// Set to send the whole chat list again at the next arrangement.
    resend_list: Arc<std::sync::atomic::AtomicBool>,
    open: Mutex<Option<OpenRoom>>,
    /// Monotonic sequence for `open_room_at` calls so concurrent opens never commit out of order.
    open_seq: Arc<AtomicU64>,
    /// Serializes background `set_room_subscriptions` calls without blocking `self.open`.
    subscriptions_lock: Arc<Mutex<()>>,
    /// Live timelines of chats just closed, kept for a while so reopening one is instant.
    warm: std::sync::Mutex<warm::WarmTimelines>,
    generation: AtomicU64,
    /// The chat details pane's state: the open thread, fetched pinned messages.
    details: details::Extras,
    /// Verifying this session with another device.
    verifier: verification::Verifier,
    /// Every file the open chats have shown, so the protocol can serve encrypted ones.
    media: Arc<media::MediaRegistry>,
    /// Link previews asked for this session.
    previews: links::PreviewCache,
    /// Others' messages and their media kept for when they are deleted.
    kept: Arc<kept::Kept>,
    /// What desktop notifications depend on: the chat on screen, the chats with toasts up.
    notifier: Arc<notifications::Notifier>,
    /// The device relay: copied text and calls between the user's devices.
    relay: Arc<relay::Relay>,
    /// The networks' login window.
    logins: network_login::Logins,
    new_chat: new_chat::NewChat,
    /// Message search between its pages.
    searches: search::Searches,
    /// Translating chats (this computer's settings and saved translations).
    translation: Arc<translation::Translation>,
    /// Who is typing in the chats the list shows.
    list_typing: list_typing::ListTyping,
    /// The open Telegram post's comments, when they're read from its bridged discussion group's room.
    comments: std::sync::Mutex<Option<Arc<telegram_comments::CommentsSession>>>,
    /// Counts the opening and closing of comments, so one that finishes loading after another opened is dropped.
    comments_seq: AtomicU64,
}

struct OpenRoom {
    generation: u64,
    /// A live chat (not one opened at a message): its timelines can be kept warm when it closes.
    live: bool,
    /// When a cold live room opened with very few cached events, wait briefly for the room subscription sync
    /// before firing a competing `/messages` request.
    cold_wait_until: Option<tokio::time::Instant>,
    /// The opened room's timeline (a merged chat's main room, or whichever room has the message it was opened at).
    timeline: Arc<Timeline>,
    /// A merged chat's other rooms; empty for a chat of one room.
    others: Vec<merged::OpenMember>,
    send_via: merged::SharedSendVia,
    task: JoinHandle<()>,
    typing: JoinHandle<()>,
}

impl Drop for OpenRoom {
    fn drop(&mut self) {
        self.task.abort();
        self.typing.abort();
    }
}

impl Drop for Omnia {
    fn drop(&mut self) {
        self.tasks.abort_all();
    }
}

/// How the client learns which sliding sync the server has.
enum Discovery {
    /// Ask the server (`/versions`): signing in, which needs the server anyway.
    AskServer,
    /// Native sliding sync without asking: restoring a session, which must work offline (omnia starts with the
    /// computer, usually before Tailscale is up). The session was made against the same server, which has it.
    Assume,
}

async fn build_client(passphrase: &str, discovery: Discovery) -> Result<Client> {
    let versions = match discovery {
        Discovery::AskServer => VersionBuilder::DiscoverNative,
        Discovery::Assume => VersionBuilder::Native,
    };
    // Keepalives and idle eviction detect half-open connections quickly after macOS sleep, App Nap, or Tailscale
    // peer rekeying instead of letting pooled HTTP/2 requests hang until TCP times out.
    let http_client = reqwest::Client::builder()
        .user_agent("matrix-rust-sdk")
        .min_tls_version(reqwest::tls::Version::TLS_1_2)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(30))
        .tcp_keepalive(Duration::from_secs(30))
        .http2_keep_alive_interval(Duration::from_secs(20))
        .http2_keep_alive_timeout(Duration::from_secs(10))
        .http2_keep_alive_while_idle(true)
        .pool_idle_timeout(Duration::from_secs(45))
        .build()
        .context("setting up the HTTP client")?;
    Client::builder()
        .homeserver_url(homeserver_url())
        .http_client(http_client)
        .sqlite_store(store::sdk_store_dir(), Some(passphrase))
        // Message search's index of what this computer has seen (encrypted chats too), next to the SDK's stores so
        // it goes with them.
        .search_index_store(SearchIndexStoreKind::EncryptedDirectory(
            store::sdk_store_dir().join("search"),
            passphrase.to_owned(),
        ))
        .sliding_sync_version_builder(versions)
        .with_encryption_settings(EncryptionSettings {
            auto_enable_cross_signing: true,
            backup_download_strategy: BackupDownloadStrategy::AfterDecryptionFailure,
            auto_enable_backups: true,
        })
        .build()
        .await
        .context("setting up the Matrix client")
}

impl Omnia {
    /// Signs back in with the saved session, if there is one.
    pub async fn restore(sink: Sink) -> Result<Option<Arc<Self>>> {
        if !crate::config::is_configured() {
            return Ok(None);
        }
        let Some(saved) = store::load().await? else { return Ok(None) };
        let client = build_client(&saved.store_passphrase, Discovery::Assume).await?;
        let session = MatrixSession {
            meta: SessionMeta { user_id: saved.user_id.parse()?, device_id: saved.device_id.as_str().into() },
            tokens: SessionTokens { access_token: saved.access_token.clone(), refresh_token: None },
        };
        client.restore_session(session).await.context("restoring the session")?;
        info!("Restored the session of {}", saved.user_id);
        Self::start(client, sink).await.map(Some)
    }

    /// Signs in to omnia's server with a password. `user` is what was typed: `alice` or a full user id.
    pub async fn login(user: &str, password: &str, sink: Sink) -> Result<Arc<Self>> {
        if !crate::config::is_configured() {
            anyhow::bail!("Enter your homeserver URL first");
        }
        let user_id = user_id_for(user).ok_or_else(|| anyhow!("Use your omnia user name"))?;
        // A new login gets new stores; the old ones belong to a device that's gone.
        store::clear().await;
        let dir = store::sdk_store_dir();
        if dir.exists() {
            tokio::fs::remove_dir_all(&dir).await.context("removing the old session's data")?;
        }
        let passphrase = store::new_passphrase();
        let client = build_client(&passphrase, Discovery::AskServer).await?;
        client
            .matrix_auth()
            .login_username(&user_id, password)
            .initial_device_display_name(DEVICE_NAME)
            .send()
            .await
            .map_err(|e| anyhow!(login_error(&e)))?;
        let session = client.matrix_auth().session().context("no session after signing in")?;
        store::save(&StoredSession {
            user_id: session.meta.user_id.to_string(),
            device_id: session.meta.device_id.to_string(),
            access_token: session.tokens.access_token.clone(),
            store_passphrase: passphrase,
        })
        .await?;
        info!("Signed in as {user_id}");
        if let Err(e) = crate::config::refresh_from_server(&session.tokens.access_token).await {
            warn!("Couldn't refresh client-config after sign-in: {e:#}");
        }
        let omnia = Self::start(client, sink).await?;
        omnia.recover_with_saved_key();
        Ok(omnia)
    }

    /// A new session on a computer that has verified before uses the recovery key that worked then, so it isn't
    /// asked for again. A key that no longer works (the account's was changed) is forgotten.
    fn recover_with_saved_key(&self) {
        let client = self.client.clone();
        self.spawn(async move {
            let Some(key) = store::load_recovery_key().await else { return };
            // Waits for the server's view of the account's keys, like the banner does before asking.
            let mut states = client.encryption().verification_state();
            while states.get() == matrix_sdk::encryption::VerificationState::Unknown {
                if states.next().await.is_none() {
                    return;
                }
            }
            if states.get() == matrix_sdk::encryption::VerificationState::Verified {
                return;
            }
            match client.encryption().recovery().recover(&key).await {
                Ok(()) => info!("Verified this session with the saved recovery key"),
                // Only a key that doesn't fit is forgotten, not one that met a network or store error.
                Err(matrix_sdk::encryption::recovery::RecoveryError::SecretStorage(
                    e @ matrix_sdk::encryption::secret_storage::SecretStorageError::SecretStorageKey(_),
                )) => {
                    warn!("The saved recovery key didn't work ({e}); forgetting it");
                    store::clear_recovery_key().await;
                }
                Err(e) => warn!("Couldn't verify with the saved recovery key: {e}"),
            }
        });
    }

    async fn start(client: Client, sink: Sink) -> Result<Arc<Self>> {
        let sync = Arc::new(SyncService::builder(client.clone()).with_offline_mode().build().await?);
        let (rebuild_rows, rebuild_rows_rx) = tokio::sync::mpsc::unbounded_channel();
        let kept = kept::Kept::new(client.clone());
        let translation = translation::Translation::new(crate::server::ServerApi::new(&client)?).await;
        let omnia = Arc::new(Self {
            translation,
            list_typing: Default::default(),
            comments: Default::default(),
            comments_seq: AtomicU64::new(0),
            rebuild_rows,
            rebuild_rows_rx: std::sync::Mutex::new(Some(rebuild_rows_rx)),
            client,
            sync,
            sink,
            tasks: Arc::new(tasks::Tasks::new()),
            data: Arc::new(OmniaData::new()),
            selection: Default::default(),
            resend_list: Default::default(),
            latest_rows: Arc::new(std::sync::Mutex::new(Arc::from(Vec::new()))),
            message_times: Arc::new(message_times::KeptMessageTimes::load()),
            gone_rooms: Default::default(),
            open: Mutex::new(None),
            open_seq: Arc::new(AtomicU64::new(0)),
            subscriptions_lock: Arc::new(Mutex::new(())),
            warm: Default::default(),
            generation: AtomicU64::new(0),
            details: Default::default(),
            verifier: Default::default(),
            media: Default::default(),
            previews: Default::default(),
            kept,
            notifier: Arc::new(notifications::Notifier::new()),
            relay: Default::default(),
            logins: Default::default(),
            new_chat: Default::default(),
            searches: Default::default(),
        });
        omnia.spawn_watchers();
        omnia.spawn_live_sync().await;
        omnia.spawn_notifications().await;
        omnia.spawn(Self::run_mute_expiry(Arc::downgrade(&omnia), omnia.data.mutes_changed.clone()));
        omnia.spawn_nsfw_watcher();
        omnia.spawn_send_later();
        omnia.spawn_room_list().await?;
        omnia.sync.start().await;
        if let Some(token) = omnia.client.access_token() {
            omnia.spawn(async move {
                if let Err(e) = crate::config::refresh_from_server(&token).await {
                    warn!("Couldn't refresh client-config from server: {e:#}");
                }
            });
        }
        omnia.spawn(cache_warm::run_prewarm(
            omnia.client.clone(),
            omnia.sync.clone(),
            omnia.latest_rows.clone(),
            omnia.data.clone(),
        ));
        Ok(omnia)
    }

    /// This session's device ID (for bug reports).
    pub fn device_id(&self) -> Option<String> {
        self.client.device_id().map(|d| d.to_string())
    }

    pub fn user_id(&self) -> String {
        self.client.user_id().map(|u| u.to_string()).unwrap_or_default()
    }

    /// The SDK client, for the integration tests.
    #[cfg(feature = "test-server")]
    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Runs the note to self's step now instead of after the next poll, for the integration tests.
    #[cfg(feature = "test-server")]
    pub async fn ensure_note_to_self(&self) -> Result<bool> {
        note_to_self::ensure(&self.client, &self.sink, &self.data).await
    }

    /// The session's access token, for omnia-server's own services.
    pub fn access_token(&self) -> Option<String> {
        self.client.access_token()
    }

    /// omnia-server's own services, as this session.
    pub fn server_api(&self) -> Result<crate::server::ServerApi> {
        crate::server::ServerApi::new(&self.client)
    }

    fn spawn(&self, fut: impl Future<Output = ()> + Send + 'static) {
        self.tasks.spawn(fut);
    }

    fn spawn_watchers(&self) {
        self.verifier.listen(&self.client, self.sink.clone());
        let sink = self.sink.clone();
        let mut states = self.sync.state();
        let sync = self.sync.clone();
        // Weak: the tasks own this watcher, so it mustn't keep them alive.
        let tasks = Arc::downgrade(&self.tasks);
        let stores = self.data.live();
        self.spawn(async move {
            let mut was_running = matches!(states.get(), sync_service::State::Running);
            sink(CoreEvent::Sync { state: sync_state_name(&states.get()) });
            // The SDK's offline mode retries a lost connection by itself, but a sync that stopped on an error stays
            // stopped: start it again, waiting longer each time it fails in a row (5 s up to 2 min).
            let mut failures = 0u32;
            while let Some(state) = states.next().await {
                sink(CoreEvent::Sync { state: sync_state_name(&state) });
                match state {
                    sync_service::State::Error(_) => {
                        let wait = SYNC_RETRY_FIRST.saturating_mul(1 << failures.min(5)).min(SYNC_RETRY_MAX);
                        failures += 1;
                        warn!("Sync stopped on an error; starting it again in {} s", wait.as_secs());
                        let sync = sync.clone();
                        // One of the session's tasks, so signing out stops a restart that's waiting.
                        let Some(tasks) = tasks.upgrade() else { break };
                        tasks.spawn(async move {
                            tokio::time::sleep(wait).await;
                            sync.start().await;
                        });
                    }
                    sync_service::State::Running => {
                        failures = 0;
                        if !was_running {
                            // Reconnected (after an error, going offline or the computer sleeping): the account data
                            // types the server didn't have are asked for again on the next timed fetch.
                            account_data::forget_missing(&stores);
                        }
                    }
                    _ => {}
                }
                was_running = matches!(state, sync_service::State::Running);
            }
        });

        // After the computer sleeps (even briefly) or macOS App Nap throttles timers, a sync request held open
        // across it can hang until TCP times out: compare wall clock against monotonic uptime (which pauses during
        // macOS/Linux sleep) and also catch timer drift (Windows / App Nap), then restart sync afresh.
        let sync = self.sync.clone();
        self.spawn(async move {
            let mut last_wall = std::time::SystemTime::now();
            let mut last_mono = std::time::Instant::now();
            loop {
                tokio::time::sleep(WAKE_CHECK).await;
                let now_wall = std::time::SystemTime::now();
                let now_mono = std::time::Instant::now();
                let wall_elapsed = now_wall.duration_since(last_wall).unwrap_or(Duration::ZERO);
                let mono_elapsed = now_mono.saturating_duration_since(last_mono);
                last_wall = now_wall;
                last_mono = now_mono;
                if did_wake_from_sleep(wall_elapsed, mono_elapsed)
                    && matches!(sync.state().get(), sync_service::State::Running | sync_service::State::Offline)
                {
                    info!(
                        "The computer woke up (wall {}s, mono {}s); restarting sync",
                        wall_elapsed.as_secs(),
                        mono_elapsed.as_secs()
                    );
                    sync.stop().await;
                    sync.start().await;
                }
            }
        });

        let sink = self.sink.clone();
        let mut verification = self.client.encryption().verification_state();
        self.spawn(async move {
            sink(CoreEvent::Verification { state: verification_name(verification.get()) });
            while let Some(state) = verification.next().await {
                sink(CoreEvent::Verification { state: verification_name(state) });
            }
        });

        let sink = self.sink.clone();
        let mut changes = self.client.subscribe_to_session_changes();
        self.spawn(async move {
            while let Ok(change) = changes.recv().await {
                if let matrix_sdk::SessionChange::UnknownToken(_) = change {
                    warn!("The server no longer knows this session; signing out");
                    forget_session().await;
                    sink(CoreEvent::SignedOut);
                    break;
                }
            }
        });
    }

    /// Reads omnia's settings from the local store, then keeps them live.
    async fn spawn_live_sync(&self) {
        let stores = self.data.all();
        for store in stores.iter() {
            if let Err(e) = store.refresh_boxed(&self.client, &self.sink).await {
                warn!("Couldn't read {}: {e:#}", store.event_type());
            }
        }
        let (client, sink, data) = (self.client.clone(), self.sink.clone(), self.data.clone());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let themes_moved = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let after_poll = move || {
            let (client, sink, data, done, themes_moved) = (client.clone(), sink.clone(), data.clone(), done.clone(), themes_moved.clone());
            async move {
                if !done.load(Ordering::Relaxed) {
                    match note_to_self::ensure(&client, &sink, &data).await {
                        Ok(finished) => done.store(finished, Ordering::Relaxed),
                        Err(e) => warn!("Couldn't make the note to self: {e:#}"),
                    }
                }
                if !themes_moved.load(Ordering::Relaxed) {
                    match themes::move_to_account(&client, &sink, &data).await {
                        Ok(finished) => themes_moved.store(finished, Ordering::Relaxed),
                        Err(e) => warn!("Couldn't sync the imported themes: {e:#}"),
                    }
                }
            }
        };
        self.spawn(account_data::run_live_sync(self.client.clone(), self.sink.clone(), self.data.live(), after_poll));
        self.spawn(appearance::run_sync(
            self.data.appearance.clone(),
            self.data.appearance_changed.clone(),
            self.client.clone(),
            self.sink.clone(),
        ));
    }

    /// Changes the colours and chat style, on this computer and the account.
    pub async fn set_appearance(&self, settings: crate::omnia::appearance::Appearance) -> Result<()> {
        appearance::set(&self.data.appearance, &self.client, &self.sink, settings).await
    }

    /// The signed-in user's name and picture.
    pub async fn my_profile(&self) -> Result<profile::MyProfile> {
        profile::get(&self.client).await
    }

    /// Makes the picture (a PNG, JPEG, GIF or WebP file) the user's own and returns its `mxc://` URL.
    pub async fn set_my_avatar(&self, bytes: Vec<u8>) -> Result<String> {
        profile::set_avatar(&self.client, bytes).await
    }

    async fn spawn_notifications(&self) {
        notifications::register(&self.client, self.sink.clone(), self.data.clone(), self.notifier.clone(), self.kept.clone()).await;
        notifications::register_reactions(&self.client, self.sink.clone(), self.data.clone(), self.notifier.clone()).await;
        self.spawn(notifications::run_read_check(self.client.clone(), self.sink.clone(), self.data.clone(), self.notifier.clone()));
        self.spawn(notifications::run_reminders(self.sink.clone(), self.data.clone()));
        self.spawn(relay::run(
            self.client.clone(),
            self.sink.clone(),
            self.relay.clone(),
            self.latest_rows.clone(),
            self.data.clone(),
        ));
    }

    /// Whether copied text/media is shared with the user's other devices, and whether their calls show here: this
    /// computer's settings, told at sign-in and when they change.
    pub fn set_relay(&self, settings: relay::RelaySettings) {
        self.relay.apply(settings);
    }

    /// Sends text copied on this computer to the user's other devices (when Clipboard sync & Send are on). Returns
    /// whether it was sent.
    pub async fn send_clipboard(&self, text: &str) -> Result<bool> {
        self.relay.send_clipboard(&self.client, text).await
    }

    /// Sends an image copied on this computer to the user's other devices (when Clipboard sync, Send, and Images are on).
    pub async fn send_clipboard_image(&self, bytes: Vec<u8>, mime: &str, name: &str) -> Result<bool> {
        self.relay.send_clipboard_binary(&self.client, true, bytes, mime, name, None).await
    }

    /// Sends a file (or zipped multi-file/folder bundle) copied on this computer to the user's other devices.
    pub async fn send_clipboard_file(&self, bytes: Vec<u8>, mime: &str, name: &str, file_count: Option<usize>) -> Result<bool> {
        self.relay.send_clipboard_binary(&self.client, false, bytes, mime, name, file_count).await
    }

    /// Text from another device is being copied here: the clipboard watcher mustn't send it back.
    pub fn clipboard_received(&self, text: &str) {
        self.relay.text_received(text);
    }

    /// Image or file hash from another device is being copied here: the clipboard watcher mustn't send it back.
    pub fn clipboard_received_hash(&self, sha256: &str) {
        self.relay.hash_received(sha256);
    }

    /// Whether the window is in front (focused, not minimised or in the tray): the open chat doesn't notify then.
    pub fn set_window_in_front(&self, in_front: bool) {
        self.notifier.set_in_front(in_front);
    }

    /// Sends `body` to `room_id` from a toast's quick reply, then marks the chat read (like Element's quick reply).
    pub async fn quick_reply(&self, room_id: &str, body: &str) -> Result<()> {
        let body = body.trim();
        if body.is_empty() {
            return Ok(());
        }
        let room = self.room(room_id)?;
        let content = composer::text_content(body, &Default::default(), false);
        room.send_queue().send(content.with_relation(None).into()).await.context("sending")?;
        self.mark_chat_read(room_id).await
    }

    /// Marks the chat `room_id` is in read: every room of a merged chat (a toast's "Mark as read").
    pub async fn mark_chat_read(&self, room_id: &str) -> Result<()> {
        let rooms = notifications::with_rules(&self.data, |rules| rules.chat_rooms(room_id));
        self.set_read(&rooms, true).await?;
        let main = rooms.first().cloned().unwrap_or_else(|| room_id.to_owned());
        self.notifier.clear(&self.sink, &main);
        Ok(())
    }

    async fn spawn_room_list(&self) -> Result<()> {
        let rooms = self.sync.room_list_service().all_rooms().await?;
        let sink = self.sink.clone();
        let data = self.data.clone();
        let selection = self.selection.clone();
        let resend = self.resend_list.clone();
        let latest_rows = self.latest_rows.clone();
        let message_times = self.message_times.clone();
        self.spawn(message_times.clone().run_lookups(self.client.clone(), self.data.clone()));
        self.spawn(message_times.clone().run_saves());
        let gone_rooms = self.gone_rooms.clone();
        self.spawn(gone_rooms.clone().run(self.client.clone(), self.data.list_changed.clone()));
        self.spawn(self.data.sent_in.clone().run_lookups(self.client.clone(), self.data.list_changed.clone()));
        let translation = self.translation.clone();
        let snoozes = Arc::new(snooze::Snoozes::default());
        let client = self.client.clone();
        self.spawn(snooze::run_ticks(self.data.clone()));
        let mut rebuild = self.rebuild_rows_rx.lock().unwrap_or_else(|e| e.into_inner()).take().expect("the room list starts once");
        // Push rule changes (here or on another device) don't reach the SDK's room list: Element X rebuilds its rows
        // on them too.
        let notification_settings = self.client.notification_settings().await;
        let mut push_rules = notification_settings.subscribe_to_changes();
        self.spawn(async move {
            let mut loading = rooms.loading_state();
            let (stream, controller) = rooms.entries_with_dynamic_adapters(ALL_ROOMS);
            controller.set_filter(Box::new(new_filter_all(vec![
                Box::new(new_filter_non_left()),
                Box::new(new_filter_not(Box::new(new_filter_space()))),
            ])));
            futures_util::pin_mut!(stream);
            let send_loading = |state: RoomListLoadingState| {
                let (loaded, total) = match state {
                    RoomListLoadingState::NotLoaded => (false, None),
                    RoomListLoadingState::Loaded { maximum_number_of_rooms } => (true, maximum_number_of_rooms),
                };
                sink(CoreEvent::RoomListLoading { loaded, total });
            };
            send_loading(loading.get());

            // The SDK's rooms in its order, each one's row (rebuilt only when the SDK updates that room), and the
            // list last sent to the UI.
            let mut sdk_rooms: Vec<Room> = Vec::new();
            let mut rows: HashMap<OwnedRoomId, ChatRow> = HashMap::new();
            let mut shown = chat_list_shown::ChatListShown::default();
            // What was last logged about repeated rooms and hidden folders, so each is logged when it changes.
            let mut last_repeated: Vec<String> = Vec::new();
            let mut last_hidden_report = String::new();
            let mut next_arrange: Option<tokio::time::Instant> = None;
            let mut last_arrange = tokio::time::Instant::now() - ARRANGE_SPACING;
            let schedule = |next: &mut Option<tokio::time::Instant>, last: tokio::time::Instant| {
                next.get_or_insert_with(|| (last + ARRANGE_SPACING).max(tokio::time::Instant::now()));
            };
            loop {
                tokio::select! {
                    Some(diffs) = stream.next() => {
                        for diff in diffs {
                            let diff = ListDiff::from_vector_diff(diff, |item| item.into_inner());
                            for room in diff.values() {
                                rows.insert(room.room_id().to_owned(), room_list::chat_row(room).await);
                            }
                            diff.apply(&mut sdk_rooms);
                        }
                        schedule(&mut next_arrange, last_arrange);
                    }
                    () = data.list_changed.notified() => schedule(&mut next_arrange, last_arrange),
                    Some(ids) = rebuild.recv() => {
                        for room in sdk_rooms.iter().filter(|r| ids.iter().any(|id| id == r.room_id())) {
                            rows.insert(room.room_id().to_owned(), room_list::chat_row(room).await);
                        }
                        schedule(&mut next_arrange, last_arrange);
                    }
                    changed = push_rules.recv() => {
                        if matches!(changed, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                            continue;
                        }
                        for room in &sdk_rooms {
                            refresh_notification_mode(&notification_settings, room).await;
                            rows.insert(room.room_id().to_owned(), room_list::chat_row(room).await);
                        }
                        schedule(&mut next_arrange, last_arrange);
                    }
                    Some(state) = loading.next() => send_loading(state),
                    () = async { tokio::time::sleep_until(next_arrange.unwrap()).await }, if next_arrange.is_some() => {
                        next_arrange = None;
                        last_arrange = tokio::time::Instant::now();
                        // Rooms the SDK no longer lists: a set, so this is linear in the rooms, not quadratic.
                        let listed: HashSet<&matrix_sdk::ruma::RoomId> = sdk_rooms.iter().map(|r| r.room_id()).collect();
                        rows.retain(|id, _| listed.contains(&**id));
                        let (base, repeated) = arrange::without_repeated_rooms(
                            sdk_rooms.iter().filter_map(|r| rows.get(r.room_id()).cloned()).collect(),
                        );
                        if repeated != last_repeated {
                            if !repeated.is_empty() {
                                // Element X reports these too (element-x-android#5031); each room is shown once.
                                warn!("The SDK's room list has {} room(s) more than once: {repeated:?}", repeated.len());
                            }
                            last_repeated = repeated;
                        }
                        let report = crate::omnia::hidden::hidden_folder_report(
                            &data.hidden.get(),
                            &data.folders.raw(),
                            &base.iter().map(|r| r.room_id.as_str()).collect(),
                        );
                        if report != last_hidden_report {
                            if !report.is_empty() {
                                info!("Hidden folders: {report}");
                            }
                            last_hidden_report = report;
                        }
                        gone_rooms.ask_about(&base, &data.rooms.get(), data.rooms.is_loaded());
                        let mut base = gone_rooms.without_gone(base);
                        message_times.fill_in(&mut base, &data);
                        data.sent_in.ask_about(&base);
                        *latest_rows.lock().unwrap_or_else(|e| e.into_inner()) = Arc::from(base.clone());
                        let current = selection.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        if resend.swap(false, Ordering::Relaxed) {
                            shown.resend();
                        }
                        let mut arranged = arrange_now(&data, base, &current);
                        snoozes.act(&std::mem::take(&mut arranged.snooze_actions), &client, &sink, &data);
                        translation.translate_previews(&mut arranged, &data.list_changed);
                        if let Some(event) = shown.update(arranged) {
                            sink(event);
                        }
                    }
                    else => break,
                }
            }
        });
        Ok(())
    }

    /// Shows a view of the chat list, filtered to a network and by the filter chips, and/or inside a folder.
    pub fn set_selection(&self, view: View, network: Option<&str>, filters: Vec<ListFilter>, open_folder: Option<String>) {
        let network = network.and_then(Network::from_bridge);
        *self.selection.lock().unwrap_or_else(|e| e.into_inner()) = Selection { view, network, filters, open_folder };
        self.data.list_changed.notify_one();
    }

    /// Watches who is typing in these rooms (the chat list's visible rows), and no others.
    pub fn watch_typing(&self, rooms: &[String]) {
        self.list_typing.watch(&self.client, &self.sink, rooms);
    }

    /// Changes omnia's synced settings (archive, hide, folders, merged chats, names, reminders, ...).
    pub async fn change_settings(&self, change: SettingsChange) -> Result<()> {
        let mutes = change.room_mutes(&self.data.folders.get());
        // A hidden chat isn't kept warm.
        match &change {
            SettingsChange::Hide { rooms, hidden: true } => self.forget_warm(rooms),
            SettingsChange::HideFolder { hidden: true, .. } => self.warm.lock().unwrap_or_else(|e| e.into_inner()).clear(),
            _ => {}
        }
        self.data.apply(&self.client, &self.sink, change).await?;
        // Best effort, like the phone: the folder change is made even if a room's push rule can't be.
        if let Some((rooms, muted)) = mutes {
            for room in rooms {
                if let Err(e) = self.set_muted(std::slice::from_ref(&room), muted).await {
                    warn!("Couldn't change notifications for {room}: {e:#}");
                }
            }
        }
        Ok(())
    }

    /// Pins (Matrix's favourite tag) or unpins a chat: every room of a merged chat.
    pub async fn set_pinned(&self, rooms: &[String], pinned: bool) -> Result<()> {
        for id in rooms {
            self.room(id)?.set_is_favourite(pinned, None).await.context("pinning the chat")?;
        }
        Ok(())
    }

    /// Moves a chat to or out of low priority: every room of a merged chat.
    pub async fn set_low_priority(&self, rooms: &[String], low_priority: bool) -> Result<()> {
        for id in rooms {
            self.room(id)?.set_is_low_priority(low_priority, None).await.context("changing the chat's priority")?;
        }
        Ok(())
    }

    /// What `room`'s chat can be merged with (the merge picker), matching `query`.
    pub fn merge_candidates(&self, room: &str, query: &str) -> arrange::MergeCandidates {
        let rows = self.latest_rows().to_vec();
        with_settings(&self.data, |settings| arrange::merge_candidates(rows, settings, room, query))
    }

    /// "Find chats to merge": the groups of chats that look like one person, without those in `skipped` (the groups
    /// the user said aren't the same, kept by the UI on this computer).
    pub fn merge_review(&self, skipped: &[String]) -> Vec<crate::omnia::merge_review::MergeGroup> {
        let rows = self.latest_rows().to_vec();
        let skipped: std::collections::HashSet<String> = skipped.iter().cloned().collect();
        with_settings(&self.data, |settings| arrange::merge_review(rows, settings, &skipped))
    }

    /// Every chat that isn't hidden or an invite, newest first, for pickers.
    /// The chats whose name (omnia's too) has `query` in it, newest first; hidden chats aren't found.
    pub fn search_chats(&self, query: &str) -> Vec<ChatRow> {
        let rows = self.latest_rows();
        with_settings(&self.data, |settings| arrange::search_chats(&rows, settings, query))
    }

    /// The person whose chats include `room`, for the chat header's network tabs (None if it isn't a person's chat).
    pub fn person_of(&self, room: &str) -> Option<crate::omnia::people::Person> {
        let rows = self.latest_rows().to_vec();
        with_settings(&self.data, |settings| arrange::person_of(rows, settings, room))
    }

    pub fn every_chat(&self) -> Vec<ChatRow> {
        let rows = self.latest_rows().to_vec();
        with_settings(&self.data, |settings| arrange::every_chat(rows, settings))
    }

    /// The rows as last arranged (a shared pointer: copied out of the lock only by callers that need to own them).
    fn latest_rows(&self) -> Arc<[ChatRow]> {
        self.latest_rows.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Marks a chat read (a read receipt on its newest message in every room, and the unread mark cleared) or unread
    /// (Matrix's unread mark on its main room, like Element).
    pub async fn set_read(&self, rooms: &[String], read: bool) -> Result<()> {
        if !read {
            let main = rooms.first().ok_or_else(|| anyhow!("No chat"))?;
            return self.room(main)?.set_unread_flag(true).await.context("marking the chat unread");
        }
        for id in rooms {
            let room = self.room(id)?;
            if room.is_marked_unread() {
                room.set_unread_flag(false).await.context("marking the chat read")?;
            }
            if room.num_unread_notifications() > 0 || room.num_unread_messages() > 0 {
                let timeline = room.timeline().await.context("marking the chat read")?;
                timeline.mark_as_read(ReceiptType::Read).await.context("marking the chat read")?;
            }
        }
        Ok(())
    }

    /// Mutes a chat (every room of a merged chat), or gives it back the default notifications.
    pub async fn set_muted(&self, rooms: &[String], muted: bool) -> Result<()> {
        let settings = self.client.notification_settings().await;
        for id in rooms {
            let room = self.room(id)?;
            if muted {
                settings.set_room_notification_mode(room.room_id(), RoomNotificationMode::Mute).await
            } else {
                let encrypted = room.latest_encryption_state().await.map(|s| s.is_encrypted()).unwrap_or(false);
                // A bridged DM is three members (the bridge bot too), but it's still a one-to-one chat.
                let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
                let one_to_one = room_list::is_one_to_one(room.active_members_count(), &heroes);
                settings.unmute_room(room.room_id(), encrypted.into(), one_to_one.into()).await
            }
            .map_err(|e| anyhow!("Couldn't change the chat's notifications: {e}"))?;
            refresh_notification_mode(&settings, &room).await;
        }
        let _ = self.rebuild_rows.send(rooms.iter().filter_map(|id| RoomId::parse(id).ok()).collect());
        Ok(())
    }

    /// Mutes a chat for `duration` (every room of a merged chat), or unmutes it (`None`); a timed mute's end is kept
    /// in account data and ended by [`Self::run_mute_expiry`]. Unmuting also forgets the end. Rooms are done one by
    /// one: the ones that worked are listed (or taken off the list) even when another room failed, which is then the
    /// error (the phone's `OmniaMutedUntil.mute` and `unmute`).
    pub async fn mute_chat(&self, rooms: &[String], duration: Option<MuteDuration>) -> Result<()> {
        let now = account_data::now_ms();
        let muting = duration.is_some();
        let mut done = Vec::new();
        let mut failure = None;
        for room in rooms {
            match self.set_muted(std::slice::from_ref(room), muting).await {
                Ok(()) => done.push(room.clone()),
                Err(e) => {
                    warn!("Couldn't change the notifications of {room}: {e:#}");
                    failure.get_or_insert(e);
                }
            }
        }
        if !done.is_empty() {
            match duration {
                Some(duration) => {
                    self.data.muted_until.update(&self.client, &self.sink, |m| m.mute(&done, duration.until(now))).await?;
                }
                None if done.iter().any(|r| self.data.muted_until.get().rooms.contains_key(r)) => {
                    self.data.muted_until.update(&self.client, &self.sink, |m| m.unmute(&done)).await?;
                }
                None => {}
            }
        }
        match failure {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// Ends the timed mutes that are due: restores each room's default notifications and takes it out of the list.
    /// A mute that can't be ended stays listed. Returns whether one is still due (to try again soon).
    pub async fn expire_due_mutes(&self) -> bool {
        let due = self.data.muted_until.get().due(account_data::now_ms());
        if due.is_empty() {
            return false;
        }
        let mut ended = Vec::new();
        for room in due {
            match self.set_muted(std::slice::from_ref(&room), false).await {
                Ok(()) => ended.push(room),
                Err(e) => warn!("Couldn't end the mute of {room}: {e:#}"),
            }
        }
        if !ended.is_empty()
            && let Err(e) = self.data.muted_until.update(&self.client, &self.sink, |m| m.unmute(&ended)).await
        {
            warn!("Couldn't store the timed mutes: {e:#}");
            return true;
        }
        !self.data.muted_until.get().due(account_data::now_ms()).is_empty()
    }

    /// Ends timed mutes when they're due while omnia runs: on start (once they've been read), whenever the list
    /// changes (each live sync refresh), and by a timer for the next end.
    async fn run_mute_expiry(session: std::sync::Weak<Self>, changed: Arc<tokio::sync::Notify>) {
        loop {
            // Held weakly: the task is one of the session's own.
            let Some(this) = session.upgrade() else { return };
            let mut wait = Duration::from_secs(600);
            if this.data.muted_until.is_loaded() {
                if this.expire_due_mutes().await {
                    wait = Duration::from_secs(60);
                } else if let Some(end) = this.data.muted_until.get().next_end() {
                    wait = wait.min(Duration::from_millis((end - account_data::now_ms()).max(0) as u64 + 500));
                }
            } else {
                wait = Duration::from_secs(5);
            }
            drop(this);
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = changed.notified() => {}
            }
        }
    }

    /// Reports a (Matrix) chat to the server's admins, with a reason.
    pub async fn report_chat(&self, room_id: &str, reason: Option<String>) -> Result<()> {
        let reason = reason.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty()).unwrap_or_default();
        self.room(room_id)?.report_room(reason).await.context("reporting the chat")?;
        Ok(())
    }

    /// Leaves a chat (every room of a merged chat), or declines an invite.
    pub async fn leave(&self, rooms: &[String]) -> Result<()> {
        for id in rooms {
            self.room(id)?.leave().await.context("leaving the chat")?;
        }
        self.forget_warm(rooms);
        Ok(())
    }

    /// Accepts an invite.
    pub async fn join(&self, room_id: &str) -> Result<()> {
        self.room(room_id)?.join().await.context("joining the chat")
    }

    /// A picture's thumbnail (`mxc://` URL) at about `size` pixels square, from the SDK's media cache or the server,
    /// with its MIME type. For chat photos, served to the UI by the `omnia-media` protocol. Falls back to the full
    /// file when the server refuses to thumbnail it (like omnia-android's `CoilMediaFetcher`).
    pub async fn thumbnail(&self, mxc: &str, size: u32) -> Result<(Vec<u8>, &'static str)> {
        let source = MediaSource::Plain(OwnedMxcUri::from(mxc));
        let request = MediaRequestParameters {
            source: source.clone(),
            format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(UInt::from(size), UInt::from(size))),
        };
        let bytes = match self.client.media().get_media_content(&request, true).await {
            Ok(bytes) => bytes,
            Err(thumb_err) if thumbnail_should_fall_back(&thumb_err) => {
                let full = MediaRequestParameters { source, format: MediaFormat::File };
                self.client
                    .media()
                    .get_media_content(&full, true)
                    .await
                    .map_err(|_| thumb_err)
                    .context("downloading the picture")?
            }
            Err(e) => return Err(e).context("downloading the picture"),
        };
        let mime = media::sniff_image(&bytes);
        Ok((bytes, mime))
    }

    /// Uploads a picture to omnia's server (the media repository; nothing is posted in any chat) and returns its
    /// `mxc://` URL, for a chat photo that only omnia shows.
    pub async fn upload_picture(&self, bytes: Vec<u8>) -> Result<String> {
        if bytes.len() > media::MAX_PHOTO_BYTES {
            bail!("That picture is too big (the most is 10 MB)");
        }
        let mime = media::sniff_image(&bytes);
        if !media::is_uploadable_image(mime) {
            bail!("That isn't a picture omnia can use. Pick a PNG, JPEG, GIF or WebP file.");
        }
        let mime: mime::Mime = mime.parse().expect("a valid MIME type");
        let response = self.client.media().upload(&mime, bytes, None).await.context("uploading the picture")?;
        Ok(response.content_uri.to_string())
    }

    /// Sends the whole chat list, every synced setting and the sync and verification states again (the window was
    /// reloaded, or started hidden after the session: the computer starts omnia in the tray).
    pub fn resend_state(&self) {
        (self.sink)(CoreEvent::Sync { state: sync_state_name(&self.sync.state().get()) });
        (self.sink)(CoreEvent::Verification { state: verification_name(self.client.encryption().verification_state().get()) });
        for store in self.data.all().iter() {
            store.emit_current(&self.sink);
        }
        self.data.send_later.emit_current(&self.sink);
        (self.sink)(CoreEvent::Appearance { appearance: appearance::local() });
        self.resend_chat_list();
    }

    /// Sends the whole chat list on the next update: after a window reload, or when the window's list is out of step.
    pub fn resend_chat_list(&self) {
        self.resend_list.store(true, Ordering::Relaxed);
        self.data.list_changed.notify_one();
    }

    /// Verifies this session with the account's recovery key, which also gets the message keys from backup.
    pub async fn recover(&self, recovery_key: &str) -> Result<()> {
        let key = recovery_key.trim();
        if key.is_empty() {
            bail!("Enter your recovery key");
        }
        self.client.encryption().recovery().recover(key).await.map_err(|e| {
            warn!("Recovery failed: {e}");
            anyhow!("That recovery key didn't work. Check it and try again.")
        })?;
        // Remembered on this computer, so signing in here again doesn't ask for it.
        store::save_recovery_key(key).await;
        Ok(())
    }

    /// Signs out on the server and forgets everything stored for this session.
    pub async fn logout(&self) -> Result<()> {
        *self.open.lock().await = None;
        self.close_telegram_comments();
        self.warm.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.close_network_login();
        // First, so the sync watcher can't start the sync again (a restart after an error waits up to 2 min).
        self.tasks.abort_all();
        self.sync.stop().await;
        if let Err(e) = self.client.logout().await {
            warn!("Signing out on the server failed ({e}); forgetting the session anyway");
        }
        forget_session().await;
        // Signing out on purpose forgets the computer's recovery key too (the server forgetting the session doesn't).
        store::clear_recovery_key().await;
        (self.sink)(CoreEvent::SignedOut);
        Ok(())
    }

    fn room(&self, room_id: &str) -> Result<Room> {
        let id = RoomId::parse(room_id).context("bad room id")?;
        self.client.get_room(&id).ok_or_else(|| anyhow!("Unknown chat"))
    }
}

/// Sets the room's cached notification mode (what its row shows) from the push rules; the SDK only does this when
/// a sync brings new push rules, and never clears it after a local unmute.
async fn refresh_notification_mode(settings: &matrix_sdk::notification_settings::NotificationSettings, room: &Room) {
    match settings.get_user_defined_room_notification_mode(room.room_id()).await {
        Some(mode) => room.update_cached_user_defined_notification_mode(mode),
        None => room.clear_user_defined_notification_mode(),
    }
}

fn arrange_now(data: &OmniaData, rooms: Vec<ChatRow>, selection: &Selection) -> arrange::Arranged {
    with_settings(data, |settings| arrange::arrange(rooms, settings, selection))
}

/// Runs `f` with a snapshot of the settings the chat list depends on.
fn with_settings<T>(data: &OmniaData, f: impl FnOnce(arrange::Settings<'_>) -> T) -> T {
    let (archived, hidden, folders, merged) = (data.archived.get(), data.hidden.get(), data.folders.get(), data.merged.get());
    let (overrides, reminders, room_map) = (data.overrides.get(), data.reminders.get(), data.rooms.get());
    let contacts = data.contacts.get();
    let send_later = data.send_later.soonest_by_room();
    let linked_groups = data.linked_pairs.groups();
    let sent_in = data.sent_in.sent_rooms();
    let settings = arrange::Settings {
        archived: &archived,
        hidden: &hidden,
        folders: &folders,
        merged: &merged,
        overrides: &overrides,
        reminders: &reminders,
        rooms: &room_map,
        send_later: &send_later,
        linked_groups: &linked_groups,
        sent_in: &sent_in,
        now: account_data::now_ms(),
        contacts: &contacts,
    };
    f(settings)
}

async fn forget_session() {
    store::clear().await;
    let _ = tokio::fs::remove_dir_all(store::sdk_store_dir()).await;
    // The streamed videos' caches (in memory and on disk) are process-wide, not the session's.
    stream::clear_caches().await;
}

const SYNC_RETRY_FIRST: std::time::Duration = std::time::Duration::from_secs(5);
const SYNC_RETRY_MAX: std::time::Duration = std::time::Duration::from_secs(120);
/// How often the wake-up check samples clocks, how far wall clock may jump ahead of monotonic uptime (macOS/Linux
/// sleep), and how far a timer may run late (Windows sleep / macOS App Nap) before restarting sync.
const WAKE_CHECK: std::time::Duration = std::time::Duration::from_secs(5);
const WAKE_DRIFT: std::time::Duration = std::time::Duration::from_secs(5);
const WAKE_SLACK: std::time::Duration = std::time::Duration::from_secs(10);

fn did_wake_from_sleep(wall_elapsed: Duration, mono_elapsed: Duration) -> bool {
    wall_elapsed.saturating_sub(mono_elapsed) > WAKE_DRIFT || wall_elapsed > WAKE_CHECK + WAKE_SLACK
}

fn sync_state_name(state: &sync_service::State) -> &'static str {
    match state {
        sync_service::State::Idle => "idle",
        sync_service::State::Running => "running",
        sync_service::State::Terminated => "terminated",
        sync_service::State::Error(_) => "error",
        sync_service::State::Offline => "offline",
    }
}

fn verification_name(state: VerificationState) -> &'static str {
    match state {
        VerificationState::Unknown => "unknown",
        VerificationState::Verified => "verified",
        VerificationState::Unverified => "unverified",
    }
}

/// Whether a failed thumbnail download should fall back to downloading the full file: skip transport failures (offline)
/// and permanent access/missing errors that will fail identically on `/download`.
pub(super) fn thumbnail_should_fall_back(e: &matrix_sdk::Error) -> bool {
    use matrix_sdk::ruma::api::error::ErrorKind;
    if matches!(e, matrix_sdk::Error::Http(err) if matches!(err.as_ref(), matrix_sdk::HttpError::Reqwest(_))) {
        return false;
    }
    !matches!(
        e.client_api_error_kind(),
        Some(ErrorKind::Forbidden | ErrorKind::NotFound | ErrorKind::UnknownToken { .. } | ErrorKind::LimitExceeded(_))
    )
}

fn login_error(e: &matrix_sdk::Error) -> String {
    use matrix_sdk::ruma::api::error::ErrorKind;
    match e.client_api_error_kind() {
        Some(ErrorKind::Forbidden) => "Wrong user name or password".to_owned(),
        Some(ErrorKind::UserDeactivated) => "This account has been deactivated".to_owned(),
        Some(ErrorKind::LimitExceeded(_)) => "Too many tries; wait a minute and try again".to_owned(),
        _ if e.to_string().contains("error sending request") => {
            "Can't reach omnia's server. Is Tailscale connected?".to_owned()
        }
        _ => format!("Couldn't sign in: {e}"),
    }
}

#[cfg(test)]
mod wake_tests {
    use super::*;

    #[test]
    fn detects_short_sleep_when_wall_clock_advances_past_monotonic() {
        // Normal 5s tick: no wake.
        assert!(!did_wake_from_sleep(Duration::from_secs(5), Duration::from_secs(5)));
        // Minor NTP/scheduling jitter (< 5s): no wake.
        assert!(!did_wake_from_sleep(Duration::from_secs(8), Duration::from_secs(5)));
        // Short 8s macOS/Linux sleep (monotonic paused during suspend): wakes!
        assert!(did_wake_from_sleep(Duration::from_secs(13), Duration::from_secs(5)));
        // Windows sleep / macOS App Nap timer throttle (both clocks advanced > 15s): wakes!
        assert!(did_wake_from_sleep(Duration::from_secs(20), Duration::from_secs(20)));
    }
}
