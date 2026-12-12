//! Send later: messages sent at a set time. Port of omnia-android's `WorkManagerOmniaMessageScheduler`.
//!
//! In an unencrypted chat the message goes to the server at once as a Synapse delayed event (MSC4140), which sends it
//! when it's due even with this PC off. In an encrypted chat (or when the server refuses) the app keeps it in
//! `send_later.json` in its data directory and a task of the session sends it at its time, or at the next start if it
//! came due while the app was closed. The server's list is shared with the phone and read from `delayed_events`.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::Client;
use matrix_sdk::ruma::{
    OwnedEventId, RoomId,
    events::{
        relation::Reply,
        room::message::{Relation, RoomMessageEventContent},
    },
};
use reqwest::Method;
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify};
use tracing::{debug, warn};

use super::Omnia;
use super::account_data::now_ms;
use super::store::data_dir;
use crate::events::{CoreEvent, Sink};
use crate::omnia::send_later::{self as logic, Scheduled};
use crate::server::{HttpStatus, ServerApi, read_json};

/// The server's list is read again this often while the app runs (it's also read at the start, when a chat opens, and
/// after every change made here).
const REFRESH_EVERY: Duration = Duration::from_secs(120);
/// Synapse wants a delay; one already due goes out a second later.
const MIN_SERVER_DELAY_MS: i64 = 1_000;

/// The scheduled messages of the session: the server's and the app's own, soonest first.
pub struct Scheduler {
    list: std::sync::Mutex<Vec<Scheduled>>,
    /// Woken when the list changes, so the chat list's Send later view is arranged again.
    list_changed: Arc<Notify>,
    /// Woken when the list changes, so the task works out its next wake-up again.
    wake: Notify,
    /// Held while the server or the app's own messages are being changed, so a refresh doesn't meet a message that is
    /// half scheduled, and a message isn't sent twice.
    busy: Mutex<()>,
}

fn local_file() -> PathBuf {
    data_dir().join("send_later.json")
}

impl Scheduler {
    pub fn new(list_changed: Arc<Notify>) -> Self {
        Self { list: Default::default(), list_changed, wake: Notify::new(), busy: Mutex::new(()) }
    }

    pub fn list(&self) -> Vec<Scheduled> {
        self.list.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Each chat's soonest scheduled time, for the Send later view.
    pub fn soonest_by_room(&self) -> std::collections::HashMap<String, i64> {
        logic::soonest_by_room(&self.list.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Sends the list to the UI.
    pub fn emit_current(&self, sink: &Sink) {
        sink(CoreEvent::SendLater { scheduled: self.list() });
    }

    /// Changes the list with `change`; if it did change, keeps the app's own messages on disk and tells the UI, the
    /// chat list and the task.
    fn update(&self, client: &Client, sink: &Sink, change: impl FnOnce(&[Scheduled]) -> Vec<Scheduled>) {
        let mut list = self.list.lock().unwrap_or_else(|e| e.into_inner());
        let new = change(&list);
        if new == *list {
            return;
        }
        let own_changed = logic::write_local("", &new) != logic::write_local("", &list);
        *list = new;
        if own_changed {
            let user = client.user_id().map(|u| u.to_string()).unwrap_or_default();
            save_local(&logic::write_local(&user, &list));
        }
        sink(CoreEvent::SendLater { scheduled: list.clone() });
        drop(list);
        self.list_changed.notify_one();
        self.wake.notify_one();
    }

    /// Takes in the messages the app kept before it closed.
    fn load(&self, client: &Client, sink: &Sink) {
        let user = client.user_id().map(|u| u.to_string()).unwrap_or_default();
        let file = std::fs::read_to_string(local_file()).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let kept = file.map(|f| logic::read_local(&user, &f)).unwrap_or_default();
        self.update(client, sink, |list| {
            let mut all = list.to_vec();
            all.extend(kept);
            all.sort_by_key(|s| s.at);
            all
        });
        // Even when nothing came in, the UI gets a first (empty) list.
        self.emit_current(sink);
    }

    /// Brings in the server's list: messages it holds (scheduled from any device) are added, and those it no longer
    /// holds are dropped. A server without delayed events, or one that can't be reached, changes nothing.
    pub async fn refresh(&self, client: &Client, sink: &Sink) {
        let _busy = self.busy.lock().await;
        self.refresh_locked(client, sink).await;
    }

    async fn refresh_locked(&self, client: &Client, sink: &Sink) {
        match read_server_list(client).await {
            // Only a good answer may drop anything from the list.
            Ok(server) => self.update(client, sink, |list| logic::merge_server(list, server)),
            Err(e) => debug!("Couldn't read the server's scheduled messages: {e:#}"),
        }
    }

    /// Schedules `body` for `room_id` at `at` (ms), as a reply to `reply_to` (an event id) if given.
    pub async fn schedule(
        &self,
        client: &Client,
        sink: &Sink,
        room_id: &str,
        body: &str,
        at: i64,
        reply_to: Option<&str>,
    ) -> Result<()> {
        let body = body.trim();
        if body.is_empty() {
            bail!("Write a message to schedule");
        }
        let room_id = RoomId::parse(room_id).context("bad room id")?;
        let room = client.get_room(&room_id).ok_or_else(|| anyhow!("Unknown chat"))?;
        if let Some(reply) = reply_to {
            OwnedEventId::try_from(reply).context("bad event id")?;
        }
        let mut message = Scheduled {
            id: uuid::Uuid::new_v4().to_string(),
            room_id: room_id.to_string(),
            body: body.to_owned(),
            at,
            reply_to: reply_to.map(str::to_owned),
            delay_id: None,
        };
        // Whether the server can hold it: an unencrypted chat. Anything else (or not knowing) is kept here.
        let unencrypted = matches!(room.latest_encryption_state().await, Ok(s) if !s.is_encrypted() && !s.is_unknown());
        let _busy = self.busy.lock().await;
        if unencrypted {
            match send_delayed(client, &message).await {
                Ok(delay_id) => message.delay_id = Some(delay_id),
                Err(e) => warn!("The server can't hold a scheduled message; the app will send it: {e:#}"),
            }
        }
        self.update(client, sink, |list| {
            let mut all = list.to_vec();
            all.push(message);
            all.sort_by_key(|s| s.at);
            all
        });
        Ok(())
    }

    /// Cancels a scheduled message: on the server if it holds it.
    pub async fn cancel(&self, client: &Client, sink: &Sink, id: &str) -> Result<()> {
        let _busy = self.busy.lock().await;
        let Some(message) = self.list().into_iter().find(|s| s.id == id) else { return Ok(()) };
        if let Some(delay_id) = &message.delay_id {
            // A message the server has already sent or forgotten is gone from the list all the same.
            match manage_delayed(client, delay_id, "cancel").await {
                Err(e) if !is_status(&e, 404) => return Err(e.context("cancelling the scheduled message")),
                _ => {}
            }
        }
        self.update(client, sink, |list| list.iter().filter(|s| s.id != id).cloned().collect());
        Ok(())
    }

    /// Sends a scheduled message now instead of at its time.
    pub async fn send_now(&self, client: &Client, sink: &Sink, id: &str) -> Result<()> {
        let _busy = self.busy.lock().await;
        let Some(message) = self.list().into_iter().find(|s| s.id == id) else { return Ok(()) };
        match &message.delay_id {
            Some(delay_id) => match manage_delayed(client, delay_id, "send").await {
                Err(e) if !is_status(&e, 404) => return Err(e.context("sending the scheduled message")),
                _ => {}
            },
            None => send_local(client, &message).await?,
        }
        self.update(client, sink, |list| list.iter().filter(|s| s.id != id).cloned().collect());
        Ok(())
    }

    /// The session's task: sends the app's own messages when they're due (also the ones that came due while the app
    /// was closed), lets go of server-held ones once the server has sent them, and reads the server's list now and
    /// then.
    pub async fn run(self: Arc<Self>, client: Client, sink: Sink) {
        self.load(&client, &sink);
        let mut next_refresh = tokio::time::Instant::now();
        loop {
            let now = now_ms();
            {
                let _busy = self.busy.lock().await;
                self.update(&client, &sink, |list| logic::drop_sent(list, now));
                if tokio::time::Instant::now() >= next_refresh {
                    self.refresh_locked(&client, &sink).await;
                    next_refresh = tokio::time::Instant::now() + REFRESH_EVERY;
                }
                for message in logic::due_local(&self.list(), now) {
                    match send_local(&client, &message).await {
                        Ok(()) => self.update(&client, &sink, |list| list.iter().filter(|s| s.id != message.id).cloned().collect()),
                        Err(e) => warn!("Couldn't send a scheduled message yet: {e:#}"),
                    }
                }
            }
            let until_wake = logic::next_wake(&self.list(), now_ms())
                .map_or(REFRESH_EVERY, |at| Duration::from_millis((at - now_ms()).max(0) as u64));
            let sleep_until = (tokio::time::Instant::now() + until_wake).min(next_refresh);
            tokio::select! {
                () = tokio::time::sleep_until(sleep_until) => {}
                () = self.wake.notified() => {}
            }
        }
    }
}

fn save_local(file: &Value) {
    let path = local_file();
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, file.to_string())?;
        std::fs::rename(&temp, &path)
    };
    if let Err(e) = write() {
        warn!("Couldn't keep the scheduled messages on disk: {e}");
    }
}

/// The text message to send: Markdown is formatted, and a reply answers `reply_to`.
fn message_content(message: &Scheduled) -> Result<RoomMessageEventContent> {
    let mut content = RoomMessageEventContent::text_markdown(&message.body);
    if let Some(reply) = &message.reply_to {
        let event_id = OwnedEventId::try_from(reply.as_str()).context("bad event id")?;
        content.relates_to = Some(Relation::Reply(Reply::with_event_id(event_id)));
    }
    Ok(content)
}

/// Sends `message` from the app, through the SDK's send queue (which encrypts it and sends it when there's a
/// connection).
async fn send_local(client: &Client, message: &Scheduled) -> Result<()> {
    let room_id = RoomId::parse(&message.room_id).context("bad room id")?;
    let room = client.get_room(&room_id).ok_or_else(|| anyhow!("Unknown chat"))?;
    room.send_queue().send(message_content(message)?.into()).await.context("sending")?;
    Ok(())
}

/// Hands `message` to the server as a delayed event; its delay ID.
async fn send_delayed(client: &Client, message: &Scheduled) -> Result<String> {
    let api = ServerApi::new(client)?;
    let mut content = serde_json::to_value(message_content(message)?)?;
    if let Some(fields) = content.as_object_mut() {
        fields.entry("m.mentions").or_insert_with(|| json!({}));
    }
    let delay = (message.at - now_ms()).max(MIN_SERVER_DELAY_MS);
    let url = format!(
        "{}?org.matrix.msc4140.delay={delay}",
        api.matrix_url(&format!(
            "client/v3/rooms/{}/send/m.room.message/{}",
            encode(&message.room_id),
            encode(&format!("omnia-later-{}", message.id))
        ))
    );
    let response = api.request(Method::PUT, &url).json(&content).send().await.context("reaching omnia's server")?;
    let answer: Value = read_json(response).await?;
    answer.get("delay_id").and_then(Value::as_str).map(str::to_owned).ok_or_else(|| anyhow!("no delay_id"))
}

/// Does `action` (`cancel` or `send`) to the server's delayed event. MSC4140 changed the endpoint between its
/// versions (an `action` in the body, or the action in the path), so the other form is tried when the server
/// doesn't know the first.
async fn manage_delayed(client: &Client, delay_id: &str, action: &str) -> Result<()> {
    let api = ServerApi::new(client)?;
    let base = api.matrix_url(&format!("client/unstable/org.matrix.msc4140/delayed_events/{}", encode(delay_id)));
    let post = |url: String, body: Value| {
        let api = api.clone();
        async move {
            let response = api.request(Method::POST, &url).json(&body).send().await.context("reaching omnia's server")?;
            read_json::<Value>(response).await.map(|_| ())
        }
    };
    match post(base.clone(), json!({"action": action})).await {
        Err(e) if is_status(&e, 400) || is_status(&e, 404) || is_status(&e, 405) => {
            post(format!("{base}/{action}"), json!({})).await.or(Err(e))
        }
        other => other,
    }
}

/// The server's delayed events, as scheduled messages.
async fn read_server_list(client: &Client) -> Result<Vec<Scheduled>> {
    let api = ServerApi::new(client)?;
    let url = api.matrix_url("client/unstable/org.matrix.msc4140/delayed_events");
    let response = api.request(Method::GET, &url).send().await.context("reaching omnia's server")?;
    let answer: Value = read_json(response).await?;
    logic::parse_server(&answer).ok_or_else(|| anyhow!("the server's answer isn't a list"))
}

fn is_status(e: &anyhow::Error, code: u16) -> bool {
    e.downcast_ref::<HttpStatus>().is_some_and(|s| s.0 == code)
}

use crate::server::segment as encode;

impl Omnia {
    /// Schedules a message for a chat at `at` (ms since the epoch), as a reply to `reply_to` (an event id) if given.
    pub async fn schedule_message(&self, room_id: &str, body: &str, at: i64, reply_to: Option<&str>) -> Result<()> {
        self.data.send_later.schedule(&self.client, &self.sink, room_id, body, at, reply_to).await
    }

    /// Cancels a scheduled message.
    pub async fn cancel_scheduled(&self, id: &str) -> Result<()> {
        self.data.send_later.cancel(&self.client, &self.sink, id).await
    }

    /// Sends a scheduled message now.
    pub async fn send_scheduled_now(&self, id: &str) -> Result<()> {
        self.data.send_later.send_now(&self.client, &self.sink, id).await
    }

    /// Reads the server's scheduled messages again (a chat was opened: others may have changed from another device).
    pub async fn refresh_scheduled(&self) {
        self.data.send_later.refresh(&self.client, &self.sink).await;
    }

    /// The scheduled messages, soonest first.
    pub fn scheduled_messages(&self) -> Vec<Scheduled> {
        self.data.send_later.list()
    }

    pub(super) fn spawn_send_later(&self) {
        self.spawn(self.data.send_later.clone().run(self.client.clone(), self.sink.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn ids_are_encoded_for_a_path() {
        assert_eq!(encode("!a:x.y"), "%21a%3Ax.y");
        assert_eq!(encode("$ev/ent+1"), "%24ev%2Fent%2B1");
        assert_eq!(encode("omnia-later-1_2~3"), "omnia-later-1_2~3");
    }
}
