//! Each chat's last message time, kept on this computer (`message_times.json` in the SDK's store folder, so it goes
//! with the session) and looked up in the background for chats nobody knows yet. See
//! [`crate::omnia::message_times`].

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use matrix_sdk::{Client, ruma::RoomId};
use matrix_sdk_ui::timeline::RoomExt;
use tracing::warn;

use super::facts;
use super::omnia_data::OmniaData;
use crate::omnia::arrange::ChatRow;
use crate::omnia::message_times::{MessageTimes, NO_MESSAGE};
use crate::omnia::network::Network;
use crate::omnia::room_list_order::counts_for_chat_order;

/// How many pages of a timeline a lookup reads before giving up (like the phone).
const MAX_PAGES: usize = 5;
const PAGE_EVENTS: u16 = 40;
/// How long lookups wait for the server's room map to be read, so they only look up chats it doesn't know.
const ROOM_MAP_WAIT: Duration = Duration::from_secs(30);
/// How long new times gather before the file is rewritten: the list is arranged up to five times a second while messages
/// arrive. Times lost by quitting in between are found again (see [`KeptMessageTimes::fill_in`]).
const SAVE_DELAY: Duration = Duration::from_secs(2);

pub struct KeptMessageTimes {
    times: Mutex<MessageTimes>,
    path: PathBuf,
    /// Woken when there are times to save.
    unsaved: tokio::sync::Notify,
    requested: Mutex<HashSet<String>>,
    lookups: tokio::sync::mpsc::UnboundedSender<String>,
    lookups_rx: Mutex<Option<tokio::sync::mpsc::UnboundedReceiver<String>>>,
}

impl KeptMessageTimes {
    pub fn load() -> Self {
        let path = super::store::sdk_store_dir().join("message_times.json");
        let saved = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<HashMap<String, i64>>(&bytes).ok());
        // Times kept by an older version can be an edit's: dropped once, found again from the server's room map and
        // the chats' latest events.
        let (times, dropped) = saved.map(MessageTimes::from_saved).unwrap_or_default();
        let (lookups, lookups_rx) = tokio::sync::mpsc::unbounded_channel();
        let kept = Self {
            times: Mutex::new(times),
            path,
            unsaved: Default::default(),
            requested: Default::default(),
            lookups,
            lookups_rx: Mutex::new(Some(lookups_rx)),
        };
        if dropped {
            kept.save();
        }
        kept
    }

    /// Fills in the rows' message times (see [`MessageTimes::fill_in`]), has new ones saved and asks for lookups of the
    /// chats nobody knows.
    pub fn fill_in(&self, rows: &mut [ChatRow], data: &OmniaData) {
        let room_map = data.rooms.get();
        let (changed, unknown) = self.times.lock().unwrap_or_else(|e| e.into_inner()).fill_in(rows, &room_map);
        if changed {
            self.unsaved.notify_one();
        }
        let mut requested = self.requested.lock().unwrap_or_else(|e| e.into_inner());
        for room in unknown {
            if requested.insert(room.clone()) {
                let _ = self.lookups.send(room);
            }
        }
    }

    /// Saves new times, at most once every [`SAVE_DELAY`].
    pub async fn run_saves(self: Arc<Self>) {
        loop {
            self.unsaved.notified().await;
            tokio::time::sleep(SAVE_DELAY).await;
            self.save();
        }
    }

    fn save(&self) {
        let json = serde_json::to_vec(&self.times.lock().unwrap_or_else(|e| e.into_inner()).to_saved()).unwrap_or_default();
        if let Err(e) = std::fs::write(&self.path, json) {
            warn!("Couldn't keep the chats' message times: {e}");
        }
    }

    /// Looks up the requested chats' latest message, one at a time, and re-arranges the list when one is found.
    pub async fn run_lookups(self: Arc<Self>, client: Client, data: Arc<OmniaData>) {
        let Some(mut lookups) = self.lookups_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        // The server's times first, so only the chats it doesn't know are looked up.
        let started = tokio::time::Instant::now();
        while !data.rooms.is_loaded() && started.elapsed() < ROOM_MAP_WAIT {
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        while let Some(room) = lookups.recv().await {
            if data.rooms.get().get(&room).is_some() {
                continue;
            }
            match latest_message_time(&client, &room).await {
                Ok(Some(time)) => {
                    let changed = self.times.lock().unwrap_or_else(|e| e.into_inner()).record(&room, time);
                    if changed {
                        self.unsaved.notify_one();
                        data.list_changed.notify_one();
                    }
                }
                Ok(None) => {}
                Err(e) => warn!("Couldn't find the latest message of {room}: {e:#}"),
            }
        }
    }
}

/// When `room_id`'s latest message was sent, looking back a few pages; [`NO_MESSAGE`] if it has none, `None` if
/// none was found in those pages.
async fn latest_message_time(client: &Client, room_id: &str) -> Result<Option<i64>> {
    let room_id = <&RoomId>::try_from(room_id).context("a room ID")?;
    let Some(room) = client.get_room(room_id) else { return Ok(None) };
    let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
    let is_bridge_bot_chat = !heroes.is_empty() && heroes.iter().all(|h| Network::is_bridge_bot(h));
    let timeline = room.timeline().await.context("opening the timeline")?;
    for _ in 0..MAX_PAGES {
        let items = timeline.items().await;
        let found = items.iter().rev().filter_map(|i| i.as_event()).find(|e| {
            counts_for_chat_order(e.sender().as_str(), &facts::content(e.content()), is_bridge_bot_chat)
        });
        if let Some(event) = found {
            return Ok(Some(i64::from(event.timestamp().0)));
        }
        if timeline.paginate_backwards(PAGE_EVENTS).await.context("loading older messages")? {
            return Ok(Some(NO_MESSAGE));
        }
    }
    Ok(None)
}
