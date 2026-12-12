//! Which chats the user has written in, asked of the homeserver and kept on this computer (`sent_in.json` in the SDK's
//! store folder, so it goes with the session). Only chats whose latest message looks like a verification code are asked
//! about, once each (a "no" again after a newer event). See [`crate::omnia::sent_in`] for the rules.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use matrix_sdk::Client;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tracing::{debug, warn};

use crate::omnia::arrange::ChatRow;
use crate::omnia::sent_in::SentIn;
use crate::omnia::verification_codes::code_in;
use crate::server::{ServerApi, read_json, segment};

/// How long a lookup that failed (the server down) waits before the chat is asked about again.
const RETRY_AFTER: Duration = Duration::from_secs(120);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// What counts as having written in a chat.
const MESSAGE_TYPES: [&str; 3] = ["m.room.message", "m.room.encrypted", "m.sticker"];

type LookupTx = tokio::sync::mpsc::UnboundedSender<(String, Option<i64>)>;
type LookupRx = tokio::sync::mpsc::UnboundedReceiver<(String, Option<i64>)>;

pub struct KeptSentIn {
    state: Mutex<State>,
    path: PathBuf,
    lookups: LookupTx,
    lookups_rx: Mutex<Option<LookupRx>>,
}

#[derive(Default)]
struct State {
    sent_in: SentIn,
    /// Chats being looked up.
    requested: HashSet<String>,
    /// Chats whose lookup failed, and when.
    failed: HashMap<String, Instant>,
}

impl KeptSentIn {
    pub fn load() -> Self {
        let path = super::store::sdk_store_dir().join("sent_in.json");
        let answers = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<HashMap<String, i64>>(&bytes).ok())
            .unwrap_or_default();
        let (lookups, lookups_rx) = tokio::sync::mpsc::unbounded_channel();
        Self {
            state: Mutex::new(State { sent_in: SentIn::from_answers(answers), ..State::default() }),
            path,
            lookups,
            lookups_rx: Mutex::new(Some(lookups_rx)),
        }
    }

    /// The rooms the user has sent a message in, as far as known.
    pub fn sent_rooms(&self) -> HashSet<String> {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).sent_in.sent_rooms()
    }

    /// Asks (in the background) about the chats whose latest message is a code and that aren't known yet.
    pub fn ask_about(&self, rows: &[ChatRow]) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        for row in rows {
            let is_code = !row.invited && row.preview.as_ref().is_some_and(|p| code_in(&p.text).is_some());
            if !is_code || !state.sent_in.needs_lookup(&row.room_id, row.latest_message) || state.requested.contains(&row.room_id) {
                continue;
            }
            if state.failed.get(&row.room_id).is_some_and(|at| at.elapsed() < RETRY_AFTER) {
                continue;
            }
            state.requested.insert(row.room_id.clone());
            let _ = self.lookups.send((row.room_id.clone(), row.latest_message));
        }
    }

    fn save(&self, answers: &HashMap<String, i64>) {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&self.path, serde_json::to_vec(answers).unwrap_or_default())
        };
        if let Err(e) = write() {
            warn!("Couldn't keep which chats you've written in: {e}");
        }
    }

    /// Looks up the requested chats one at a time and wakes `changed` (the chat list arranges again) when the user
    /// turns out to have written in one.
    pub async fn run_lookups(self: std::sync::Arc<Self>, client: Client, changed: std::sync::Arc<Notify>) {
        let Some(mut lookups) = self.lookups_rx.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        while let Some((room, latest)) = lookups.recv().await {
            let answer = user_sent_in(&client, &room).await;
            let (new_yes, answers) = {
                let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
                state.requested.remove(&room);
                match answer {
                    Ok(sent) => {
                        state.failed.remove(&room);
                        let new_yes = state.sent_in.record(&room, sent, latest);
                        (new_yes, Some(state.sent_in.answers().clone()))
                    }
                    Err(e) => {
                        warn!("Couldn't find whether you wrote in {room}: {e:#}");
                        state.failed.insert(room.clone(), Instant::now());
                        (false, None)
                    }
                }
            };
            if let Some(answers) = answers {
                self.save(&answers);
            }
            if new_yes {
                debug!("{room} isn't a code chat: you've written in it");
                changed.notify_one();
            }
        }
    }
}

/// Whether the user has sent a message in `room`: the homeserver's `/messages` filtered to the user as the sender,
/// newest first, one event (so the server searches the whole history).
async fn user_sent_in(client: &Client, room: &str) -> Result<bool> {
    let me = client.user_id().context("not signed in")?;
    let filter = json!({"senders": [me.as_str()], "types": MESSAGE_TYPES, "lazy_load_members": true});
    let path = format!("client/v3/rooms/{}/messages?dir=b&limit=1&filter={}", segment(room), segment(&filter.to_string()));
    let api = ServerApi::new(client)?;
    let response = tokio::time::timeout(REQUEST_TIMEOUT, api.request(reqwest::Method::GET, &api.matrix_url(&path)).send())
        .await
        .context("took too long")?
        .context("reaching the homeserver")?;
    let answer: Value = read_json(response).await?;
    match answer.get("chunk") {
        Some(Value::Array(events)) => Ok(!events.is_empty()),
        _ => bail!("the server's answer has no chunk"),
    }
}
