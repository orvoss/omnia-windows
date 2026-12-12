//! Whether chats show the messages omnia normally doesn't, one toggle in the chat's ⋮ menu for every chat, kept on
//! this computer by the UI (port of omnia-android's `OmniaMessageVisibility`). When on:
//!
//! - others' deleted messages are shown from their kept copy; off, they show as "Message removed";
//! - what [`super::bridge_noise::is_bridge_housekeeping`] leaves out of chats (joins, connection notices, profile
//!   changes bridges copy) and ads are shown too. Chat previews, search and notifications still leave them out.
//!
//! Off by default. The UI tells the core its saved choice at start-up and when it changes.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};

static SHOW: AtomicBool = AtomicBool::new(false);
static CHANGES: LazyLock<tokio::sync::watch::Sender<u64>> = LazyLock::new(|| tokio::sync::watch::channel(0).0);

/// Whether deleted and hidden messages are shown.
pub fn shown() -> bool {
    SHOW.load(Ordering::Relaxed)
}

/// Sets the choice; open chats arrange themselves again.
pub fn set_shown(show: bool) {
    if SHOW.swap(show, Ordering::Relaxed) != show {
        CHANGES.send_modify(|n| *n += 1);
    }
}

/// Changes when the choice does.
pub fn changes() -> tokio::sync::watch::Receiver<u64> {
    CHANGES.subscribe()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_until_turned_on_and_a_change_is_announced_once() {
        let mut changes = changes();
        assert!(!shown());
        set_shown(true);
        assert!(shown());
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();
        set_shown(true);
        assert!(!changes.has_changed().unwrap());
        set_shown(false);
        assert!(!shown());
    }
}
