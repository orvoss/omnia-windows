//! Local timeline cache hydration and background pre-warming.
//!
//! `matrix-sdk` stores fetched room history in SQLite as a linked list of chunks, but only loads the *last* chunk
//! into memory when a room opens cold (often just 1–5 recent events) and shrinks back to that last chunk after the
//! room leaves the warm timeline pool. Meanwhile, `RoomListService` only fetches 1 event per room in the list sync.
//!
//! This module fixes both halves:
//! - [`hydrate_room_cache`] pulls contiguous cached item chunks from SQLite into memory before a cold chat's
//!   `Timeline` is built, without ever touching the network (it stops at any gap chunk).
//! - [`run_prewarm`] gently backfills the top inbox/pinned chats that have little or nothing cached on disk so
//!   opening them later is instant from SQLite.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use matrix_sdk::{Client, Room};
use matrix_sdk_base::linked_chunk::{ChunkIdentifier, ChunkMetadata, LinkedChunkId};
use matrix_sdk_ui::sync_service::{self, SyncService};
use tracing::{debug, trace};

use super::omnia_data::OmniaData;
use super::{LatestRows, PAGINATION_EVENTS};
use crate::omnia::arrange;

/// How many events to pull from SQLite when opening a cold room, so the first render fills the viewport.
pub const INITIAL_CACHE_EVENTS: usize = 40;

/// Maximum time a single local-SQLite hydration step may wait (local loads take ~1–2 ms; this bounds any race
/// where a concurrent `limited` sync inserted a gap between checking metadata and stepping backwards).
const DISK_STEP_TIMEOUT: Duration = Duration::from_millis(300);

/// Maximum number of top inbox/pinned chats to pre-warm into SQLite in the background.
const PREWARM_TOP_ROOMS: usize = 20;
/// A room with at least this many contiguous cached events on disk before a gap is already warm enough.
const PREWARM_MIN_CACHED_EVENTS: usize = 20;
/// Events fetched per background pre-warm request.
const PREWARM_BATCH_SIZE: u16 = 30;
/// Delay after startup before pre-warming begins, so initial sync and the user's first click get priority.
const PREWARM_START_DELAY: Duration = Duration::from_secs(4);
/// Pacing between background network pre-warm requests.
const PREWARM_SPACING: Duration = Duration::from_millis(400);
/// Per-room network timeout for background pre-warming.
const PREWARM_ROOM_TIMEOUT: Duration = Duration::from_secs(10);
/// How often to re-check for newly active top chats that aren't cached on disk yet.
const PREWARM_RECHECK_INTERVAL: Duration = Duration::from_secs(60);

/// Walks the room's SQLite linked-chunk metadata backwards from the tail (`next == None`), stopping at any chunk
/// with `num_items == 0` (which marks a network gap or empty chunk). Returns the item counts of each contiguous
/// non-empty chunk from newest to oldest.
fn contiguous_tail_chunk_sizes(chunks: &[ChunkMetadata]) -> Vec<usize> {
    let Some(tail) = chunks.iter().find(|c| c.next.is_none()) else {
        return Vec::new();
    };
    let by_id: HashMap<ChunkIdentifier, &ChunkMetadata> = chunks.iter().map(|c| (c.identifier, c)).collect();
    let mut visited = HashSet::new();
    let mut sizes = Vec::new();
    let mut current = Some(tail);
    while let Some(chunk) = current {
        if !visited.insert(chunk.identifier) || chunk.num_items == 0 {
            break;
        }
        sizes.push(chunk.num_items);
        current = chunk.previous.and_then(|id| by_id.get(&id).copied());
    }
    sizes
}

/// How many contiguous cached events exist on disk at the tail of the room's linked chunk (before any gap).
pub(super) fn cached_tail_events(chunks: &[ChunkMetadata]) -> usize {
    contiguous_tail_chunk_sizes(chunks).into_iter().sum()
}

/// How many backwards chunk loads from SQLite are needed to bring a room with `in_memory_events` already loaded up
/// to at least `target_events`, stopping before any gap (`num_items == 0`) so no network request is triggered.
pub(super) fn unloaded_disk_item_chunks(
    chunks: &[ChunkMetadata],
    in_memory_events: usize,
    target_events: usize,
) -> usize {
    if in_memory_events >= target_events {
        return 0;
    }
    let mut seen = 0usize;
    let mut loads = 0usize;
    for size in contiguous_tail_chunk_sizes(chunks) {
        seen = seen.saturating_add(size);
        if seen > in_memory_events {
            loads += 1;
            if seen >= target_events {
                break;
            }
        }
    }
    loads
}

/// Pulls contiguous cached chunks from SQLite into `room`'s in-memory `RoomEventCache` until at least
/// `target_events` are loaded (or a gap / start of timeline is reached). Never intentionally hits the network.
pub(super) async fn hydrate_room_cache(client: &Client, room: &Room, target_events: usize) {
    let event_cache = client.event_cache();
    if event_cache.subscribe().is_err() {
        return;
    }
    let Ok((room_cache, _drop_handles)) = event_cache.room(room.room_id()).await else {
        return;
    };
    let Ok(in_memory) = room_cache.events().await.map(|e| e.len()) else {
        return;
    };
    if in_memory >= target_events {
        return;
    }
    let chunks = match client.event_cache_store().lock().await {
        Ok(lock) => {
            let Some(store) = lock.as_clean() else { return };
            match store.load_all_chunks_metadata(LinkedChunkId::Room(room.room_id())).await {
                Ok(chunks) => chunks,
                Err(e) => {
                    debug!("Couldn't read cached chunk metadata for {}: {e}", room.room_id());
                    return;
                }
            }
        }
        Err(e) => {
            debug!("Couldn't lock event cache store for {}: {e}", room.room_id());
            return;
        }
    };
    let steps = unloaded_disk_item_chunks(&chunks, in_memory, target_events);
    if steps == 0 {
        return;
    }
    let pagination = room_cache.pagination();
    let mut loaded = 0usize;
    for _ in 0..steps {
        match tokio::time::timeout(DISK_STEP_TIMEOUT, pagination.run_backwards_once(PAGINATION_EVENTS)).await {
            Ok(Ok(outcome)) => {
                loaded += outcome.events.len();
                if outcome.reached_start || outcome.events.is_empty() || in_memory + loaded >= target_events {
                    break;
                }
            }
            Ok(Err(e)) => {
                debug!("Disk cache hydration for {} stopped: {e}", room.room_id());
                break;
            }
            Err(_) => {
                debug!("Disk cache hydration for {} timed out (likely hit a fresh gap)", room.room_id());
                break;
            }
        }
    }
    if loaded > 0 {
        trace!("Hydrated {loaded} cached events from SQLite for {}", room.room_id());
    }
}

/// Returns up to `limit` room ids from the top of the user's inbox (pinned chats first, then newest inbox chats,
/// including merged chats' member rooms).
fn top_inbox_room_ids(latest_rows: &LatestRows, data: &OmniaData, limit: usize) -> Vec<String> {
    let rows = latest_rows.lock().unwrap_or_else(|e| e.into_inner()).to_vec();
    if rows.is_empty() {
        return Vec::new();
    }
    let arranged = super::arrange_now(data, rows, &arrange::Selection::default());
    let mut out = Vec::with_capacity(limit);
    let mut seen = HashSet::new();
    let mut push = |id: &str| {
        if out.len() < limit && seen.insert(id.to_owned()) {
            out.push(id.to_owned());
        }
    };
    for row in arranged.pinned.iter().chain(arranged.rows.iter()) {
        if row.invited {
            continue;
        }
        if let Some(folder) = &row.folder {
            for child in &folder.chats {
                if !child.invited {
                    push(&child.room_id);
                    for member in &child.merged_room_ids {
                        push(member);
                    }
                }
            }
        } else {
            push(&row.room_id);
            for member in &row.merged_room_ids {
                push(member);
            }
        }
    }
    drop(push);
    out
}

/// Gently warms the top inbox chats into SQLite so opening them later renders a full screen from disk immediately.
pub(super) async fn run_prewarm(
    client: Client,
    sync: Arc<SyncService>,
    latest_rows: LatestRows,
    data: Arc<OmniaData>,
) {
    tokio::time::sleep(PREWARM_START_DELAY).await;
    let mut attempted: HashSet<String> = HashSet::new();
    loop {
        if !matches!(sync.state().get(), sync_service::State::Running) {
            tokio::time::sleep(Duration::from_secs(5)).await;
            continue;
        }
        let candidates = top_inbox_room_ids(&latest_rows, &data, PREWARM_TOP_ROOMS);
        if candidates.is_empty() {
            tokio::time::sleep(Duration::from_secs(3)).await;
            continue;
        }
        let mut did_work = false;
        for room_id in candidates {
            if !attempted.insert(room_id.clone()) {
                continue;
            }
            if !matches!(sync.state().get(), sync_service::State::Running) {
                attempted.remove(&room_id);
                break;
            }
            let Ok(parsed) = matrix_sdk::ruma::RoomId::parse(&room_id) else { continue };
            let Some(room) = client.get_room(&parsed) else { continue };

            // Cheap local SQLite check: skip rooms that already have a full screen cached on disk.
            let already_cached = match client.event_cache_store().lock().await {
                Ok(lock) => match lock.as_clean() {
                    Some(store) => store
                        .load_all_chunks_metadata(LinkedChunkId::Room(room.room_id()))
                        .await
                        .map(|chunks| cached_tail_events(&chunks))
                        .unwrap_or(0),
                    None => 0,
                },
                Err(_) => 0,
            };
            if already_cached >= PREWARM_MIN_CACHED_EVENTS {
                continue;
            }
            if client.event_cache().subscribe().is_err() {
                continue;
            }
            let Ok((room_cache, _drop)) = client.event_cache().room(room.room_id()).await else {
                continue;
            };
            did_work = true;
            match tokio::time::timeout(
                PREWARM_ROOM_TIMEOUT,
                room_cache.pagination().run_backwards_once(PREWARM_BATCH_SIZE),
            )
            .await
            {
                Ok(Ok(outcome)) => {
                    trace!("Pre-warmed {} with {} events (at_start={})", room.room_id(), outcome.events.len(), outcome.reached_start);
                }
                Ok(Err(e)) => {
                    debug!("Pre-warming {} failed: {e}", room.room_id());
                    // Retry on a later pass if it was a transient network error.
                    attempted.remove(&room_id);
                }
                Err(_) => {
                    debug!("Pre-warming {} timed out", room.room_id());
                    attempted.remove(&room_id);
                }
            }
            tokio::time::sleep(PREWARM_SPACING).await;
        }

        if !did_work {
            tokio::time::sleep(PREWARM_RECHECK_INTERVAL).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(id: u64, prev: Option<u64>, next: Option<u64>, num_items: usize) -> ChunkMetadata {
        ChunkMetadata {
            identifier: ChunkIdentifier::new(id),
            previous: prev.map(ChunkIdentifier::new),
            next: next.map(ChunkIdentifier::new),
            num_items,
        }
    }

    #[test]
    fn stops_before_gap_chunks_and_counts_only_unloaded_disk_chunks() {
        // C0(40) -> C1(Gap=0) -> C2(25) -> C3(10) -> C4(3, tail)
        let chunks = vec![
            chunk(0, None, Some(1), 40),
            chunk(1, Some(0), Some(2), 0),
            chunk(2, Some(1), Some(3), 25),
            chunk(3, Some(2), Some(4), 10),
            chunk(4, Some(3), None, 3),
        ];
        // Contiguous tail has 3 + 10 + 25 = 38 items (stops before C1 gap).
        assert_eq!(cached_tail_events(&chunks), 38);
        // Cold open (only tail chunk C4 in memory = 3 events): needs C3 and C2 (2 loads), NOT C1 gap!
        assert_eq!(unloaded_disk_item_chunks(&chunks, 3, 40), 2);
        // Asking for only 10 events: C4(3) + C3(10) = 13 >= 10 -> only 1 load.
        assert_eq!(unloaded_disk_item_chunks(&chunks, 3, 10), 1);
        // C4 and C3 already in memory (13 events): only C2 left before gap -> 1 load.
        assert_eq!(unloaded_disk_item_chunks(&chunks, 13, 40), 1);
        // All contiguous tail events already in memory -> 0 loads (does NOT cross gap C1!).
        assert_eq!(unloaded_disk_item_chunks(&chunks, 38, 40), 0);
    }

    #[test]
    fn cold_room_with_gap_right_before_tail_triggers_zero_loads() {
        // C0(Gap=0) -> C1(1, tail)
        let chunks = vec![
            chunk(0, None, Some(1), 0),
            chunk(1, Some(0), None, 1),
        ];
        assert_eq!(cached_tail_events(&chunks), 1);
        assert_eq!(unloaded_disk_item_chunks(&chunks, 1, 40), 0);
    }

    #[test]
    fn empty_or_gap_tail_triggers_zero_loads() {
        assert_eq!(unloaded_disk_item_chunks(&[], 0, 40), 0);
        let gap_tail = vec![chunk(0, None, None, 0)];
        assert_eq!(cached_tail_events(&gap_tail), 0);
        assert_eq!(unloaded_disk_item_chunks(&gap_tail, 0, 40), 0);
    }

    #[test]
    fn cyclic_metadata_terminates_cleanly() {
        let cyclic = vec![
            chunk(1, Some(2), Some(2), 5),
            chunk(2, Some(1), None, 5),
        ];
        assert_eq!(cached_tail_events(&cyclic), 10);
        assert_eq!(unloaded_disk_item_chunks(&cyclic, 5, 40), 1);
    }
}
