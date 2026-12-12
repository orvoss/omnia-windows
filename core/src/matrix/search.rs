//! Message search (the phone's `GlobalSearchPresenter` with `withOmniaServerSearch`): the SDK's index of what this
//! computer has seen (encrypted chats too), then the server's `/search` results (every unencrypted chat's whole
//! history), leaving out messages both found. Pages from both; the end is reached when both have no more.
//!
//! Results leave out hidden chats, bridge housekeeping and Telegram ads, and carry the chat they open (omnia's name
//! and photo, its network, a merged chat's main room).

use std::collections::{HashMap, HashSet};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result, bail};
use futures_util::{Stream, StreamExt};
use matrix_sdk::deserialized_responses::TimelineEvent;
use matrix_sdk::ruma::OwnedRoomId;
use matrix_sdk::ruma::events::room::message::{Relation, RoomMessageEventContent};
use serde::Serialize;
use serde_json::Value;
use tracing::warn;

use super::Omnia;
use super::describe::{describe_message, strip_reply_fallback};
use crate::omnia::arrange::ChatRow;
use crate::omnia::bridge_noise::is_bridge_noise_notification;
use crate::omnia::display_names;
use crate::omnia::network::Network;
use crate::server::search as server;

/// One message found.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchResult {
    /// The chat to open: a merged chat's main room.
    pub chat_room_id: String,
    /// The message's own room.
    pub room_id: String,
    pub event_id: String,
    pub chat_name: String,
    pub chat_avatar: Option<String>,
    pub network: Option<Network>,
    pub is_dm: bool,
    pub sender_name: String,
    pub own: bool,
    /// One line of the message (a caption, or what kind of message it is).
    pub body: String,
    pub timestamp: i64,
}

/// A page of results. `search` names the search, for [`Omnia::search_more`]; `end`: there are no more.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub search: u64,
    pub results: Vec<SearchResult>,
    pub end: bool,
}

type LocalPages = Pin<Box<dyn Stream<Item = Vec<(OwnedRoomId, TimelineEvent)>> + Send>>;

/// Where a search looks: every chat (`None`, the search window) or one chat's rooms (its find bar). Each scope keeps
/// its own newest search, so searching every chat doesn't end the open chat's search, nor the other way round.
type Scope = Option<Vec<String>>;

/// How many chats' searches are kept besides every chat's; the least recently started go first.
const MAX_SCOPES: usize = 8;

/// Each scope's newest search, kept between its pages. A search is taken out while a page loads, so a new search
/// never waits for an old one's page (the server can take its time).
#[derive(Default)]
pub(super) struct Searches {
    newest: AtomicU64,
    scopes: std::sync::Mutex<HashMap<Scope, Slot>>,
}

struct Slot {
    /// The scope's newest search; an older one there has been forgotten.
    newest: u64,
    /// Its state between pages; `None` while a page loads, or once it's over.
    running: Option<Running>,
}

impl Searches {
    /// Starts a search in `scope`, forgetting the scope's last one (other scopes' stay). Returns its id.
    fn start(&self, scope: &Scope) -> u64 {
        let id = self.newest.fetch_add(1, Ordering::SeqCst) + 1;
        let mut scopes = self.scopes.lock().unwrap_or_else(|e| e.into_inner());
        scopes.insert(scope.clone(), Slot { newest: id, running: None });
        // Chats searched long ago go, except every chat's.
        while scopes.keys().filter(|s| s.is_some()).count() > MAX_SCOPES {
            let oldest = scopes.iter().filter(|(s, _)| s.is_some()).min_by_key(|(_, slot)| slot.newest).map(|(s, _)| s.clone());
            match oldest {
                Some(oldest) => scopes.remove(&oldest),
                None => break,
            };
        }
        id
    }

    /// Takes search `id` out for its next page, if it's still its scope's newest and no page of it is loading.
    fn take(&self, id: u64) -> Option<Running> {
        let mut scopes = self.scopes.lock().unwrap_or_else(|e| e.into_inner());
        scopes.values_mut().find(|slot| slot.newest == id).and_then(|slot| slot.running.take())
    }

    /// Keeps `running` for its next page, unless a newer search has started in its scope meanwhile.
    fn keep(&self, running: Running) {
        let mut scopes = self.scopes.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = scopes.get_mut(&running.rooms).filter(|slot| slot.newest == running.id) {
            slot.running = Some(running);
        }
    }
}

struct Running {
    id: u64,
    query: String,
    rooms: Option<Vec<String>>,
    local: Option<LocalPages>,
    /// `None` with `server_done` false: the first page hasn't been asked for.
    server_next: Option<String>,
    server_done: bool,
    seen: HashSet<String>,
}

/// What a found event is, read from its JSON (the SDK's decrypted event or the server's).
struct Hit {
    room_id: String,
    event_id: String,
    sender: String,
    timestamp: i64,
    body: String,
    /// The server's name for the sender, if it gave one.
    sender_name: Option<String>,
}

fn hit(room_id: &str, event: &Value, sender_name: Option<String>) -> Option<Hit> {
    if event["type"] != "m.room.message" || event["content"]["m.relates_to"]["rel_type"] == "m.replace" {
        return None;
    }
    let mut content: RoomMessageEventContent = serde_json::from_value(event["content"].clone()).ok()?;
    let is_reply = match content.relates_to.as_ref() {
        Some(Relation::Reply { .. }) => true,
        Some(Relation::Thread(thread)) => thread.in_reply_to.is_some(),
        _ => false,
    };
    if is_reply {
        strip_reply_fallback(&mut content.msgtype);
    }
    Some(Hit {
        room_id: room_id.to_owned(),
        event_id: event["event_id"].as_str()?.to_owned(),
        sender: event["sender"].as_str()?.to_owned(),
        timestamp: event["origin_server_ts"].as_i64().unwrap_or_default(),
        body: describe_message(&content.msgtype),
        sender_name,
    })
}

impl Omnia {
    /// Starts a message search for `query` in `rooms` (a chat's rooms; every chat if `None`), forgetting the last
    /// one in the same place (searching every chat leaves an open chat's search alone), and gives its first page.
    pub async fn search_messages(&self, query: &str, rooms: Option<Vec<String>>) -> Result<SearchPage> {
        let id = self.searches.start(&rooms);
        let query = query.trim().to_owned();
        if query.is_empty() {
            return Ok(SearchPage { search: id, results: Vec::new(), end: true });
        }
        let mut running = Running {
            id,
            local: Some(self.local_search(&query, rooms.as_deref())),
            query,
            rooms,
            server_next: None,
            server_done: false,
            seen: HashSet::new(),
        };
        let page = self.next_page(&mut running).await;
        self.searches.keep(running);
        page
    }

    /// The next page of search `search` (its scope's newest one; an older one has been forgotten).
    pub async fn search_more(&self, search: u64) -> Result<SearchPage> {
        // Over, or its next page is already loading.
        let Some(mut running) = self.searches.take(search) else { bail!("That search is over") };
        let page = self.next_page(&mut running).await;
        self.searches.keep(running);
        page
    }

    fn local_search(&self, query: &str, rooms: Option<&[String]>) -> LocalPages {
        let pages: Pin<Box<dyn Stream<Item = _> + Send>> = match rooms {
            None => Box::pin(self.client.search_messages(query.to_owned()).build_events()),
            Some(ids) => {
                let rooms: Vec<_> = ids.iter().filter_map(|id| self.room(id).ok()).collect();
                let query = query.to_owned();
                Box::pin(futures_util::stream::iter(rooms).flat_map(move |room| {
                    let room_id = room.room_id().to_owned();
                    room.search_messages_events(query.clone())
                        .map(move |page| page.map(|events| events.into_iter().map(|e| (room_id.clone(), e)).collect()))
                }))
            }
        };
        // A failed page ends the SDK's part (the index can be missing for a room); the server's goes on.
        Box::pin(pages.scan((), |_, page: Result<Vec<_>, _>| {
            futures_util::future::ready(match page {
                Ok(page) => Some(page),
                Err(e) => {
                    warn!("Message search in the index failed: {e}");
                    None
                }
            })
        }))
    }

    async fn next_page(&self, running: &mut Running) -> Result<SearchPage> {
        let local = async {
            match running.local.as_mut() {
                Some(pages) => pages.next().await,
                None => None,
            }
        };
        let server = async {
            if running.server_done {
                return None;
            }
            let api = self.server_api().ok()?;
            match server::search(&api, &running.query, running.rooms.as_deref(), running.server_next.as_deref()).await {
                Ok(page) => Some(page),
                Err(e) => {
                    warn!("Message search on the server failed: {e:#}");
                    Some(server::ServerPage::default())
                }
            }
        };
        let (local, server) = tokio::join!(local, server);

        let mut hits = Vec::new();
        match local {
            Some(events) => {
                for (room_id, event) in events {
                    let Ok(json) = event.raw().deserialize_as::<Value>() else { continue };
                    hits.extend(hit(room_id.as_str(), &json, None));
                }
            }
            None => running.local = None,
        }
        if let Some(page) = server {
            running.server_done = page.next_batch.is_none();
            running.server_next = page.next_batch;
            for found in page.hits {
                hits.extend(hit(&found.room_id, &found.event, found.sender_name));
            }
        }
        hits.retain(|h| running.seen.insert(h.event_id.clone()));
        let results = self.results(hits).await;
        Ok(SearchPage { search: running.id, results, end: running.local.is_none() && running.server_done })
    }

    /// The hits as results, each with its chat; hidden chats (in no chat of [`Omnia::every_chat`]), bridge
    /// housekeeping and ads left out.
    async fn results(&self, hits: Vec<Hit>) -> Vec<SearchResult> {
        let chats = self.every_chat();
        let chat_of: HashMap<String, &ChatRow> =
            chats.iter().flat_map(|chat| chat.room_ids().into_iter().map(move |id| (id, chat))).collect();
        let me = self.client.user_id().map(|u| u.to_string()).unwrap_or_default();
        let mut names: HashMap<(String, String), String> = HashMap::new();
        let mut results = Vec::new();
        for hit in hits {
            let Some(chat) = chat_of.get(&hit.room_id) else { continue };
            if is_bridge_noise_notification(&hit.sender, Some(&hit.body), Some(&hit.event_id)) {
                continue;
            }
            let key = (hit.room_id.clone(), hit.sender.clone());
            let sender_name = match (names.get(&key), hit.sender_name) {
                (Some(name), _) => name.clone(),
                (None, Some(name)) => display_names::clean(&name),
                (None, None) => self.member_name(&hit.room_id, &hit.sender).await,
            };
            names.insert(key, sender_name.clone());
            results.push(SearchResult {
                chat_room_id: chat.room_id.clone(),
                room_id: hit.room_id,
                event_id: hit.event_id,
                chat_name: chat.name.clone(),
                chat_avatar: chat.avatar.clone(),
                network: chat.network,
                is_dm: chat.is_dm,
                own: hit.sender == me,
                sender_name,
                body: hit.body,
                timestamp: hit.timestamp,
            });
        }
        results
    }

    async fn member_name(&self, room_id: &str, user: &str) -> String {
        let fallback = || user.trim_start_matches('@').split(':').next().unwrap_or(user).to_owned();
        let (Ok(room), Ok(user_id)) = (self.room(room_id), matrix_sdk::ruma::UserId::parse(user)) else { return fallback() };
        match room.get_member_no_sync(&user_id).await.context("reading a member") {
            Ok(Some(member)) => display_names::clean(member.display_name().unwrap_or_else(|| user_id.localpart())),
            _ => fallback(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn running(id: u64, rooms: Option<Vec<String>>) -> Running {
        Running { id, query: "q".into(), rooms, local: None, server_next: Some(format!("batch-{id}")), server_done: false, seen: HashSet::new() }
    }

    /// Starts a search in `rooms` and keeps it as if its first page had loaded.
    fn begin(searches: &Searches, rooms: Option<Vec<String>>) -> u64 {
        let id = searches.start(&rooms);
        searches.keep(running(id, rooms));
        id
    }

    #[test]
    fn every_chat_and_a_chat_page_their_own_searches() {
        let searches = Searches::default();
        let chat = Some(vec!["!a:s".to_owned(), "!b:s".to_owned()]);
        let in_chat = begin(&searches, chat.clone());
        let everywhere = begin(&searches, None);

        // The window's search doesn't end the find bar's: both page on, in either order.
        let page = searches.take(in_chat).expect("the chat's search went on");
        assert_eq!(page.server_next.as_deref(), Some(format!("batch-{in_chat}").as_str()));
        searches.keep(page);
        let page = searches.take(everywhere).expect("every chat's search went on");
        searches.keep(page);
        assert!(searches.take(in_chat).is_some());

        // A page already loading isn't handed out twice.
        let loading = searches.take(everywhere).unwrap();
        assert!(searches.take(everywhere).is_none());
        searches.keep(loading);

        // A new search in the same place forgets that place's old one only, even one whose page was loading.
        let loading = searches.take(everywhere).unwrap();
        let newer = begin(&searches, None);
        searches.keep(loading);
        assert!(searches.take(everywhere).is_none());
        assert!(searches.take(newer).is_some());
        let newer_in_chat = begin(&searches, chat);
        assert!(searches.take(in_chat).is_none());
        assert!(searches.take(newer_in_chat).is_some());
    }

    #[test]
    fn chats_searched_long_ago_are_forgotten_but_not_every_chat() {
        let searches = Searches::default();
        let everywhere = begin(&searches, None);
        let first = begin(&searches, Some(vec!["!0:s".to_owned()]));
        let rest: Vec<u64> = (1..=MAX_SCOPES).map(|i| begin(&searches, Some(vec![format!("!{i}:s")]))).collect();
        assert_eq!(searches.scopes.lock().unwrap_or_else(|e| e.into_inner()).len(), MAX_SCOPES + 1);
        assert!(searches.take(first).is_none());
        assert!(rest.iter().all(|id| searches.take(*id).is_some()));
        assert!(searches.take(everywhere).is_some());
    }

    #[test]
    fn found_events_are_read_and_edits_left_out() {
        let message = json!({"type": "m.room.message", "event_id": "$1", "sender": "@x:s", "origin_server_ts": 7,
            "content": {"msgtype": "m.image", "body": "cat.jpg", "url": "mxc://s/c"}});
        let found = hit("!a", &message, Some("X".into())).unwrap();
        assert_eq!((found.event_id.as_str(), found.sender.as_str(), found.timestamp), ("$1", "@x:s", 7));
        assert_eq!(found.body, "Photo");
        let edit = json!({"type": "m.room.message", "event_id": "$2", "sender": "@x:s",
            "content": {"msgtype": "m.text", "body": "* hi", "m.relates_to": {"rel_type": "m.replace", "event_id": "$1"}}});
        assert!(hit("!a", &edit, None).is_none());
        assert!(hit("!a", &json!({"type": "m.room.encrypted", "event_id": "$3", "sender": "@x:s", "content": {}}), None).is_none());
        // A reply containing only a reel link strips its reply fallback and summarizes as "Reel".
        let link = "https://www.instagram.com/reel/Deuz27hhTDV/";
        let reply = json!({
            "type": "m.room.message",
            "event_id": "$4",
            "sender": "@x:s",
            "origin_server_ts": 8,
            "content": {
                "msgtype": "m.text",
                "body": format!("> <@a:s> earlier\n\n{link}"),
                "format": "org.matrix.custom.html",
                "formatted_body": format!(r#"<mx-reply><blockquote>earlier</blockquote></mx-reply><a href="{link}">{link}</a>"#),
                "m.relates_to": {"m.in_reply_to": {"event_id": "$1"}}
            }
        });
        assert_eq!(hit("!a", &reply, None).unwrap().body, "Reel");
        // A captioned image reply also strips its plain reply fallback.
        let img_reply = json!({
            "type": "m.room.message",
            "event_id": "$5",
            "sender": "@x:s",
            "origin_server_ts": 9,
            "content": {
                "msgtype": "m.image",
                "body": format!("> <@a:s> earlier\n\n{link}"),
                "filename": "reel.jpg",
                "url": "mxc://s/r",
                "m.relates_to": {"m.in_reply_to": {"event_id": "$1"}}
            }
        });
        assert_eq!(hit("!a", &img_reply, None).unwrap().body, "Reel");
        // A thread message without `m.in_reply_to` keeps a leading blockquote intact.
        let thread_quote = json!({
            "type": "m.room.message",
            "event_id": "$6",
            "sender": "@x:s",
            "origin_server_ts": 10,
            "content": {
                "msgtype": "m.text",
                "body": format!("> quoted thought\n\n{link}"),
                "m.relates_to": {"rel_type": "m.thread", "event_id": "$root"}
            }
        });
        assert_eq!(hit("!a", &thread_quote, None).unwrap().body, format!("> quoted thought\n\n{link}"));
    }
}
