//! Snoozes coming due: acts on what [`crate::omnia::arrange`] found (the phone's `handleSnooze` and `snoozeChanges`).
//!
//! A snooze that's due is brought back (the chat marked unread, the snooze `returned`); one that came back and has been
//! read, or that a new message ended early, is removed. Every device does this and the writes are checked against the
//! stored reminder, so two devices doing it at once change it once. It only happens while omnia runs (the toast still
//! comes on time, see [`super::notifications::run_reminders`]).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use matrix_sdk::{Client, ruma::RoomId};
use tracing::warn;

use super::account_data::now_ms;
use super::omnia_data::OmniaData;
use crate::events::Sink;
use crate::omnia::reminders::SnoozeAction;

/// How often the clock is looked at for a snooze that came due.
const TICK: Duration = Duration::from_secs(15);
/// How many acted-on snoozes are remembered, so each is only acted on once per change.
const REMEMBERED: usize = 100;

#[derive(Default)]
pub struct Snoozes {
    acted_on: Mutex<VecDeque<SnoozeAction>>,
}

impl Snoozes {
    /// Starts the actions the arranged list asked for, except the ones already started.
    pub fn act(self: &Arc<Self>, actions: &[SnoozeAction], client: &Client, sink: &Sink, data: &Arc<OmniaData>) {
        for action in actions {
            {
                let mut acted_on = self.acted_on.lock().unwrap_or_else(|e| e.into_inner());
                if acted_on.contains(action) {
                    continue;
                }
                acted_on.push_back(action.clone());
                if acted_on.len() > REMEMBERED {
                    acted_on.pop_front();
                }
            }
            let (this, action, client, sink, data) = (self.clone(), action.clone(), client.clone(), sink.clone(), data.clone());
            tokio::spawn(async move {
                if let Err(e) = perform(&action, &client, &sink, &data).await {
                    warn!("Couldn't update a snooze: {e:#}");
                    // A failure may be a passing one: the next arrange tries again.
                    this.acted_on.lock().unwrap_or_else(|e| e.into_inner()).retain(|a| a != &action);
                }
            });
        }
    }
}

async fn perform(action: &SnoozeAction, client: &Client, sink: &Sink, data: &OmniaData) -> anyhow::Result<()> {
    let now = now_ms();
    match action {
        SnoozeAction::End(reminder) | SnoozeAction::Finish(reminder) => {
            if data.reminders.get().reminders.get(&reminder.room_id) == Some(reminder) {
                data.reminders.update(client, sink, |r| r.remove_if_unchanged(&reminder.room_id, reminder, now)).await?;
            }
        }
        SnoozeAction::Return(reminder) => {
            // Marks the chat unread first; a failure there doesn't keep it from coming back.
            if let Ok(room_id) = <&RoomId>::try_from(reminder.room_id.as_str())
                && let Some(room) = client.get_room(room_id)
                && let Err(e) = room.set_unread_flag(true).await
            {
                warn!("Couldn't mark the snoozed chat unread: {e}");
            }
            if data.reminders.get().reminders.get(&reminder.room_id).is_some_and(|r| r.is_snooze() && !r.returned) {
                data.reminders.update(client, sink, |r| r.mark_returned(&reminder.room_id, now)).await?;
            }
        }
    }
    Ok(())
}

/// Wakes the chat list when a snooze comes due, so the chat comes back without waiting for another change.
pub async fn run_ticks(data: Arc<OmniaData>) {
    let mut last = now_ms();
    let mut tick = tokio::time::interval(TICK);
    loop {
        tick.tick().await;
        let now = now_ms();
        let came_due =
            data.reminders.get().reminders.values().any(|r| r.is_snooze() && !r.returned && r.at > last - TICK.as_millis() as i64 && r.at <= now);
        last = now;
        if came_due {
            data.list_changed.notify_one();
        }
    }
}
