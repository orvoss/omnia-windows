//! A merged chat opened as one chat (omnia-android's `MergedTimeline` and `OmniaMergedRoom`): the timelines of all its
//! rooms, interleaved by [`TimelineView`](super::timeline::TimelineView).
//!
//! Actions on a message (reply, react, edit, delete...) go to the room the message is in: the timeline gives each of
//! the other rooms' messages an id starting with its room id ([`merged_timeline::other_room_id`]). New messages go to
//! the room picked in the Send via bar, or else the room of the latest message, like Beeper; a reply goes to the
//! replied-to message's room, which then becomes the picked one, so the conversation carries on on that network.

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use matrix_sdk::ruma::OwnedEventId;
use matrix_sdk_ui::timeline::Timeline;
use serde::Serialize;

use super::Omnia;
use crate::events::{CoreEvent, Sink};
use crate::omnia::merged_timeline;
use crate::omnia::network::Network;

/// One of the open merged chat's rooms other than the one opened.
pub(super) struct OpenMember {
    pub room_id: String,
    pub timeline: Arc<Timeline>,
}

/// A room new messages of a merged chat can be sent to: the Send via bar's chips.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendViaOption {
    pub room_id: String,
    pub network: Option<Network>,
    pub name: String,
}

/// Where the open merged chat's new messages go.
pub(super) struct SendVia {
    pub room_id: String,
    pub generation: u64,
    pub options: Vec<SendViaOption>,
    /// The room picked in the bar, or by replying.
    chosen: Option<String>,
    /// The room of the latest loaded message.
    latest: Option<String>,
    /// The room of the newest message the other person sent: sending anywhere else asks first.
    latest_incoming: Option<String>,
    /// The rooms last told to the UI: the selected one and the other person's.
    shown: Option<(String, Option<String>)>,
}

impl SendVia {
    pub fn new(room_id: String, generation: u64, options: Vec<SendViaOption>) -> Self {
        SendVia { room_id, generation, options, chosen: None, latest: None, latest_incoming: None, shown: None }
    }

    /// The room new messages go to.
    pub fn selected(&self) -> String {
        self.chosen.clone().or_else(|| self.latest.clone()).unwrap_or_else(|| self.room_id.clone())
    }

    pub fn choose(&mut self, room_id: &str, sink: &Sink) {
        if self.options.iter().any(|o| o.room_id == room_id) {
            self.chosen = Some(room_id.to_owned());
        }
        self.tell(sink);
    }

    pub fn set_latest(&mut self, room_id: Option<String>, incoming: Option<String>, sink: &Sink) {
        if room_id.is_some() {
            self.latest = room_id;
        }
        if incoming.is_some() {
            self.latest_incoming = incoming;
        }
        self.tell(sink);
    }

    /// Tells the UI the options, the selected room and the other person's, if either room changed since it was last
    /// told.
    pub fn tell(&mut self, sink: &Sink) {
        let selected = self.selected();
        let told = (selected.clone(), self.latest_incoming.clone());
        if self.shown.as_ref() == Some(&told) {
            return;
        }
        self.shown = Some(told);
        sink(CoreEvent::SendVia {
            room_id: self.room_id.clone(),
            generation: self.generation,
            options: self.options.clone(),
            selected,
            latest_incoming: self.latest_incoming.clone(),
        });
    }
}

impl Omnia {
    /// Every timeline of the open chat `generation`, the opened room's first (one, unless it's a merged chat).
    pub(super) async fn open_timelines(&self, generation: u64) -> Result<Vec<Arc<Timeline>>> {
        {
            let open = self.open.lock().await;
            if let Some(o) = open.as_ref().filter(|o| o.generation == generation) {
                return Ok(std::iter::once(o.timeline.clone()).chain(o.others.iter().map(|m| m.timeline.clone())).collect());
            }
        }
        Ok(vec![self.open_timeline(generation).await?])
    }

    /// The timeline of the open chat's room `room_id` (one of a merged chat's other rooms), if it is one.
    pub(super) async fn member_timeline(&self, generation: u64, room_id: &str) -> Option<Arc<Timeline>> {
        let open = self.open.lock().await;
        let open = open.as_ref().filter(|o| o.generation == generation)?;
        open.others.iter().find(|m| m.room_id == room_id).map(|m| m.timeline.clone())
    }

    /// The timeline a new message of the open chat goes to: the replied-to message's room for a reply (which a merged
    /// chat then picks for the messages after it), else the room picked in the Send via bar, else the room of the
    /// latest message.
    pub(super) async fn send_timeline(&self, generation: u64, reply_to: Option<&str>) -> Result<Arc<Timeline>> {
        let open = self.open.lock().await;
        let Some(o) = open.as_ref().filter(|o| o.generation == generation && !o.others.is_empty()) else {
            drop(open);
            return self.open_timeline(generation).await;
        };
        let members = || std::iter::once((o.timeline.room().room_id().as_str(), &o.timeline)).chain(o.others.iter().map(|m| (m.room_id.as_str(), &m.timeline)));
        if let Some(event_id) = reply_to {
            let event_id = OwnedEventId::try_from(event_id).context("bad event id")?;
            for (room_id, timeline) in members() {
                if timeline.item_by_event_id(&event_id).await.is_some() {
                    o.send_via.lock().unwrap_or_else(|e| e.into_inner()).choose(room_id, &self.sink);
                    return Ok(timeline.clone());
                }
            }
        }
        let selected = o.send_via.lock().unwrap_or_else(|e| e.into_inner()).selected();
        Ok(members().find(|(room_id, _)| *room_id == selected).map_or_else(|| o.timeline.clone(), |(_, t)| t.clone()))
    }

    /// Picks the room of the open merged chat new messages go to (the Send via bar).
    pub async fn select_send_room(&self, generation: u64, room_id: &str) -> Result<()> {
        let open = self.open.lock().await;
        let open = open.as_ref().filter(|o| o.generation == generation).ok_or_else(|| anyhow!("That chat is no longer open"))?;
        open.send_via.lock().unwrap_or_else(|e| e.into_inner()).choose(room_id, &self.sink);
        Ok(())
    }

    /// The timeline and item for an id of the open chat's timeline, which for a merged chat's other rooms starts
    /// with the room id ([`merged_timeline::other_room_id`]).
    pub(super) async fn member_item_timeline(&self, generation: u64, id: &str) -> Result<Option<(Arc<Timeline>, String)>> {
        let Some((room_id, own_id)) = merged_timeline::split_id(id) else { return Ok(None) };
        let timeline = self.member_timeline(generation, room_id).await.ok_or_else(|| anyhow!("That message is no longer in the chat"))?;
        Ok(Some((timeline, own_id.to_owned())))
    }
}

/// Shared between the open chat and its timeline task, which updates the latest message's room.
pub(super) type SharedSendVia = Arc<Mutex<SendVia>>;

/// Who's typing in any of a merged chat's rooms (each room's latest list, combined), sent as one list.
pub(super) async fn run_typing(rooms: Vec<matrix_sdk::Room>, sink: Sink, room_id: String, generation: u64) {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<(usize, Vec<String>)>();
    let mut tasks = Vec::new();
    for (n, room) in rooms.into_iter().enumerate() {
        let tx = tx.clone();
        tasks.push(tokio::spawn(async move {
            let (_guard, mut typing) = room.subscribe_to_typing_notifications();
            while let Ok(users) = typing.recv().await {
                let mut names = Vec::new();
                for user in users.iter().filter(|u| !Network::is_bridge_bot(u.as_str())) {
                    let name = match room.get_member_no_sync(user).await {
                        Ok(Some(m)) => m.display_name().map(str::to_owned).unwrap_or_else(|| user.localpart().to_owned()),
                        _ => user.localpart().to_owned(),
                    };
                    names.push(crate::omnia::display_names::clean(&name));
                }
                if tx.send((n, names)).is_err() {
                    break;
                }
            }
        }));
    }
    drop(tx);
    // Stops the rooms' tasks when this one is aborted (the chat was closed).
    struct AbortOnDrop(Vec<tokio::task::JoinHandle<()>>);
    impl Drop for AbortOnDrop {
        fn drop(&mut self) {
            self.0.iter().for_each(tokio::task::JoinHandle::abort);
        }
    }
    let _tasks = AbortOnDrop(tasks);
    let mut by_room: Vec<Vec<String>> = Vec::new();
    while let Some((n, names)) = rx.recv().await {
        if by_room.len() <= n {
            by_room.resize(n + 1, Vec::new());
        }
        by_room[n] = names;
        let mut all: Vec<String> = Vec::new();
        for name in by_room.iter().flatten() {
            if !all.contains(name) {
                all.push(name.clone());
            }
        }
        sink(CoreEvent::Typing { room_id: room_id.clone(), generation, names: all });
    }
}

/// A room's network, from its creators and heroes (as the chat list finds it).
pub(super) async fn network_of(room: &matrix_sdk::Room) -> Option<Network> {
    let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
    let creators: Vec<String> = room.creators().unwrap_or_default().iter().map(|u| u.to_string()).collect();
    Network::of_room(&creators, &heroes)
}

/// A room's name, as the chat list shows it.
pub(super) fn name_of(room: &matrix_sdk::Room) -> String {
    crate::omnia::display_names::clean(&room.cached_display_name().map(|n| n.to_string()).unwrap_or_else(|| room.room_id().to_string()))
}
