//! Who is typing in the chats the list shows (omnia-android's `OmniaChatListTyping`): "typing…" in place of a row's
//! preview. The UI says which rooms are on screen (the visible rows, a merged chat's other rooms and the pinned
//! chats); the core watches those rooms' typing notices and sends everyone typing, as the server only passes typing on
//! for rooms in the sync anyway.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use matrix_sdk::{Client, Room, ruma::RoomId};
use tokio::task::JoinHandle;

use crate::events::{CoreEvent, Sink};
use crate::omnia::display_names;
use crate::omnia::network::Network;

/// The list subscribes to about 20 rooms; more than this would be a bug, not a long list.
const MAX_WATCHED: usize = 60;

/// Who is typing by room (names; bridge bots left out), only rooms where someone is.
type Typing = BTreeMap<String, Vec<String>>;

#[derive(Default)]
pub struct ListTyping {
    watches: Mutex<HashMap<String, JoinHandle<()>>>,
    typing: Arc<Mutex<Typing>>,
}

impl ListTyping {
    /// Watches `rooms` from now on, and no others. Tells the UI when someone stops being watched while typing.
    pub fn watch(&self, client: &Client, sink: &Sink, rooms: &[String]) {
        let mut wanted: Vec<&String> = Vec::new();
        for room in rooms.iter().take(MAX_WATCHED) {
            if !wanted.contains(&room) {
                wanted.push(room);
            }
        }
        let mut watches = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        let gone: Vec<String> = watches.keys().filter(|room| !wanted.contains(room)).cloned().collect();
        let mut changed = false;
        for room in gone {
            if let Some(task) = watches.remove(&room) {
                task.abort();
            }
            changed |= self.typing.lock().unwrap_or_else(|e| e.into_inner()).remove(&room).is_some();
        }
        for room in wanted {
            if watches.contains_key(room) {
                continue;
            }
            let Some(joined) = RoomId::parse(room).ok().and_then(|id| client.get_room(&id)) else { continue };
            let task = tokio::spawn(run(joined, room.clone(), self.typing.clone(), sink.clone()));
            watches.insert(room.clone(), task);
        }
        drop(watches);
        if changed {
            sink(CoreEvent::ListTyping { typing: self.typing.lock().unwrap_or_else(|e| e.into_inner()).clone() });
        }
    }
}

impl Drop for ListTyping {
    fn drop(&mut self) {
        for task in self.watches.lock().unwrap_or_else(|e| e.into_inner()).values() {
            task.abort();
        }
    }
}

async fn run(room: Room, id: String, typing: Arc<Mutex<Typing>>, sink: Sink) {
    let (_guard, mut notices) = room.subscribe_to_typing_notifications();
    while let Ok(users) = notices.recv().await {
        let mut names = Vec::new();
        for user in users.iter().filter(|u| !Network::is_bridge_bot(u.as_str())) {
            let name = match room.get_member_no_sync(user).await {
                Ok(Some(member)) => member.display_name().map(str::to_owned).unwrap_or_else(|| user.localpart().to_owned()),
                _ => user.localpart().to_owned(),
            };
            names.push(display_names::clean(&name));
        }
        let all = {
            let mut typing = typing.lock().unwrap_or_else(|e| e.into_inner());
            let before = typing.clone();
            if names.is_empty() {
                typing.remove(&id);
            } else {
                typing.insert(id.clone(), names);
            }
            (*typing != before).then(|| typing.clone())
        };
        if let Some(typing) = all {
            sink(CoreEvent::ListTyping { typing });
        }
    }
}
