//! Rooms this computer still has as joined that the user is no longer in.
//!
//! A room taken away on the server's side (purged, or the user removed by an admin) sends no leave through sync, so
//! the SDK's store keeps it as joined for good. Such rooms showed as chats frozen at their last message, sorted above
//! newer ones, as a second pinned circle next to the real chat, and with older messages that never load. The server's
//! room map lists every room the user is in, so a room the map doesn't have is asked about once a session (the user's
//! own membership event); one the server says the user isn't in is left out of the chat list and search.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use matrix_sdk::{
    Client,
    ruma::{
        OwnedRoomId,
        api::{client::state::get_state_event_for_key, error::ErrorKind},
        events::StateEventType,
    },
};
use serde_json::Value;
use tokio::sync::Notify;
use tracing::{info, warn};

use crate::omnia::arrange::ChatRow;
use crate::omnia::rooms::RoomMap;

#[derive(Default)]
pub struct GoneRooms {
    gone: Mutex<HashSet<String>>,
    asked: Mutex<HashSet<String>>,
    queue: Mutex<Vec<String>>,
    wake: Notify,
}

/// What the server says about the user in a room.
#[derive(Debug, PartialEq)]
enum Membership {
    In,
    NotIn,
    Unknown,
}

impl GoneRooms {
    /// `rows` without the rooms the user is no longer in.
    pub fn without_gone(&self, rows: Vec<ChatRow>) -> Vec<ChatRow> {
        let gone = self.gone.lock().unwrap_or_else(|e| e.into_inner());
        if gone.is_empty() {
            return rows;
        }
        rows.into_iter().filter(|r| !gone.contains(&r.room_id)).collect()
    }

    /// Asks about the rows' rooms the server's room map doesn't list (once each). Does nothing until the map is read:
    /// an empty map would make every room a question.
    pub fn ask_about(&self, rows: &[ChatRow], map: &RoomMap, map_loaded: bool) {
        if !map_loaded || map.0.is_empty() {
            return;
        }
        let mut asked = self.asked.lock().unwrap_or_else(|e| e.into_inner());
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        for row in rows {
            if map.get(&row.room_id).is_none() && asked.insert(row.room_id.clone()) {
                queue.push(row.room_id.clone());
            }
        }
        if !queue.is_empty() {
            self.wake.notify_one();
        }
    }

    /// Asks the server about the queued rooms, one at a time, and re-arranges the list when one turns out gone.
    pub async fn run(self: Arc<Self>, client: Client, list_changed: Arc<Notify>) {
        loop {
            let next = self.queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let Some(room_id) = next else {
                self.wake.notified().await;
                continue;
            };
            if membership(&client, &room_id).await == Membership::NotIn {
                info!("Not in {room_id} any more (the server says so): left out of the chat list");
                self.gone.lock().unwrap_or_else(|e| e.into_inner()).insert(room_id);
                list_changed.notify_one();
            }
        }
    }
}

/// Whether the user is in `room_id`, from their membership event on the server: a 403 means they aren't (and can't
/// see the room), a membership other than `join` that they left or were removed.
async fn membership(client: &Client, room_id: &str) -> Membership {
    let (Ok(room), Some(user)) = (OwnedRoomId::try_from(room_id), client.user_id()) else { return Membership::Unknown };
    let request = get_state_event_for_key::v3::Request::new(room, StateEventType::RoomMember, user.to_string());
    match client.send(request).await {
        Ok(response) => {
            let content: Value = serde_json::from_str(response.event_or_content.get()).unwrap_or_default();
            membership_of(&content)
        }
        Err(e) if matches!(e.client_api_error_kind(), Some(ErrorKind::Forbidden)) => Membership::NotIn,
        Err(e) => {
            warn!("Couldn't ask whether the user is still in {room_id}: {e}");
            Membership::Unknown
        }
    }
}

/// The membership in a member event's content (or the whole event, depending on the server).
fn membership_of(content: &Value) -> Membership {
    let membership = content.get("membership").or_else(|| content.get("content").and_then(|c| c.get("membership")));
    match membership.and_then(Value::as_str) {
        Some("join") => Membership::In,
        Some(_) => Membership::NotIn,
        None => Membership::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::omnia::rooms::RoomFacts;

    fn row(id: &str) -> ChatRow {
        ChatRow { id: id.to_owned(), room_id: id.to_owned(), ..ChatRow::default() }
    }

    fn map(ids: &[&str]) -> RoomMap {
        RoomMap(ids.iter().map(|id| ((*id).to_owned(), RoomFacts { network: None, last_message: None })).collect())
    }

    #[test]
    fn only_rooms_the_map_lacks_are_asked_about_once_the_map_is_read() {
        let gone = GoneRooms::default();
        let rows = [row("!a:x"), row("!b:x")];
        gone.ask_about(&rows, &map(&[]), true);
        gone.ask_about(&rows, &map(&["!a:x"]), false);
        assert!(gone.queue.lock().unwrap_or_else(|e| e.into_inner()).is_empty());
        gone.ask_about(&rows, &map(&["!a:x"]), true);
        gone.ask_about(&rows, &map(&["!a:x"]), true);
        assert_eq!(*gone.queue.lock().unwrap_or_else(|e| e.into_inner()), vec!["!b:x".to_owned()]);
    }

    #[test]
    fn gone_rooms_are_left_out() {
        let gone = GoneRooms::default();
        gone.gone.lock().unwrap_or_else(|e| e.into_inner()).insert("!b:x".to_owned());
        let ids: Vec<String> = gone.without_gone(vec![row("!a:x"), row("!b:x")]).into_iter().map(|r| r.room_id).collect();
        assert_eq!(ids, vec!["!a:x"]);
    }

    #[test]
    fn memberships_other_than_join_mean_not_in() {
        assert_eq!(membership_of(&json!({"membership": "join"})), Membership::In);
        assert_eq!(membership_of(&json!({"membership": "leave"})), Membership::NotIn);
        assert_eq!(membership_of(&json!({"content": {"membership": "ban"}})), Membership::NotIn);
        assert_eq!(membership_of(&json!({})), Membership::Unknown);
    }
}
