//! The device relay's calls to the server and the to-device event that announces an item (see
//! [`crate::omnia::relay`]). Whether copied text is sent and whether calls and copied text from other devices are shown
//! are this computer's settings; the shell tells the core with [`Relay::set_clipboard`] and [`Relay::set_calls`].

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use anyhow::{Context as _, Result, bail};
use matrix_sdk::{
    Client,
    ruma::{events::AnyToDeviceEvent, serde::Raw},
};
use serde::Deserialize;
use serde_json::{Value, json};
use tracing::{debug, warn};

use crate::events::{CoreEvent, Sink};
use crate::matrix::omnia_data::OmniaData;
use crate::omnia::arrange::ChatRow;
use crate::omnia::relay::{self, Announcement, CallAction, CallTracker, ClipboardEcho, Item};
use crate::server::{ServerApi, read_json, segment};

/// Per-device clipboard and call relay settings passed from the shell into the core.
#[derive(Clone, Copy, Debug)]
pub struct RelaySettings {
    pub clipboard_send: bool,
    pub clipboard_receive: bool,
    pub clipboard_images: bool,
    pub clipboard_files: bool,
    pub clipboard_max_bytes: usize,
    pub calls: bool,
}

impl Default for RelaySettings {
    fn default() -> Self {
        Self {
            clipboard_send: false,
            clipboard_receive: false,
            clipboard_images: true,
            clipboard_files: true,
            clipboard_max_bytes: relay::MAX_CLIPBOARD_BLOB_BYTES,
            calls: false,
        }
    }
}

/// What this computer does with the relay.
pub struct Relay {
    /// Copied text/media goes to the user's other devices (off by default).
    clipboard_send: AtomicBool,
    /// Clipboard text/media from the user's other devices is received here (off by default).
    clipboard_receive: AtomicBool,
    /// Images are synced alongside text (on by default).
    clipboard_images: AtomicBool,
    /// Files (and zipped folders/multi-file bundles) are synced alongside text (on by default).
    clipboard_files: AtomicBool,
    /// Per-device max binary blob size in bytes (clamped to `[1 MiB, 20 MiB]`).
    clipboard_max_bytes: AtomicUsize,
    /// Other devices' calls show here.
    calls: AtomicBool,
    echo: ClipboardEcho,
    tracker: CallTracker,
}

impl Default for Relay {
    fn default() -> Self {
        Self {
            clipboard_send: AtomicBool::new(false),
            clipboard_receive: AtomicBool::new(false),
            clipboard_images: AtomicBool::new(true),
            clipboard_files: AtomicBool::new(true),
            clipboard_max_bytes: AtomicUsize::new(relay::MAX_CLIPBOARD_BLOB_BYTES),
            calls: AtomicBool::new(false),
            echo: ClipboardEcho::default(),
            tracker: CallTracker::default(),
        }
    }
}

impl Relay {
    pub fn apply(&self, settings: RelaySettings) {
        self.clipboard_send.store(settings.clipboard_send, Ordering::Relaxed);
        self.clipboard_receive.store(settings.clipboard_receive, Ordering::Relaxed);
        self.clipboard_images.store(settings.clipboard_images, Ordering::Relaxed);
        self.clipboard_files.store(settings.clipboard_files, Ordering::Relaxed);
        let limit = settings.clipboard_max_bytes.clamp(64 * 1024, relay::MAX_CLIPBOARD_BLOB_BYTES);
        self.clipboard_max_bytes.store(limit, Ordering::Relaxed);
        self.calls.store(settings.calls, Ordering::Relaxed);
    }

    pub fn clipboard_send(&self) -> bool {
        self.clipboard_send.load(Ordering::Relaxed)
    }

    pub fn clipboard_receive(&self) -> bool {
        self.clipboard_receive.load(Ordering::Relaxed)
    }

    pub fn clipboard_images(&self) -> bool {
        self.clipboard_images.load(Ordering::Relaxed)
    }

    pub fn clipboard_files(&self) -> bool {
        self.clipboard_files.load(Ordering::Relaxed)
    }

    pub fn clipboard_max_bytes(&self) -> usize {
        self.clipboard_max_bytes.load(Ordering::Relaxed)
    }

    /// Text received from another device is about to be put on the clipboard: the watcher mustn't send it back.
    pub fn text_received(&self, text: &str) {
        self.echo.mark_received(text);
    }

    /// Image or file hash received from another device is about to be put on the clipboard: suppress echo.
    pub fn hash_received(&self, sha256: &str) {
        self.echo.mark_received_hash(sha256);
    }

    /// Sends `text`, copied on this computer, to the user's other devices. `false`: left alone (off, blank, too long or
    /// just received from another device).
    pub async fn send_clipboard(&self, client: &Client, text: &str) -> Result<bool> {
        if !self.clipboard_send() || !self.echo.should_send(text) {
            return Ok(false);
        }
        let data = json!({"text": text, relay::KEY_DEVICE_NAME: computer_name()});
        send(client, relay::KIND_CLIPBOARD, data).await?;
        self.echo.mark_sent(text);
        Ok(true)
    }

    /// Uploads and sends an image (`is_image = true`) or file (`is_image = false`) copied on this computer.
    pub async fn send_clipboard_binary(
        &self,
        client: &Client,
        is_image: bool,
        bytes: Vec<u8>,
        mime: &str,
        name: &str,
        file_count: Option<usize>,
    ) -> Result<bool> {
        let media_allowed = if is_image { self.clipboard_images() } else { self.clipboard_files() };
        if !self.clipboard_send() || !media_allowed {
            return Ok(false);
        }
        let max_bytes = self.clipboard_max_bytes();
        let sha256 = relay::sha256_hex(&bytes);
        if !self.echo.should_send_hash_within(bytes.len(), &sha256, max_bytes) {
            return Ok(false);
        }
        let uploaded = upload_blob(client, bytes, mime, max_bytes).await?;
        let content_type = if is_image { relay::CLIPBOARD_TYPE_IMAGE } else { relay::CLIPBOARD_TYPE_FILE };
        let effective_hash = if uploaded.sha256.is_empty() { sha256 } else { uploaded.sha256 };
        let mut data = json!({
            "content_type": content_type,
            "blob_id": uploaded.blob_id,
            "mime": uploaded.mime,
            "name": relay::sanitize_file_name(Some(name), &uploaded.mime),
            "size": uploaded.size,
            "sha256": effective_hash,
            relay::KEY_DEVICE_NAME: computer_name(),
        });
        if let Some(count) = file_count
            && let Some(obj) = data.as_object_mut()
        {
            obj.insert("bundle".to_owned(), json!(true));
            obj.insert("file_count".to_owned(), json!(count));
        }
        send(client, relay::KIND_CLIPBOARD, data).await?;
        self.echo.mark_sent_hash(&effective_hash);
        Ok(true)
    }

    /// Whether an announced item is wanted at all: not fetched when its kind is switched off.
    fn wants(&self, announcement: &Announcement) -> bool {
        match announcement.kind.as_str() {
            relay::KIND_CLIPBOARD => self.clipboard_receive(),
            relay::KIND_CALL => self.calls.load(Ordering::Relaxed),
            _ => false,
        }
    }

    async fn show(
        &self,
        client: &Client,
        item: &Item,
        sink: &Sink,
        latest_rows: &std::sync::Mutex<Arc<[ChatRow]>>,
        data: &OmniaData,
    ) {
        match item.kind.as_str() {
            relay::KIND_CLIPBOARD => {
                if !self.clipboard_receive() {
                    return;
                }
                let max_bytes = self.clipboard_max_bytes();
                if let Some(meta) = relay::clipboard_blob_meta_within(item, max_bytes) {
                    let media_allowed = if meta.is_image { self.clipboard_images() } else { self.clipboard_files() };
                    if !media_allowed || self.echo.is_already_synced_hash(&meta.sha256) {
                        return;
                    }
                    match download_blob(client, &meta.blob_id, max_bytes).await {
                        Ok(bytes) => {
                            let actual_hash = relay::sha256_hex(&bytes);
                            if !meta.sha256.is_empty() && !meta.sha256.eq_ignore_ascii_case(&actual_hash) {
                                warn!("Clipboard blob {} SHA-256 mismatch; ignoring", meta.blob_id);
                                return;
                            }
                            if self.echo.is_already_synced_hash(&actual_hash) {
                                return;
                            }
                            if let Some(offer) = relay::clipboard_media_offer_within(&meta, bytes, max_bytes) {
                                sink(CoreEvent::RelayClipboard { offer });
                            }
                        }
                        Err(e) => warn!("Couldn't fetch clipboard blob {}: {e:#}", meta.blob_id),
                    }
                } else if let Some(offer) = relay::clipboard_offer(item, |text| self.echo.is_already_synced(text)) {
                    sink(CoreEvent::RelayClipboard { offer });
                }
            }
            relay::KIND_CALL => {
                if let Some(mut call) = self.tracker.toast(item) {
                    if call.action == CallAction::Show {
                        let rows = latest_rows.lock().unwrap_or_else(|e| e.into_inner()).clone();
                        let merged = data.merged.get();
                        let overrides = data.overrides.get();
                        let number = item.data.get("number").and_then(Value::as_str);
                        let name = item.data.get("name").and_then(Value::as_str);
                        call.room_id = relay::resolve_call_room(number, name, &rows, &merged, &overrides);
                    }
                    sink(CoreEvent::RelayCall { call });
                }
            }
            _ => {}
        }
    }
}

#[derive(Deserialize)]
struct UploadedBlob {
    blob_id: String,
    size: u64,
    mime: String,
    #[serde(default)]
    sha256: String,
}

async fn upload_blob(client: &Client, bytes: Vec<u8>, mime: &str, max_bytes: usize) -> Result<UploadedBlob> {
    let limit = max_bytes.min(relay::MAX_CLIPBOARD_BLOB_BYTES);
    if bytes.is_empty() || bytes.len() > limit {
        bail!("clipboard item is empty or over the {} limit", relay::format_size(limit));
    }
    let api = ServerApi::new(client)?;
    let content_type = if mime.trim().is_empty() { "application/octet-stream" } else { mime };
    let response = api
        .request(reqwest::Method::POST, &api.url("provision/relay/blob"))
        .header("Content-Type", content_type)
        .body(bytes)
        .send()
        .await
        .context("uploading clipboard media to omnia's server")?;
    read_json(response).await
}

async fn download_blob(client: &Client, blob_id: &str, max_bytes: usize) -> Result<Vec<u8>> {
    let limit = max_bytes.min(relay::MAX_CLIPBOARD_BLOB_BYTES);
    let api = ServerApi::new(client)?;
    let mut response = api
        .request(reqwest::Method::GET, &api.url(&format!("provision/relay/blob/{}", segment(blob_id))))
        .send()
        .await
        .context("downloading clipboard media from omnia's server")?;
    if !response.status().is_success() {
        bail!("the server answered {} downloading clipboard media", response.status());
    }
    if response.content_length().is_some_and(|len| len > limit as u64) {
        bail!("clipboard media exceeds {} limit", relay::format_size(limit));
    }
    let mut bytes = Vec::with_capacity(response.content_length().map_or(0, |n| (n as usize).min(limit)));
    while let Some(chunk) = response.chunk().await.context("reading clipboard media bytes")? {
        if bytes.len().saturating_add(chunk.len()) > limit {
            bail!("clipboard media exceeds {} limit", relay::format_size(limit));
        }
        bytes.extend_from_slice(&chunk);
    }
    if bytes.is_empty() {
        bail!("clipboard media size out of bounds");
    }
    Ok(bytes)
}

/// This computer's name, which other devices show as where the text came from.
pub fn computer_name() -> String {
    ["COMPUTERNAME", "HOSTNAME"]
        .iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.trim().is_empty()))
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty()))
        .unwrap_or_else(|| crate::config::DEVICE_NAME.to_owned())
}

/// `POST provision/relay`: tells the user's other devices about `data` (kind `call` or `clipboard`).
async fn send(client: &Client, kind: &str, data: Value) -> Result<()> {
    let device = client.device_id().map(|d| d.to_string()).unwrap_or_default();
    let api = ServerApi::new(client)?;
    let _: Value = api.post_json("provision/relay", &json!({"kind": kind, "data": data, "device": device})).await.context("sending to your other devices")?;
    Ok(())
}

/// `GET provision/relay/<id>`: the item (it expires after five minutes).
async fn fetch(client: &Client, id: &str) -> Result<Option<Item>> {
    let api = ServerApi::new(client)?;
    let body: Value = api.get_json(&format!("provision/relay/{}", segment(id))).await.context("fetching an item from your other devices")?;
    Ok(Item::parse(id, &body))
}

/// Listens for the server's announcements of items from the user's other devices and shows them (as events for the
/// shell) when this computer's settings want them.
pub async fn run(
    client: Client,
    sink: Sink,
    relay: Arc<Relay>,
    latest_rows: super::LatestRows,
    data: Arc<OmniaData>,
) {
    let Some(own_user) = client.user_id().map(|u| u.to_string()) else { return };
    let own_device = client.device_id().map(|d| d.to_string()).unwrap_or_default();
    let (tx, mut announcements) = tokio::sync::mpsc::unbounded_channel::<Announcement>();
    let handle = client.add_event_handler(move |event: Raw<AnyToDeviceEvent>| {
        let announcement = event.deserialize_as_unchecked::<Value>().ok().and_then(|e| relay::announcement_in(&e, &own_user));
        let tx = tx.clone();
        async move {
            if let Some(announcement) = announcement {
                let _ = tx.send(announcement);
            }
        }
    });
    let _guard = client.event_handler_drop_guard(handle);
    while let Some(announcement) = announcements.recv().await {
        // The sender's own device is told too.
        if announcement.device == own_device || !relay.wants(&announcement) {
            continue;
        }
        let (client, sink, relay, own_device, latest_rows, data) =
            (client.clone(), sink.clone(), relay.clone(), own_device.clone(), latest_rows.clone(), data.clone());
        tokio::spawn(async move {
            match fetch(&client, &announcement.id).await {
                Ok(Some(item)) if item.device != own_device => relay.show(&client, &item, &sink, &latest_rows, &data).await,
                Ok(_) => debug!("Nothing to show for relay item {}", announcement.id),
                Err(e) => warn!("Couldn't fetch relay item {}: {e:#}", announcement.id),
            }
        });
    }
}
