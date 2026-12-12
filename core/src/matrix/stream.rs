//! Videos played while they download: a port of omnia-android's `OmniaMediaStreaming`, `OmniaStreamingDataSource` and
//! `OmniaVideoCache`.
//!
//! Synapse ignores `Range` requests, so a video would otherwise have to arrive whole before it plays or can be
//! skipped through. omnia's server (`media` service) serves parts of the media it stores at
//! `<homeserver>/_omnia/media/<server>/<media id>`; this asks it only for the parts the `<video>` wants (the app's
//! `omnia-stream` protocol passes the element's `Range` requests to [`Omnia::stream`]). Encrypted media is served as
//! stored and decrypted here, which AES-CTR can do from any 16-byte block. The parts fetched are kept in an on-disk
//! cache, still encrypted, so watching again or going back doesn't fetch them again; the least recently used go once
//! it passes [`CACHE_MAX_BYTES`].
//!
//! A file that isn't on omnia's server is a 404 there ([`Streamed::NotStreamable`]): the caller downloads it whole
//! the usual way (`Omnia::media`).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::ruma::events::room::{EncryptedFileInfo, MediaSource};
use reqwest::StatusCode;
use tokio::sync::Notify;
use tracing::{debug, warn};

use super::Omnia;
use super::media::is_media_key;
use crate::server::ServerApi;

/// The video cache's size limit, like the phone's.
pub const CACHE_MAX_BYTES: u64 = 300 * 1024 * 1024;
/// Parts are fetched and kept in blocks of this many bytes (512 KiB: aligns 1:1 with Telegram's 512 KiB `MEDIA_PART`
/// and keeps cold-start TTFB 8× smaller than waiting for 4 MiB).
pub const CHUNK: u64 = 512 * 1024;
/// First cold response for an open-ended `bytes=0-` request: returns the first block immediately instead of stalling
/// on a second multi-megabyte request before `<video>` can parse the MP4 header.
const INITIAL_ANSWER_MAX: u64 = CHUNK;
/// The most one warm answer carries; the player asks again for the rest as it plays.
pub const ANSWER_MAX: u64 = 4 * CHUNK;
/// How many blocks ahead to prefetch in the background after serving a range.
const PREFETCH_CHUNKS: u64 = 4;
/// Hot chunks kept in RAM (64 × 512 KiB = 32 MiB) so playback and scrubbing skip disk reads entirely.
const MEM_CACHE_MAX_CHUNKS: usize = 64;
/// Disk cache trimming runs at most this often instead of `stat()`ing hundreds of files on every range request.
const TRIM_COOLDOWN_SECS: u64 = 30;
/// What `<video>` is told for media nothing says the type of.
const DEFAULT_MIME: &str = "video/mp4";

/// What [`Omnia::stream`] found.
#[derive(Debug)]
pub enum Streamed {
    /// Bytes `start..start + bytes.len()` of a file of `total` bytes, decrypted.
    Part { bytes: Vec<u8>, start: u64, total: u64, mime: String },
    /// The range starts past the end of the file.
    Unsatisfiable { total: u64 },
    /// The server doesn't have the file (or doesn't do ranges): download it whole instead.
    NotStreamable,
}

impl Omnia {
    /// The part of a message's file (`key` from its [`super::media::MediaRef`]) a `Range` header asks for, or the
    /// start of the file when there's none.
    pub async fn stream(&self, key: &str, range: Option<&str>) -> Result<Streamed> {
        if !is_media_key(key) || not_streamable().lock().unwrap_or_else(|e| e.into_inner()).contains(key) {
            return Ok(Streamed::NotStreamable);
        }
        let (source, registered_mime) = self.media.source(key);
        let Some(target) = StreamTarget::of(&source) else { return Ok(Streamed::NotStreamable) };
        let api = self.server_api()?;
        let cache = video_cache();
        let wanted = match range {
            Some(header) => parse_range(header).ok_or_else(|| anyhow!("can't read the range {header:?}"))?,
            None => Wanted::From { start: 0, end: None },
        };

        let mut cold_start = false;
        let info = if let Some(info) = mem_cache().get_info(key) {
            info
        } else if let Some(info) = blocking(move |key| cache.info(&key), key).await {
            mem_cache().put_info(key, info.clone());
            info
        } else {
            cold_start = true;
            match fetch(&api, &target, key, 0, CHUNK - 1).await? {
                None => {
                    not_streamable().lock().unwrap_or_else(|e| e.into_inner()).insert(key.to_owned());
                    return Ok(Streamed::NotStreamable);
                }
                Some(first) => {
                    let info = Info { total: first.total, mime: first.mime.clone() };
                    let arc = Arc::new(first.bytes);
                    mem_cache().put_info(key, info.clone());
                    mem_cache().put_chunk(key, 0, arc.clone());
                    store_in_background(cache, key.to_owned(), 0, arc, info.clone());
                    info
                }
            }
        };

        // On a cold open-ended `bytes=0-`, return the first 512 KiB immediately while prefetching ahead + tail (`moov`)
        // in the background so `<video>` starts playing without stalling on a second multi-megabyte request.
        let answer_cap = match wanted {
            Wanted::From { start: 0, end: None } if cold_start || !mem_cache().has_chunk(key, 1) => INITIAL_ANSWER_MAX,
            _ => ANSWER_MAX,
        };
        let Some(Range { start, end }) = resolve(wanted, info.total, answer_cap) else {
            return Ok(Streamed::Unsatisfiable { total: info.total });
        };

        let blocks = start / CHUNK..(end - 1) / CHUNK + 1;
        let Some(chunks) = load_blocks(&api, &target, cache, key, &info, blocks.clone()).await? else {
            return Ok(Streamed::NotStreamable);
        };

        let mut bytes = Vec::with_capacity((end - start) as usize);
        for (offset, chunk) in chunks.into_iter().enumerate() {
            let index = blocks.start + offset as u64;
            let from = start.saturating_sub(index * CHUNK) as usize;
            let to = ((end - index * CHUNK) as usize).min(chunk.len());
            bytes.extend_from_slice(&chunk[from..to]);
        }
        if let Some(encryption) = &target.encryption {
            decrypt_at(&encryption.key, &encryption.iv, start, &mut bytes);
        }
        let mime = registered_mime.or_else(|| Some(info.mime.clone()).filter(|m| m != "application/octet-stream")).unwrap_or_else(|| DEFAULT_MIME.to_owned());

        // Proactively warm the next chunks (and the tail chunk on cold start for MP4 moov-at-end atoms) in the background.
        let total = info.total;
        let total_chunks = total.div_ceil(CHUNK);
        let next_start = blocks.end;
        let next_end = (next_start + PREFETCH_CHUNKS).min(total_chunks);
        if next_start < next_end {
            spawn_prefetch(api.clone(), target.clone(), cache, key.to_owned(), info.clone(), next_start..next_end);
        }
        if cold_start && total_chunks > next_end {
            let tail = total_chunks - 1;
            spawn_prefetch(api, target, cache, key.to_owned(), info, tail..tail + 1);
        }

        cache.trim_if_due();
        Ok(Streamed::Part { bytes, start, total, mime })
    }
}

/// Loads `blocks` from RAM cache, disk cache, in-flight fetches, or coalesced upstream Range requests without blocking
/// the response on disk writes. Returns `None` if the server does not support ranges for `key`.
async fn load_blocks(
    api: &ServerApi,
    target: &StreamTarget,
    cache: &'static VideoCache,
    key: &str,
    info: &Info,
    blocks: Range<u64>,
) -> Result<Option<Vec<Arc<Vec<u8>>>>> {
    let count = (blocks.end - blocks.start) as usize;
    let mut loaded: Vec<Option<Arc<Vec<u8>>>> = vec![None; count];

    // 1. Hot RAM cache (0 syscalls).
    for (slot, index) in loaded.iter_mut().zip(blocks.clone()) {
        if let Some(chunk) = mem_cache().get_chunk(key, index) {
            *slot = Some(chunk);
        }
    }

    // 2. Disk cache for any remaining blocks, in a single blocking call.
    let disk_needed: Vec<(usize, u64)> = loaded
        .iter()
        .enumerate()
        .filter_map(|(i, s)| s.is_none().then_some((i, blocks.start + i as u64)))
        .collect();
    if !disk_needed.is_empty() {
        let owned_key = key.to_owned();
        let total = info.total;
        let indices: Vec<u64> = disk_needed.iter().map(|&(_, idx)| idx).collect();
        let from_disk = tokio::task::spawn_blocking(move || {
            indices.into_iter().map(|idx| (idx, cache.read_chunk(&owned_key, idx, total))).collect::<Vec<_>>()
        })
        .await?;
        for ((slot_idx, _), (chunk_idx, bytes)) in disk_needed.into_iter().zip(from_disk) {
            if let Some(bytes) = bytes {
                let arc = Arc::new(bytes);
                mem_cache().put_chunk(key, chunk_idx, arc.clone());
                loaded[slot_idx] = Some(arc);
            }
        }
    }

    // 3. Wait for any in-flight fetches (e.g. from background prefetch or an overlapping `<video>` request).
    let mut waited_any = false;
    for (slot_idx, index) in blocks.clone().enumerate() {
        if loaded[slot_idx].is_some() {
            continue;
        }
        if let Some(notify) = inflight().existing(key, index) {
            notify.notified().await;
            waited_any = true;
            if let Some(chunk) = mem_cache().get_chunk(key, index) {
                loaded[slot_idx] = Some(chunk);
            }
        }
    }
    if waited_any {
        // Re-check disk in case an in-flight chunk was evicted from RAM immediately.
        let still_missing: Vec<(usize, u64)> = loaded
            .iter()
            .enumerate()
            .filter_map(|(i, s)| s.is_none().then_some((i, blocks.start + i as u64)))
            .collect();
        if !still_missing.is_empty() {
            let owned_key = key.to_owned();
            let total = info.total;
            let indices: Vec<u64> = still_missing.iter().map(|&(_, idx)| idx).collect();
            let from_disk = tokio::task::spawn_blocking(move || {
                indices.into_iter().map(|idx| cache.read_chunk(&owned_key, idx, total)).collect::<Vec<_>>()
            })
            .await?;
            for ((slot_idx, chunk_idx), bytes) in still_missing.into_iter().zip(from_disk) {
                if let Some(bytes) = bytes {
                    let arc = Arc::new(bytes);
                    mem_cache().put_chunk(key, chunk_idx, arc.clone());
                    loaded[slot_idx] = Some(arc);
                }
            }
        }
    }

    // 4. Fetch remaining contiguous runs in one Range request each, claiming them in `inflight()` so concurrent callers wait.
    let runs = missing_runs(blocks.clone(), |idx| loaded[(idx - blocks.start) as usize].is_some());
    for run in runs {
        let _guard = inflight().claim_range(key, run.clone());
        let (first, last) = (run.start * CHUNK, (run.end * CHUNK).min(info.total) - 1);
        let Some(fetched) = fetch(api, target, key, first, last).await? else {
            return Ok(None);
        };
        let part = fetched.bytes;
        if part.len() as u64 != last - first + 1 {
            bail!("the server sent {} bytes of {first}-{last}", part.len());
        }
        for (n, piece) in part.chunks(CHUNK as usize).enumerate() {
            let index = run.start + n as u64;
            let arc = Arc::new(piece.to_vec());
            mem_cache().put_chunk(key, index, arc.clone());
            store_in_background(cache, key.to_owned(), index, arc.clone(), info.clone());
            loaded[(index - blocks.start) as usize] = Some(arc);
        }
    }

    let out = loaded
        .into_iter()
        .map(|slot| slot.ok_or_else(|| anyhow!("a part of the video went missing from the cache")))
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(out))
}

fn spawn_prefetch(
    api: ServerApi,
    target: StreamTarget,
    cache: &'static VideoCache,
    key: String,
    info: Info,
    blocks: Range<u64>,
) {
    // Only prefetch chunks that aren't already in RAM or in-flight.
    let mut want: Vec<u64> = Vec::new();
    for idx in blocks {
        if !mem_cache().has_chunk(&key, idx) && inflight().existing(&key, idx).is_none() {
            want.push(idx);
        }
    }
    if want.is_empty() {
        return;
    }
    tokio::spawn(async move {
        // Filter out chunks already on disk before claiming/fetching.
        let disk_key = key.clone();
        let total = info.total;
        let missing: Vec<u64> = tokio::task::spawn_blocking(move || {
            want.into_iter().filter(|&idx| !cache.has_chunk(&disk_key, idx, total)).collect()
        })
        .await
        .unwrap_or_default();
        if missing.is_empty() {
            return;
        }
        let run = missing[0]..missing[missing.len() - 1] + 1;
        let _guard = inflight().claim_range(&key, run.clone());
        let (first, last) = (run.start * CHUNK, (run.end * CHUNK).min(info.total) - 1);
        match fetch(&api, &target, &key, first, last).await {
            Ok(Some(fetched)) if fetched.bytes.len() as u64 == last - first + 1 => {
                for (n, piece) in fetched.bytes.chunks(CHUNK as usize).enumerate() {
                    let index = run.start + n as u64;
                    let arc = Arc::new(piece.to_vec());
                    mem_cache().put_chunk(&key, index, arc.clone());
                    store_in_background(cache, key.clone(), index, arc, info.clone());
                }
            }
            Ok(_) => {}
            Err(e) => debug!("Background video prefetch failed for {key}: {e:#}"),
        }
    });
}

fn store_in_background(cache: &'static VideoCache, key: String, index: u64, bytes: Arc<Vec<u8>>, info: Info) {
    tokio::task::spawn_blocking(move || {
        if index == 0 {
            cache.write_info(&key, &info);
        }
        if let Err(e) = cache.write_chunk(&key, index, &bytes, info.total) {
            debug!("Couldn't persist video cache block {index}: {e:#}");
        }
    });
}

/// Bounded in-memory LRU cache of hot video chunks + metadata so active playback & scrubbing skip disk I/O.
struct MemCache {
    inner: Mutex<MemCacheInner>,
}

#[derive(Default)]
struct MemCacheInner {
    infos: HashMap<String, Info>,
    chunks: HashMap<(String, u64), Arc<Vec<u8>>>,
    order: VecDeque<(String, u64)>,
}

impl MemCache {
    fn get_info(&self, key: &str) -> Option<Info> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).infos.get(key).cloned()
    }

    fn put_info(&self, key: &str, info: Info) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.infos.len() >= 256 {
            inner.infos.clear();
        }
        inner.infos.insert(key.to_owned(), info);
    }

    fn has_chunk(&self, key: &str, index: u64) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).chunks.contains_key(&(key.to_owned(), index))
    }

    fn get_chunk(&self, key: &str, index: u64) -> Option<Arc<Vec<u8>>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).chunks.get(&(key.to_owned(), index)).cloned()
    }

    fn put_chunk(&self, key: &str, index: u64, bytes: Arc<Vec<u8>>) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let id = (key.to_owned(), index);
        if inner.chunks.insert(id.clone(), bytes).is_none() {
            inner.order.push_back(id);
            while inner.chunks.len() > MEM_CACHE_MAX_CHUNKS {
                if let Some(evict) = inner.order.pop_front() {
                    inner.chunks.remove(&evict);
                } else {
                    break;
                }
            }
        }
    }
}

impl MemCache {
    fn clear(&self) {
        *self.inner.lock().unwrap_or_else(|e| e.into_inner()) = MemCacheInner::default();
    }

    #[cfg(test)]
    fn is_empty(&self) -> bool {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.infos.is_empty() && inner.chunks.is_empty() && inner.order.is_empty()
    }
}

/// Forgets every streamed video: the parts in memory and on disk, and which files the server can't stream. For
/// signing out: these caches are the process's, so they'd otherwise outlive the session.
pub async fn clear_caches() {
    mem_cache().clear();
    not_streamable().lock().unwrap_or_else(|e| e.into_inner()).clear();
    let cache = video_cache();
    if tokio::task::spawn_blocking(move || cache.clear()).await.is_err() {
        warn!("Clearing the video cache panicked");
    }
}

fn mem_cache() -> &'static MemCache {
    static CACHE: OnceLock<MemCache> = OnceLock::new();
    CACHE.get_or_init(|| MemCache { inner: Mutex::new(MemCacheInner::default()) })
}

/// Coordinates concurrent requests for the same `(key, chunk)` so overlapping `<video>` ranges share one fetch.
#[derive(Default)]
struct InFlight {
    map: Mutex<HashMap<(String, u64), Arc<Notify>>>,
}

struct InFlightGuard {
    keys: Vec<(String, u64)>,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        let notifies: Vec<Arc<Notify>> = {
            let mut map = inflight().map.lock().unwrap_or_else(|e| e.into_inner());
            self.keys.drain(..).filter_map(|k| map.remove(&k)).collect()
        };
        for n in notifies {
            n.notify_waiters();
        }
    }
}

impl InFlight {
    fn existing(&self, key: &str, index: u64) -> Option<Arc<Notify>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).get(&(key.to_owned(), index)).cloned()
    }

    fn claim_range(&self, key: &str, range: Range<u64>) -> InFlightGuard {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        let mut claimed = Vec::with_capacity((range.end - range.start) as usize);
        for index in range {
            let id = (key.to_owned(), index);
            if !map.contains_key(&id) {
                map.insert(id.clone(), Arc::new(Notify::new()));
                claimed.push(id);
            }
        }
        InFlightGuard { keys: claimed }
    }
}

fn inflight() -> &'static InFlight {
    static INFLIGHT: OnceLock<InFlight> = OnceLock::new();
    INFLIGHT.get_or_init(InFlight::default)
}

/// Files the server said it doesn't have, so a video's later requests go straight to the download.
fn not_streamable() -> &'static Mutex<HashSet<String>> {
    static SET: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    SET.get_or_init(Default::default)
}

async fn blocking<T: Send + 'static>(f: impl FnOnce(String) -> T + Send + 'static, key: &str) -> T {
    let key = key.to_owned();
    tokio::task::spawn_blocking(move || f(key)).await.expect("the cache lookup panicked")
}

struct Fetched {
    bytes: Vec<u8>,
    total: u64,
    mime: String,
}

/// Bytes `first..=last` from omnia's server; `None` when it hasn't the file or doesn't do ranges.
async fn fetch(api: &ServerApi, target: &StreamTarget, key: &str, first: u64, last: u64) -> Result<Option<Fetched>> {
    let response = api
        .request(reqwest::Method::GET, &api.url(&target.path))
        .header(reqwest::header::RANGE, format!("bytes={first}-{last}"))
        .send()
        .await
        .context("reaching omnia's server")?;
    match response.status() {
        StatusCode::PARTIAL_CONTENT => {}
        StatusCode::NOT_FOUND => return Ok(None),
        StatusCode::OK => {
            warn!("omnia's server ignored the range for {key}");
            return Ok(None);
        }
        other => bail!("omnia's server answered {other} for part of {key}"),
    }
    let header = |name| response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_owned);
    let total = header(reqwest::header::CONTENT_RANGE).and_then(|h| parse_content_range(&h)).and_then(|(_, _, total)| total);
    let mime = header(reqwest::header::CONTENT_TYPE).unwrap_or_else(|| DEFAULT_MIME.to_owned());
    let total = total.ok_or_else(|| anyhow!("omnia's server didn't say how long the video is"))?;
    let bytes = response.bytes().await.context("downloading part of the video")?.to_vec();
    debug!("Streamed {first}-{last} of {key} ({total} bytes)");
    Ok(Some(Fetched { bytes, total, mime }))
}

// ---- What to stream -------------------------------------------------------------------------------------------

/// AES-256-CTR key and counter block of an encrypted file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encryption {
    pub key: [u8; 32],
    pub iv: [u8; 16],
}

/// Where a file is on omnia's server (`media/<server>/<id>` under `_omnia/`) and how to decrypt it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamTarget {
    pub path: String,
    pub encryption: Option<Encryption>,
}

impl StreamTarget {
    /// The target of a source, or `None` when it isn't an `mxc://` file this can stream (or its encryption is a
    /// version this doesn't know).
    pub fn of(source: &MediaSource) -> Option<Self> {
        let (mxc, encryption) = match source {
            MediaSource::Plain(uri) => (uri.as_str(), None),
            MediaSource::Encrypted(file) => {
                let EncryptedFileInfo::V2(info) = &file.info else { return None };
                (file.url.as_str(), Some(Encryption { key: info.k.as_bytes().try_into().ok()?, iv: info.iv.as_bytes().try_into().ok()? }))
            }
        };
        let key = mxc.strip_prefix("mxc://")?;
        is_media_key(key).then(|| StreamTarget { path: format!("media/{key}"), encryption })
    }
}

// ---- Pure logic ------------------------------------------------------------------------------------------------

/// What a `Range: bytes=...` header asks for (`end` exclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    From { start: u64, end: Option<u64> },
    Last(u64),
}

/// A single `bytes=a-b`, `bytes=a-` or `bytes=-n` range.
pub fn parse_range(header: &str) -> Option<Wanted> {
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    match (a.trim(), b.trim()) {
        ("", n) => Some(Wanted::Last(n.parse().ok()?)),
        (start, "") => Some(Wanted::From { start: start.parse().ok()?, end: None }),
        (start, end) => {
            let (start, last): (u64, u64) = (start.parse().ok()?, end.parse().ok()?);
            (last >= start).then_some(Wanted::From { start, end: Some(last.saturating_add(1)) })
        }
    }
}

/// The bytes to answer with for a file of `total` bytes, as `start..end`, at most `max_len` of them; `None` when
/// nothing of the file is in the range (HTTP's 416).
pub fn resolve(wanted: Wanted, total: u64, max_len: u64) -> Option<Range<u64>> {
    let (start, end) = match wanted {
        Wanted::From { start, end } => (start, end.unwrap_or(total).min(total)),
        Wanted::Last(0) => return None,
        Wanted::Last(n) => (total.saturating_sub(n), total),
    };
    (start < end).then(|| start..end.min(start.saturating_add(max_len)))
}

/// `bytes a-b/total` (total `None` for `*`) as `(a, b, total)`.
pub fn parse_content_range(header: &str) -> Option<(u64, u64, Option<u64>)> {
    let spec = header.trim().strip_prefix("bytes")?.trim_start();
    let (span, total) = spec.split_once('/')?;
    let (a, b) = span.split_once('-')?;
    Some((a.trim().parse().ok()?, b.trim().parse().ok()?, total.trim().parse().ok()))
}

/// The runs of neighbouring blocks in `blocks` that `have` says are missing.
pub fn missing_runs(blocks: Range<u64>, have: impl Fn(u64) -> bool) -> Vec<Range<u64>> {
    let mut runs: Vec<Range<u64>> = Vec::new();
    for i in blocks.filter(|i| !have(*i)) {
        match runs.last_mut() {
            Some(run) if run.end == i => run.end += 1,
            _ => runs.push(i..i + 1),
        }
    }
    runs
}

/// How long block `index` of a file of `total` bytes is (the last one is short).
pub fn chunk_len(index: u64, total: u64) -> u64 {
    total.saturating_sub(index * CHUNK).min(CHUNK)
}

type Aes256Ctr = ctr::Ctr128BE<aes::Aes256>;

/// The counter block for 16-byte block `block` of a file whose first block is `iv` (the whole 128 bits count, and wrap).
pub fn ctr_counter_at(iv: &[u8; 16], block: u64) -> [u8; 16] {
    u128::from_be_bytes(*iv).wrapping_add(block as u128).to_be_bytes()
}

/// Decrypts `data`, which is the file's bytes from `offset` on, in place.
pub fn decrypt_at(key: &[u8; 32], iv: &[u8; 16], offset: u64, data: &mut [u8]) {
    use ctr::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
    let counter = ctr_counter_at(iv, offset / 16);
    let mut cipher = Aes256Ctr::new(key.into(), (&counter).into());
    cipher.seek(offset % 16);
    cipher.apply_keystream(data);
}

/// A file in the cache, for deciding what to drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheEntry {
    pub size: u64,
    pub last_used: SystemTime,
}

/// Which entries (indexes into `entries`) to drop, least recently used first, to bring the total to `max` or below.
pub fn evictions(entries: &[CacheEntry], max: u64) -> Vec<usize> {
    let mut total: u64 = entries.iter().map(|e| e.size).sum();
    let mut order: Vec<usize> = (0..entries.len()).collect();
    order.sort_by_key(|i| entries[*i].last_used);
    let mut dropped = Vec::new();
    for i in order {
        if total <= max {
            break;
        }
        total -= entries[i].size;
        dropped.push(i);
    }
    dropped
}

/// A file name for `key` that no other key shares and every file system takes (`/` and `:` become `%2F` and `%3A`).
pub fn cache_name(key: &str) -> String {
    let mut out = String::with_capacity(key.len() + 8);
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

// ---- The cache -------------------------------------------------------------------------------------------------

/// What's known of a file apart from its bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub total: u64,
    pub mime: String,
}

/// The on-disk cache of streamed parts: one file per block (`<name>.<index>`) and one `<name>.info` per video.
pub struct VideoCache {
    dir: PathBuf,
    max: u64,
}

/// `$OMNIA_DATA_DIR/cache/video`, or the system's cache folder (`%LOCALAPPDATA%` on Windows, `~/.cache` on Linux).
pub fn video_cache_dir() -> PathBuf {
    // Unit tests clear the cache: never the real one.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("omnia-test-video-cache-{}", std::process::id()));
    }
    match std::env::var_os("OMNIA_DATA_DIR") {
        Some(dir) => PathBuf::from(dir).join("cache").join("video"),
        None => dirs::cache_dir().unwrap_or_else(|| PathBuf::from(".")).join("omnia").join("video"),
    }
}

fn video_cache() -> &'static VideoCache {
    static CACHE: OnceLock<VideoCache> = OnceLock::new();
    CACHE.get_or_init(|| VideoCache::new(video_cache_dir(), CACHE_MAX_BYTES))
}

impl VideoCache {
    pub fn new(dir: PathBuf, max: u64) -> Self {
        VideoCache { dir, max }
    }

    fn chunk_path(&self, key: &str, index: u64) -> PathBuf {
        self.dir.join(format!("{}.{index}", cache_name(key)))
    }

    fn info_path(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{}.info", cache_name(key)))
    }

    pub fn info(&self, key: &str) -> Option<Info> {
        let path = self.info_path(key);
        let text = std::fs::read_to_string(&path).ok()?;
        let (total, mime) = text.split_once('\n')?;
        touch(&path);
        Some(Info { total: total.parse().ok()?, mime: mime.trim().to_owned() })
    }

    pub fn write_info(&self, key: &str, info: &Info) {
        if std::fs::create_dir_all(&self.dir).is_ok() {
            let _ = std::fs::write(self.info_path(key), format!("{}\n{}", info.total, info.mime));
        }
    }

    /// Whether block `index` is kept whole (a half-written one doesn't count).
    pub fn has_chunk(&self, key: &str, index: u64, total: u64) -> bool {
        std::fs::metadata(self.chunk_path(key, index)).is_ok_and(|m| m.len() == chunk_len(index, total))
    }

    pub fn read_chunk(&self, key: &str, index: u64, total: u64) -> Option<Vec<u8>> {
        let path = self.chunk_path(key, index);
        let bytes = std::fs::read(&path).ok().filter(|b| b.len() as u64 == chunk_len(index, total))?;
        touch(&path);
        Some(bytes)
    }

    /// Writes block `index` (to a unique temporary file first, so concurrent writes never collide on `.part`).
    pub fn write_chunk(&self, key: &str, index: u64, bytes: &[u8], total: u64) -> Result<()> {
        static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
        if bytes.len() as u64 != chunk_len(index, total) {
            bail!("block {index} should be {} bytes, not {}", chunk_len(index, total), bytes.len());
        }
        std::fs::create_dir_all(&self.dir).context("making the video cache folder")?;
        let path = self.chunk_path(key, index);
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("{index}.{seq}.part"));
        std::fs::write(&temporary, bytes).context("writing to the video cache")?;
        if let Err(e) = std::fs::rename(&temporary, &path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(e).context("writing to the video cache");
        }
        Ok(())
    }

    /// Removes every kept part.
    pub fn clear(&self) {
        match std::fs::remove_dir_all(&self.dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => warn!("Couldn't clear the video cache: {e}"),
        }
    }

    /// Drops the least recently used files until the cache is within its limit.
    pub fn trim(&self) {
        let Ok(read) = std::fs::read_dir(&self.dir) else { return };
        let (paths, entries): (Vec<PathBuf>, Vec<CacheEntry>) = read
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok().filter(|m| m.is_file())?;
                Some((e.path(), CacheEntry { size: m.len(), last_used: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) }))
            })
            .unzip();
        for i in evictions(&entries, self.max) {
            let _ = std::fs::remove_file(&paths[i]);
        }
    }

    fn trim_if_due(&'static self) {
        static LAST_TRIM_SECS: AtomicU64 = AtomicU64::new(0);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let prev = LAST_TRIM_SECS.load(Ordering::Relaxed);
        if now.saturating_sub(prev) >= TRIM_COOLDOWN_SECS
            && LAST_TRIM_SECS.compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed).is_ok()
        {
            tokio::task::spawn_blocking(move || self.trim());
        }
    }
}

/// Marks a file as just used (what [`VideoCache::trim`] orders by).
fn touch(path: &Path) {
    if let Ok(file) = std::fs::File::options().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    const KEY: [u8; 32] = [7; 32];

    /// A deterministic filler, so a wrong offset can't pass by luck.
    fn bytes(n: usize, seed: u8) -> Vec<u8> {
        (0..n).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed).wrapping_add((i >> 8) as u8)).collect()
    }

    fn encrypt(plain: &[u8], iv: &[u8; 16]) -> Vec<u8> {
        use ctr::cipher::{KeyIvInit, StreamCipher};
        let mut out = plain.to_vec();
        Aes256Ctr::new((&KEY).into(), iv.into()).apply_keystream(&mut out);
        out
    }

    #[test]
    fn decrypting_from_any_block_matches_decrypting_the_whole_file() {
        let plain = bytes(10_000, 2);
        // Matrix's usual zero low half, and a counter about to carry into its high bytes.
        let mut carrying = [0xff; 16];
        carrying[15] = 0xfd;
        let mut usual = [0u8; 16];
        usual[..8].copy_from_slice(&bytes(8, 3));
        for iv in [usual, carrying] {
            let encrypted = encrypt(&plain, &iv);
            for position in [0usize, 1, 15, 16, 17, 1_000, 4_096, 9_999] {
                let mut part = encrypted[position..].to_vec();
                decrypt_at(&KEY, &iv, position as u64, &mut part);
                assert_eq!(part, plain[position..], "from {position}");
            }
        }
    }

    #[test]
    fn the_counter_carries_and_wraps() {
        let mut iv = [0u8; 16];
        iv[8..].copy_from_slice(&[0xff; 8]);
        let mut expected = [0u8; 16];
        expected[7] = 1;
        assert_eq!(ctr_counter_at(&iv, 1), expected);
        assert_eq!(ctr_counter_at(&[0xff; 16], 1), [0; 16]);
        assert_eq!(ctr_counter_at(&[3; 16], 0), [3; 16]);
    }

    #[test]
    fn an_encrypted_source_streams_with_its_key() {
        let file = serde_json::json!({
            "url": "mxc://example.org/abcDEF123",
            "key": {"kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "k": "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc", "ext": true},
            "iv": "AQIDBAUGBwgAAAAAAAAAAA",
            "hashes": {"sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},
            "v": "v2",
        });
        let source = MediaSource::Encrypted(Box::new(serde_json::from_value(file).unwrap()));
        let target = StreamTarget::of(&source).unwrap();
        assert_eq!(target.path, "media/example.org/abcDEF123");
        let encryption = target.encryption.unwrap();
        assert_eq!(encryption.key, KEY);
        assert_eq!(encryption.iv, [1, 2, 3, 4, 5, 6, 7, 8, 0, 0, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_plain_source_streams_unencrypted_and_other_urls_dont_stream() {
        let plain = StreamTarget::of(&MediaSource::Plain("mxc://example.org/abcDEF123".into())).unwrap();
        assert_eq!(plain, StreamTarget { path: "media/example.org/abcDEF123".into(), encryption: None });
        assert_eq!(StreamTarget::of(&MediaSource::Plain("https://example.org/video.mp4".into())), None);
        assert_eq!(StreamTarget::of(&MediaSource::Plain("mxc://example.org".into())), None);
        assert_eq!(StreamTarget::of(&MediaSource::Plain("mxc://example.org/a/b".into())), None);
    }

    #[test]
    fn range_headers() {
        assert_eq!(parse_range("bytes=0-"), Some(Wanted::From { start: 0, end: None }));
        assert_eq!(parse_range("bytes=10-19"), Some(Wanted::From { start: 10, end: Some(20) }));
        assert_eq!(parse_range("bytes=-500"), Some(Wanted::Last(500)));
        assert_eq!(parse_range("bytes=5-4"), None);
        assert_eq!(parse_range("bytes=0-1,5-6"), None);
        assert_eq!(parse_range("items=0-1"), None);
        assert_eq!(parse_range("bytes=x-"), None);
    }

    #[test]
    fn ranges_are_cut_to_the_file_and_the_answer_limit() {
        let from = |start, end| Wanted::From { start, end };
        assert_eq!(resolve(from(0, None), 100, ANSWER_MAX), Some(0..100));
        assert_eq!(resolve(from(90, Some(200)), 100, ANSWER_MAX), Some(90..100));
        assert_eq!(resolve(from(100, None), 100, ANSWER_MAX), None);
        assert_eq!(resolve(from(0, None), 100, 30), Some(0..30));
        assert_eq!(resolve(Wanted::Last(10), 100, ANSWER_MAX), Some(90..100));
        assert_eq!(resolve(Wanted::Last(500), 100, ANSWER_MAX), Some(0..100));
        assert_eq!(resolve(Wanted::Last(0), 100, ANSWER_MAX), None);
        assert_eq!(resolve(from(0, None), 0, ANSWER_MAX), None);
    }

    #[test]
    fn content_ranges() {
        assert_eq!(parse_content_range("bytes 0-99/1000"), Some((0, 99, Some(1000))));
        assert_eq!(parse_content_range("bytes 5-9/*"), Some((5, 9, None)));
        assert_eq!(parse_content_range("bytes */1000"), None);
        assert_eq!(parse_content_range("nonsense"), None);
    }

    #[test]
    fn neighbouring_missing_blocks_are_fetched_together() {
        let have = [true, false, false, true, false];
        assert_eq!(missing_runs(0..5, |i| have[i as usize]), vec![1..3, 4..5]);
        assert_eq!(missing_runs(0..5, |_| true), Vec::<Range<u64>>::new());
        assert_eq!(missing_runs(3..5, |_| false), vec![3..5]);
    }

    #[test]
    fn the_last_block_is_short() {
        assert_eq!(chunk_len(0, 10), 10);
        assert_eq!(chunk_len(0, 3 * CHUNK + 5), CHUNK);
        assert_eq!(chunk_len(3, 3 * CHUNK + 5), 5);
        assert_eq!(chunk_len(1, CHUNK), 0);
    }

    fn entry(size: u64, age_seconds: u64) -> CacheEntry {
        CacheEntry { size, last_used: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 - age_seconds) }
    }

    #[test]
    fn the_least_recently_used_go_first_until_it_fits() {
        let entries = [entry(100, 10), entry(100, 50), entry(100, 30), entry(100, 5)];
        assert_eq!(evictions(&entries, 400), Vec::<usize>::new());
        assert_eq!(evictions(&entries, 300), vec![1]);
        assert_eq!(evictions(&entries, 150), vec![1, 2, 0]);
        assert_eq!(evictions(&entries, 0), vec![1, 2, 0, 3]);
        assert_eq!(evictions(&[], 0), Vec::<usize>::new());
    }

    #[test]
    fn cache_names_are_safe_and_distinct() {
        assert_eq!(cache_name("example.org:8448/AbC-1_2"), "example.org%3A8448%2FAbC-1_2");
        assert_ne!(cache_name("a/b"), cache_name("a_b"));
        assert!(!cache_name("../x").contains('/'));
    }

    #[test]
    fn the_cache_keeps_whole_blocks_and_trims_the_oldest() {
        let dir = std::env::temp_dir().join(format!("omnia-video-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let cache = VideoCache::new(dir.clone(), 2 * CHUNK);
        let total = 3 * CHUNK + 10;
        assert!(cache.info("a/b").is_none());
        cache.write_info("a/b", &Info { total, mime: "video/mp4".into() });
        assert_eq!(cache.info("a/b"), Some(Info { total, mime: "video/mp4".into() }));

        // A short block isn't accepted, and a whole one is found again.
        assert!(cache.write_chunk("a/b", 0, &[0; 5], total).is_err());
        for index in 0..3 {
            cache.write_chunk("a/b", index, &vec![index as u8; CHUNK as usize], total).unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        cache.write_chunk("a/b", 3, &[9; 10], total).unwrap();
        assert!(cache.has_chunk("a/b", 3, total));
        assert_eq!(cache.read_chunk("a/b", 3, total), Some(vec![9; 10]));
        assert_eq!(cache.read_chunk("a/b", 0, total).map(|b| b.len()), Some(CHUNK as usize));
        // A block cut short on disk doesn't count.
        std::fs::write(dir.join("a%2Fb.2"), [1; 7]).unwrap();
        assert!(!cache.has_chunk("a/b", 2, total));

        // Block 0 was just read, so block 1 is the oldest and goes first.
        cache.trim();
        assert!(!cache.has_chunk("a/b", 1, total));
        assert!(cache.has_chunk("a/b", 0, total));

        // Signing out takes everything (and clearing an empty cache is fine).
        cache.clear();
        assert!(!cache.has_chunk("a/b", 0, total));
        assert!(cache.info("a/b").is_none());
        assert!(!dir.exists());
        cache.clear();
    }

    #[test]
    fn the_memory_cache_is_emptied() {
        let cache = MemCache { inner: Mutex::new(MemCacheInner::default()) };
        cache.put_info("k", Info { total: 10, mime: "video/mp4".into() });
        cache.put_chunk("k", 0, Arc::new(vec![1; 10]));
        assert!(cache.has_chunk("k", 0) && !cache.is_empty());
        cache.clear();
        assert!(cache.is_empty());
        assert!(cache.get_info("k").is_none() && cache.get_chunk("k", 0).is_none());
    }

    #[tokio::test]
    async fn signing_out_forgets_the_process_wide_caches() {
        // Tests' video cache is in the temporary folder (`video_cache_dir`).
        assert!(video_cache().dir.starts_with(std::env::temp_dir()));
        video_cache().write_info("s/v", &Info { total: 1, mime: "video/mp4".into() });
        mem_cache().put_info("s/v", Info { total: 1, mime: "video/mp4".into() });
        not_streamable().lock().unwrap_or_else(|e| e.into_inner()).insert("s/gone".into());

        clear_caches().await;
        assert!(mem_cache().get_info("s/v").is_none());
        assert!(not_streamable().lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        assert!(video_cache().info("s/v").is_none());
        assert!(!video_cache().dir.exists());
    }
}
