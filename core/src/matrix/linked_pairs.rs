//! Telegram channels and their discussion groups (omnia-server's `/linked_pairs`): the chat list shows a bridged
//! channel and its group as one entry, the channel. Port of the phone's `refreshLinkedPairs`.
//!
//! Not account data, but kept live like it: read from the server at the first fetch, on every timed poll and when the
//! server ppokes [`KEY`]. The pairs are kept on disk so the list is right at the next start, before the server
//! has answered.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use matrix_sdk::Client;
use serde_json::{Value, json};
use tokio::sync::Notify;
use tracing::{debug, warn};

use super::account_data::AnyStore;
use super::store::data_dir;
use crate::events::Sink;
use crate::omnia::telegram_extras::parse_linked_pairs;
use crate::server::ServerApi;

/// What the server's poke names (the phone's `TELEGRAM_PAIRS_KEY`).
pub const KEY: &str = "omnia.telegram_pairs";

fn file() -> PathBuf {
    data_dir().join("telegram_pairs.json")
}

/// The bridged discussion groups' rooms, each to its channel's room.
pub struct LinkedPairs {
    groups: Mutex<HashMap<String, String>>,
    /// Woken when the pairs change, so the chat list is arranged again.
    changed: Arc<Notify>,
}

impl LinkedPairs {
    /// The pairs kept on disk (none if there aren't any).
    pub fn load(changed: Arc<Notify>) -> Self {
        let kept = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        Self { groups: Mutex::new(kept.map(|k| parse_linked_pairs(&k)).unwrap_or_default()), changed }
    }

    /// Group room to channel room.
    pub fn groups(&self) -> HashMap<String, String> {
        self.groups.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Takes in a `/linked_pairs` answer: if the pairs differ, keeps them on disk and arranges the list again.
    fn take(&self, answer: &Value) {
        let pairs = parse_linked_pairs(answer);
        {
            let mut groups = self.groups.lock().unwrap_or_else(|e| e.into_inner());
            if *groups == pairs {
                return;
            }
            *groups = pairs.clone();
        }
        save(&pairs);
        self.changed.notify_one();
    }

    /// Asks the server for the pairs. A failure (the service not set up, Telegram down) keeps the old pairs.
    pub async fn refresh(&self, client: &Client) {
        let answer: Result<Value> = async {
            let api = ServerApi::new(client)?;
            tokio::time::timeout(Duration::from_secs(30), api.post_json("telegram-reactions/linked_pairs", &json!({})))
                .await
                .map_err(|_| anyhow::anyhow!("took too long"))?
        }
        .await;
        match answer {
            Ok(answer) => self.take(&answer),
            Err(e) => debug!("No linked Telegram pairs: {e:#}"),
        }
    }
}

fn save(pairs: &HashMap<String, String>) {
    let path = file();
    let list: Vec<Value> = pairs.iter().map(|(group, channel)| json!({"channel": channel, "group": group})).collect();
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, json!({"pairs": list}).to_string())?;
        std::fs::rename(&temp, &path)
    };
    if let Err(e) = write() {
        warn!("Couldn't keep the linked Telegram chats on disk: {e}");
    }
}

impl AnyStore for LinkedPairs {
    fn event_type(&self) -> String {
        KEY.to_owned()
    }
    // Read from the server only (the local copy was loaded at the start).
    fn refresh_boxed<'a>(&'a self, _client: &'a Client, _sink: &'a Sink) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn fetch_boxed<'a>(&'a self, client: &'a Client, _sink: &'a Sink) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.refresh(client).await;
            Ok(())
        })
    }
    fn emit_current(&self, _sink: &Sink) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_pairs_replace_the_old_and_wake_the_list_once() {
        let changed = Arc::new(Notify::new());
        let pairs = LinkedPairs { groups: Default::default(), changed: changed.clone() };
        // `take` keeps files; point them at a scratch folder.
        let dir = std::env::temp_dir().join(format!("omnia-pairs-test-{}", std::process::id()));
        // SAFETY: only this test sets the variable.
        unsafe { std::env::set_var("OMNIA_DATA_DIR", &dir) };
        pairs.take(&json!({"pairs": [{"channel": "!c", "group": "!g"}]}));
        assert_eq!(pairs.groups()["!g"], "!c");
        assert!(file().exists());
        let reloaded = LinkedPairs::load(changed);
        assert_eq!(reloaded.groups()["!g"], "!c");
        pairs.take(&json!({"pairs": []}));
        assert!(pairs.groups().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
