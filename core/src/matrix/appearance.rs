//! The colours and chat style on this computer, kept in step with the account's (`appearance`), like omnia-android's
//! `OmniaAppearance` and `OmniaAppearanceSync`.
//!
//! This computer keeps its own copy (`appearance.json` in the data folder), which is what the window shows, also before
//! signing in and while the server can't be reached. Whenever the account's copy is read, the newest `changed_at` wins:
//! a newer account copy is taken, a newer local one is written to the account.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use matrix_sdk::Client;
use tracing::warn;

use super::account_data::{Store, now_ms};
use crate::events::{CoreEvent, Sink};
use crate::omnia::appearance::{self, Appearance, Sync};

fn local_file() -> PathBuf {
    super::store::data_dir().join("appearance.json")
}

static LOCAL: Mutex<Option<Appearance>> = Mutex::new(None);

/// This computer's colours and chat style (omnia's defaults if it has none).
pub fn local() -> Appearance {
    let mut local = LOCAL.lock().unwrap_or_else(|e| e.into_inner());
    local
        .get_or_insert_with(|| {
            std::fs::read_to_string(local_file()).ok().and_then(|text| appearance::read_local(&text)).unwrap_or_default()
        })
        .clone()
}

fn save_local(settings: &Appearance) {
    *LOCAL.lock().unwrap_or_else(|e| e.into_inner()) = Some(settings.clone());
    let path = local_file();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, appearance::write_local(settings)) {
        warn!("Couldn't save the colours on this computer: {e}");
    }
}

/// Changes this computer's colours and chat style (now, so they win over other devices' older ones) and writes them
/// to the account.
pub async fn set(store: &Store<Appearance>, client: &Client, sink: &Sink, settings: Appearance) -> Result<()> {
    let settings = Appearance { changed_at: now_ms(), theme: appearance::read_theme(settings.theme.as_ref()), ..settings };
    save_local(&settings);
    sink(CoreEvent::Appearance { appearance: settings.clone() });
    store.update(client, sink, |a| *a = settings).await?;
    Ok(())
}

/// The newest `changed_at` wins between this computer's copy and the account's (once it has been read).
pub async fn reconcile(store: &Store<Appearance>, client: &Client, sink: &Sink) {
    if !store.is_loaded() {
        return;
    }
    let local = local();
    let remote = store.get();
    match appearance::decide(local.changed_at, Some(&remote)) {
        Sync::Adopt => {
            // A device that doesn't sync light or dark yet leaves it out: keep this computer's.
            let remote = Appearance { mode: remote.mode.or(local.mode), ..remote };
            save_local(&remote);
            sink(CoreEvent::Appearance { appearance: remote });
        }
        Sync::Upload => {
            if let Err(e) = store.update(client, sink, |a| *a = local).await {
                warn!("Couldn't sync the colours: {e:#}");
            }
        }
        Sync::Nothing => {}
    }
}

/// Reconciles now and whenever the account's copy changes, until dropped.
pub async fn run_sync(store: Arc<Store<Appearance>>, changed: Arc<tokio::sync::Notify>, client: Client, sink: Sink) {
    loop {
        reconcile(&store, &client, &sink).await;
        changed.notified().await;
    }
}
