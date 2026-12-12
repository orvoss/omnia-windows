//! Deleted messages kept and shown (port of omnia-android's `OmniaKeptMessagesStore`, `OmniaKeptMedia` glue and
//! `OmniaServerDeletedMessages`): others' messages the open chat shows are copied to a local store
//! ([`crate::omnia::kept_messages`]), their photos and short videos to a cache folder
//! ([`crate::omnia::kept_media`]), and a message that is deleted is drawn from its copy. A deleted message with no
//! copy is read back from the server (Synapse keeps deleted content and MSC2815 lets an admin read it).

use std::collections::{HashMap, HashSet};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use matrix_sdk::Client;
use matrix_sdk::media::{MediaFormat, MediaRequestParameters};
use matrix_sdk::ruma::events::room::MediaSource;
use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk_ui::timeline::{EventTimelineItem, MsgLikeKind};
use tokio::sync::{Semaphore, watch};
use tracing::{debug, warn};

use super::media::is_media_key;
use super::store;
use crate::omnia::kept_media::{KEPT_MEDIA_FOR_MS, KeptMedia, key_of, now_ms};
use crate::omnia::kept_messages::{self, KeptMessage, KeptStore};
use crate::omnia::network::Network;
use crate::server::ServerApi;

/// A little later than the message is kept, so a chat showing it now downloads its media once, for both.
const MEDIA_FETCH_DELAY: Duration = Duration::from_secs(15);
/// Messages written lately are remembered, so a chat being redrawn doesn't write them again.
const WRITTEN_MAX: usize = 5000;

/// The kept messages and media of this session.
pub struct Kept {
    store: Mutex<KeptStore>,
    media: KeptMedia,
    client: Client,
    /// The hash of the content last written for each event.
    written: Mutex<HashMap<String, u64>>,
    /// Messages whose media was already scheduled for download (event id and content hash), kept apart from `written`:
    /// a message first seen with no media wanted (a hidden chat, a Telegram group) still gets it once its chat opens.
    media_scheduled: Mutex<HashSet<String>>,
    /// Deleted messages already asked for from the server.
    requested: Mutex<HashSet<String>>,
    /// Set when the server refuses (the user isn't an admin there): nothing more is asked.
    unavailable: AtomicBool,
    /// Two server reads at a time.
    asking: Semaphore,
    /// Goes up when a deleted message's content arrives from the server, so the chat draws it.
    changes: watch::Sender<u64>,
}

/// Where kept media lives: the system's cache folder (`$OMNIA_DATA_DIR/cache` when that is set, for tests).
fn media_dir() -> PathBuf {
    match std::env::var_os("OMNIA_DATA_DIR") {
        Some(dir) => PathBuf::from(dir).join("cache").join("kept_media"),
        None => dirs::cache_dir().unwrap_or_else(|| store::data_dir().join("cache")).join("omnia").join("kept_media"),
    }
}

impl Kept {
    pub fn new(client: Client) -> Arc<Self> {
        let path = store::data_dir().join("kept_messages.db");
        let kept_store = KeptStore::open(&path).unwrap_or_else(|e| {
            warn!("Deleted messages won't be kept this time: {e:#}");
            KeptStore::in_memory().expect("an in-memory database")
        });
        let kept = Arc::new(Kept {
            store: Mutex::new(kept_store),
            media: KeptMedia::new(media_dir()),
            client,
            written: Mutex::default(),
            media_scheduled: Mutex::default(),
            requested: Mutex::default(),
            unavailable: AtomicBool::new(false),
            asking: Semaphore::new(2),
            changes: watch::channel(0).0,
        });
        let pruning = kept.clone();
        tokio::task::spawn_blocking(move || {
            let now = now_ms();
            if let Err(e) = pruning.store.lock().unwrap_or_else(|e| e.into_inner()).prune(now) {
                warn!("Could not drop old kept messages: {e:#}");
            }
            pruning.media.prune(now);
        });
        kept
    }

    /// Keeps `message` of `event_id` (replacing an older version, e.g. before an edit). With `fetch_media`, its photo
    /// (or video thumbnail, or short video) is downloaded too, a little later. Called for messages a chat shows and for
    /// notifying ones (`notifications::keep`), like the phone's notification resolver.
    pub fn keep(self: &Arc<Self>, room_id: &str, event_id: &str, sender: &str, sent_at: i64, message: &MessageType, fetch_media: bool) {
        if sent_at < now_ms() - kept_messages::KEPT_MESSAGES_FOR_MS {
            return;
        }
        let Some(content) = kept_messages::encode(message) else { return };
        let hash = {
            let mut hasher = DefaultHasher::new();
            content.hash(&mut hasher);
            hasher.finish()
        };
        let write = {
            let mut written = self.written.lock().unwrap_or_else(|e| e.into_inner());
            if written.len() >= WRITTEN_MAX {
                written.clear();
            }
            written.insert(event_id.to_owned(), hash) != Some(hash)
        };
        if write {
            let copy = KeptMessage { event_id: event_id.to_owned(), room_id: room_id.to_owned(), sender: sender.to_owned(), sent_at, message: message.clone() };
            // Written now, not in the background: a deletion that arrives right after must find the copy.
            if let Err(e) = self.store.lock().unwrap_or_else(|e| e.into_inner()).keep(&copy, now_ms()) {
                // Forgotten, so the next sighting tries again.
                self.written.lock().unwrap_or_else(|e| e.into_inner()).remove(event_id);
                warn!("Could not keep message {event_id}: {e:#}");
            }
        }
        if fetch_media && sent_at >= now_ms() - KEPT_MEDIA_FOR_MS && self.media_first_wanted(event_id, hash) {
            self.fetch_later(message);
        }
    }

    /// Whether this is the first time `event_id`'s content `hash` is asked to have its media fetched.
    fn media_first_wanted(&self, event_id: &str, hash: u64) -> bool {
        let mut scheduled = self.media_scheduled.lock().unwrap_or_else(|e| e.into_inner());
        if scheduled.len() >= WRITTEN_MAX {
            scheduled.clear();
        }
        scheduled.insert(format!("{event_id}:{hash}"))
    }

    /// The kept message for `event_id`, if any.
    pub fn copy_of(&self, event_id: &str) -> Option<KeptMessage> {
        match self.store.lock().unwrap_or_else(|e| e.into_inner()).kept(event_id) {
            Ok(found) => found,
            Err(e) => {
                warn!("Could not read kept message {event_id}: {e:#}");
                None
            }
        }
    }

    /// Changes when a deleted message's content arrives from the server.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// A kept file, decrypted, for the `omnia-media` protocol to serve before it downloads anything.
    pub fn read_media(&self, source: &MediaSource) -> Option<Vec<u8>> {
        self.media.read(source)
    }

    /// Keeps a file the chat has just downloaded (decrypted) if a kept message wants it.
    pub fn save_downloaded(&self, source: &MediaSource, bytes: &[u8]) {
        self.media.save(source, bytes);
    }

    fn fetch_later(self: &Arc<Self>, message: &MessageType) {
        let todo = self.media.want(message);
        if todo.is_empty() {
            return;
        }
        let kept = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(MEDIA_FETCH_DELAY).await;
            for (source, limit) in todo {
                // The chat may have loaded it meanwhile, which kept it (`save_downloaded`).
                if kept.media.has(&source) {
                    continue;
                }
                if let Err(e) = kept.fetch(&source, limit).await {
                    debug!("Could not keep {}: {e:#}", key_of(&source));
                }
            }
        });
    }

    /// Downloads `source`: from omnia's `media` service as the server stores it (encrypted, if it is) when it's on our
    /// server; anything else through the SDK, which decrypts it, so it is encrypted again to keep.
    async fn fetch(&self, source: &MediaSource, limit: u64) -> Result<()> {
        let key = key_of(source);
        let local = self.client.user_id().is_some_and(|u| key.split_once('/').is_some_and(|(server, _)| server == u.server_name().as_str()));
        if !local || !is_media_key(&key) {
            let request = MediaRequestParameters { source: source.clone(), format: MediaFormat::File };
            let bytes = self.client.media().get_media_content(&request, true).await.context("downloading")?;
            self.media.save(source, &bytes);
            return Ok(());
        }
        let api = ServerApi::new(&self.client)?;
        let mut response = api.request(reqwest::Method::GET, &api.url(&format!("media/{key}"))).send().await.context("reaching omnia's server")?;
        if !response.status().is_success() || response.content_length().is_some_and(|n| n > limit) {
            return Ok(());
        }
        let mut stored = Vec::new();
        while let Some(chunk) = response.chunk().await.context("downloading")? {
            stored.extend_from_slice(&chunk);
            if stored.len() as u64 > limit {
                return Ok(());
            }
        }
        let (media, source) = (&self.media, source.clone());
        let part = media.part_of(&media.file_of(&source));
        let written = std::fs::create_dir_all(part.parent().unwrap_or(&part)).and_then(|()| std::fs::write(&part, &stored));
        if let Err(e) = written.and_then(|()| media.finish(&part, &source)) {
            let _ = std::fs::remove_file(&part);
            return Err(e).context("keeping the file");
        }
        Ok(())
    }

    /// Asks the server, in the background, for the deleted `event_id` in `room_id` (once per event), keeping what it
    /// answers. Synapse keeps a deleted message's content and lets a server admin read it (MSC2815), so a message
    /// deleted before this computer saw it can still be shown. Messages in end-to-end encrypted chats come back
    /// encrypted, so for those only the local copies work.
    pub fn request_deleted(self: &Arc<Self>, room_id: &str, event_id: &str) {
        if self.unavailable.load(Ordering::Relaxed) || !self.requested.lock().unwrap_or_else(|e| e.into_inner()).insert(event_id.to_owned()) {
            return;
        }
        let (kept, room_id, event_id) = (self.clone(), room_id.to_owned(), event_id.to_owned());
        tokio::spawn(async move {
            let Ok(_permit) = kept.asking.acquire().await else { return };
            if let Err(e) = kept.read_deleted(&room_id, &event_id).await {
                debug!("Could not read deleted message {event_id} from the server: {e:#}");
            }
        });
    }

    async fn read_deleted(&self, room_id: &str, event_id: &str) -> Result<()> {
        if self.unavailable.load(Ordering::Relaxed) || self.copy_of(event_id).is_some() {
            return Ok(());
        }
        let api = ServerApi::new(&self.client)?;
        let url = api.matrix_url(&format!(
            "client/v3/rooms/{}/event/{}?fi.mau.msc2815.include_unredacted_content=true",
            url_encoded(room_id),
            url_encoded(event_id)
        ));
        let response = api.request(reqwest::Method::GET, &url).send().await.context("reaching the server")?;
        let status = response.status();
        if status == reqwest::StatusCode::FORBIDDEN {
            // Not an admin of this server, or the server doesn't keep them: don't keep asking.
            self.unavailable.store(true, Ordering::Relaxed);
            return Ok(());
        }
        if !status.is_success() {
            return Ok(());
        }
        let event: serde_json::Value = response.json().await.context("reading the event")?;
        if event.get("type").and_then(|t| t.as_str()) != Some("m.room.message") {
            return Ok(());
        }
        let Some(message) = event.get("content").and_then(kept_messages::from_server_content) else { return Ok(()) };
        let sender = event.get("sender").and_then(|s| s.as_str()).unwrap_or_default();
        // Kept from now (not from when it was sent), so an old message read back now isn't dropped at once.
        let copy = KeptMessage { event_id: event_id.to_owned(), room_id: room_id.to_owned(), sender: sender.to_owned(), sent_at: now_ms(), message };
        self.store.lock().unwrap_or_else(|e| e.into_inner()).keep(&copy, now_ms())?;
        self.changes.send_modify(|n| *n += 1);
        Ok(())
    }
}

/// Percent-encodes a path segment (room and event IDs have `!`, `$`, `:` and sometimes `/` and `+`).
fn url_encoded(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// What the open chat's timeline does with [`Kept`]: its room, and whether media is kept here too.
#[derive(Clone)]
pub struct RoomKept {
    kept: Arc<Kept>,
    room_id: String,
    /// The chat is hidden: its messages are kept but its media isn't (the phone's rule).
    hidden: bool,
    /// The chat is a group (not a DM): a Telegram group or channel makes too much media to keep.
    group: bool,
}

impl RoomKept {
    pub fn new(kept: Arc<Kept>, room_id: String, hidden: bool, group: bool) -> Self {
        RoomKept { kept, room_id, hidden, group }
    }

    /// Keeps `event`'s `message` if it's from someone else and sent.
    pub fn see(&self, event: &EventTimelineItem, message: &MessageType) {
        let Some(event_id) = event.event_id() else { return };
        if event.is_own() {
            return;
        }
        let sender = event.sender().as_str();
        let busy_chat = self.group && Network::of_user(sender) == Some(Network::Telegram);
        let sent_at = i64::from(event.timestamp().0);
        self.kept.keep(&self.room_id, event_id.as_str(), sender, sent_at, message, !self.hidden && !busy_chat);
    }

    /// The copy of a deleted `event`; asks the server for one if there is none here.
    pub fn deleted(&self, event: &EventTimelineItem) -> Option<KeptMessage> {
        if !matches!(event.content().as_msglike().map(|m| &m.kind), Some(MsgLikeKind::Redacted)) {
            return None;
        }
        let event_id = event.event_id()?;
        let copy = self.kept.copy_of(event_id.as_str());
        if copy.is_none() {
            self.kept.request_deleted(&self.room_id, event_id.as_str());
        }
        copy
    }

    pub fn changes(&self) -> watch::Receiver<u64> {
        self.kept.changes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_encoded_for_a_path() {
        assert_eq!(url_encoded("!abc:example.org"), "%21abc%3Aexample.org");
        assert_eq!(url_encoded("$a/b+c"), "%24a%2Fb%2Bc");
        assert_eq!(url_encoded("plain-id_1.~"), "plain-id_1.~");
    }
}
