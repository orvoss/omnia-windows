//! Message search on omnia's server (Synapse's `/search`, port of omnia-android's `SynapseOmniaServerSearch`). It
//! covers every unencrypted chat's whole history, including what this computer never loaded; the SDK's index covers
//! what it has seen, encrypted chats too.

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{ServerApi, read_json};

const PAGE_SIZE: u32 = 20;

/// One message the server found: its event as JSON, and the sender's name and photo as the server knows them.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerHit {
    pub room_id: String,
    pub event: Value,
    pub sender_name: Option<String>,
    pub sender_avatar: Option<String>,
}

/// One page of the server's results, and where the next one starts (`None`: the last page).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerPage {
    pub hits: Vec<ServerHit>,
    pub next_batch: Option<String>,
}

/// Searches messages' text in `rooms` (every room if `None`), newest first, from `next_batch` on.
pub async fn search(api: &ServerApi, query: &str, rooms: Option<&[String]>, next_batch: Option<&str>) -> Result<ServerPage> {
    let mut filter = json!({ "limit": PAGE_SIZE });
    if let Some(rooms) = rooms {
        filter["rooms"] = json!(rooms);
    }
    let body = json!({
        "search_categories": {
            "room_events": {
                "search_term": query,
                "keys": ["content.body"],
                "order_by": "recent",
                "filter": filter,
                "event_context": { "before_limit": 0, "after_limit": 0, "include_profile": true },
            }
        }
    });
    let mut url = api.matrix_url("client/v3/search");
    if let Some(next) = next_batch {
        url.push_str("?next_batch=");
        url.push_str(&super::segment(next));
    }
    let response = api
        .request(reqwest::Method::POST, &url)
        .timeout(std::time::Duration::from_secs(30))
        .json(&body)
        .send()
        .await
        .context("reaching omnia's server")?;
    let answer: Value = read_json(response).await?;
    Ok(parse(&answer))
}

/// Reads `/search`'s answer: `m.room.message` events only, without edits (the edited message is found itself).
pub fn parse(answer: &Value) -> ServerPage {
    let room_events = &answer["search_categories"]["room_events"];
    let hits = room_events["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let event = &item["result"];
            if event["type"] != "m.room.message" || event["content"]["m.relates_to"]["rel_type"] == "m.replace" {
                return None;
            }
            let sender = event["sender"].as_str()?;
            event["event_id"].as_str()?;
            let profile = &item["context"]["profile_info"][sender];
            let text = |key: &str| profile[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            Some(ServerHit {
                room_id: event["room_id"].as_str()?.to_owned(),
                event: event.clone(),
                sender_name: text("displayname"),
                sender_avatar: text("avatar_url"),
            })
        })
        .collect();
    ServerPage { hits, next_batch: room_events["next_batch"].as_str().map(str::to_owned) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_are_read_and_edits_and_other_events_left_out() {
        let answer = json!({"search_categories": {"room_events": {
            "next_batch": "b2",
            "results": [
                {"rank": 1, "result": {"type": "m.room.message", "event_id": "$1", "room_id": "!a", "sender": "@x:s",
                    "origin_server_ts": 5, "content": {"msgtype": "m.text", "body": "hello"}},
                 "context": {"profile_info": {"@x:s": {"displayname": "Xavier (WA)", "avatar_url": "mxc://s/p"}}}},
                {"result": {"type": "m.room.message", "event_id": "$2", "room_id": "!a", "sender": "@x:s",
                    "content": {"msgtype": "m.text", "body": "* hello", "m.relates_to": {"rel_type": "m.replace", "event_id": "$1"}}}},
                {"result": {"type": "m.room.topic", "event_id": "$3", "room_id": "!a", "sender": "@x:s", "content": {}}},
                {"result": {"type": "m.room.message", "event_id": "$4", "room_id": "!b", "sender": "@y:s",
                    "content": {"msgtype": "m.text", "body": "hi"}}},
                {"result": {"type": "m.room.message", "room_id": "!b", "sender": "@y:s", "content": {}}}
            ]}}});
        let page = parse(&answer);
        assert_eq!(page.next_batch.as_deref(), Some("b2"));
        assert_eq!(page.hits.len(), 2);
        assert_eq!(page.hits[0].room_id, "!a");
        assert_eq!(page.hits[0].sender_name.as_deref(), Some("Xavier (WA)"));
        assert_eq!(page.hits[0].sender_avatar.as_deref(), Some("mxc://s/p"));
        assert_eq!(page.hits[1].event["event_id"], "$4");
        assert_eq!(page.hits[1].sender_name, None);
        assert_eq!(parse(&json!({})), ServerPage::default());
    }
}
