//! Port of omnia-android's `OmniaSendLater`: messages scheduled to send at a set time.
//!
//! In an unencrypted chat the server holds the message and sends it when it's due, with this PC on or off (Synapse's
//! delayed events, MSC4140). In an end-to-end encrypted chat it can't (the message would have to be encrypted up
//! front), so the app sends it when it's due, while it runs. This module is the pure part: what a scheduled message
//! is, how the server's list is read and merged with the app's own, and when the app's own are due.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// The ID given to a message first seen on the server (one scheduled from another device).
pub const SERVER_PREFIX: &str = "server-";

/// A server-held message leaves the list this long after it's due (the server sends it and forgets it, but the list
/// only learns at its next read).
pub const SENT_GRACE_MS: i64 = 30_000;

/// A message to send to `room_id` at `at` (ms since the epoch), as a reply to `reply_to` (an event id) if set. Markdown
/// in `body` is formatted when it's sent. `delay_id` is set when the server holds it instead (a Synapse delayed
/// event); without one the app sends it, so the PC must be on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Scheduled {
    pub id: String,
    pub room_id: String,
    pub body: String,
    pub at: i64,
    #[serde(default)]
    pub reply_to: Option<String>,
    #[serde(default)]
    pub delay_id: Option<String>,
}

/// The server's held messages in a `GET /delayed_events` answer (MSC4140): plain messages only, due at their start
/// (`running_since`) plus their delay. `None` if the answer isn't a list.
pub fn parse_server(answer: &Value) -> Option<Vec<Scheduled>> {
    let events = answer.get("delayed_events")?.as_array()?;
    Some(events.iter().filter_map(parse_one).collect())
}

fn parse_one(event: &Value) -> Option<Scheduled> {
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    if event.get("type")?.as_str()? != "m.room.message" {
        return None;
    }
    let content = event.get("content")?;
    let delay_id = text(event.get("delay_id"))?;
    let start = event.get("running_since").or_else(|| event.get("delayed_since_ts"))?.as_i64()?;
    let delay = event.get("delay").or_else(|| event.get("delay_ms"))?.as_i64()?;
    Some(Scheduled {
        id: format!("{SERVER_PREFIX}{delay_id}"),
        room_id: text(event.get("room_id"))?,
        body: text(content.get("body"))?,
        at: start + delay,
        reply_to: text(content.pointer("/m.relates_to/m.in_reply_to/event_id")),
        delay_id: Some(delay_id),
    })
}

/// `local` made to match `server`: server-held ones the server no longer holds go (sent, or cancelled on another
/// device), ones only the server knows come in. The app's own (encrypted chats) stay. Soonest first.
pub fn merge_server(local: &[Scheduled], server: Vec<Scheduled>) -> Vec<Scheduled> {
    let held: HashSet<&str> = server.iter().filter_map(|s| s.delay_id.as_deref()).collect();
    let mut merged: Vec<Scheduled> =
        local.iter().filter(|s| s.delay_id.as_deref().is_none_or(|id| held.contains(id))).cloned().collect();
    let known: HashSet<String> = merged.iter().filter_map(|s| s.delay_id.clone()).collect();
    merged.extend(server.into_iter().filter(|s| s.delay_id.as_ref().is_some_and(|id| !known.contains(id))));
    merged.sort_by_key(|s| s.at);
    merged
}

/// What the app sends itself: the ones without a delay ID that are due at `now`.
pub fn due_local(list: &[Scheduled], now: i64) -> Vec<Scheduled> {
    list.iter().filter(|s| s.delay_id.is_none() && s.at <= now).cloned().collect()
}

/// `list` without the server-held messages that are long past due (the server has sent them).
pub fn drop_sent(list: &[Scheduled], now: i64) -> Vec<Scheduled> {
    list.iter().filter(|s| s.delay_id.is_none() || s.at + SENT_GRACE_MS > now).cloned().collect()
}

/// A local message that is due but couldn't be sent is tried again after this long.
pub const RETRY_MS: i64 = 30_000;

/// When the scheduler next has something to do for `list` at `now` (ms): a local message falling due (or, if it is
/// already due and wasn't sent, being tried again) or a server-held one leaving the list. `None` for an empty list.
pub fn next_wake(list: &[Scheduled], now: i64) -> Option<i64> {
    list.iter()
        .map(|s| match (&s.delay_id, s.at > now) {
            (None, true) => s.at,
            (None, false) => now + RETRY_MS,
            (Some(_), _) => s.at + SENT_GRACE_MS,
        })
        .min()
}

/// Each room's soonest scheduled time, for the chat list's Send later view.
pub fn soonest_by_room(list: &[Scheduled]) -> HashMap<String, i64> {
    let mut soonest: HashMap<String, i64> = HashMap::new();
    for s in list {
        let at = soonest.entry(s.room_id.clone()).or_insert(s.at);
        *at = (*at).min(s.at);
    }
    soonest
}

/// The app's own messages as kept on disk, with the user they belong to (another account never sends them).
pub fn write_local(user: &str, list: &[Scheduled]) -> Value {
    let own: Vec<&Scheduled> = list.iter().filter(|s| s.delay_id.is_none()).collect();
    json!({"user": user, "messages": own})
}

/// What [`write_local`] wrote, if it's for `user`; malformed entries are skipped.
pub fn read_local(user: &str, file: &Value) -> Vec<Scheduled> {
    if file.get("user").and_then(Value::as_str) != Some(user) {
        return Vec::new();
    }
    let entries = file.get("messages").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut list: Vec<Scheduled> = entries
        .into_iter()
        .filter_map(|e| serde_json::from_value::<Scheduled>(e).ok())
        .filter(|s| s.delay_id.is_none())
        .collect();
    list.sort_by_key(|s| s.at);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: &str, at: i64, delay_id: Option<&str>) -> Scheduled {
        Scheduled {
            id: id.to_owned(),
            room_id: "!a:x".to_owned(),
            body: id.to_owned(),
            at,
            reply_to: None,
            delay_id: delay_id.map(str::to_owned),
        }
    }

    #[test]
    fn the_servers_list_gives_its_plain_messages_due_at_their_start_plus_their_delay() {
        let answer = json!({"delayed_events": [
            {"delay_id": "d1", "room_id": "!a:x", "type": "m.room.message", "delay": 3600000, "running_since": 1000,
             "content": {"msgtype": "m.text", "body": "hi", "m.relates_to": {"m.in_reply_to": {"event_id": "$e"}}}},
            {"delay_id": "d2", "room_id": "!a:x", "type": "m.room.message", "delay_ms": 10, "delayed_since_ts": 5,
             "content": {"body": "old field names"}},
            {"delay_id": "d3", "room_id": "!a:x", "type": "org.matrix.msc3401.call.member", "delay": 1, "running_since": 1,
             "content": {}},
            {"room_id": "!a:x", "type": "m.room.message", "delay": 1, "running_since": 1, "content": {"body": "no id"}},
        ]});
        let parsed = parse_server(&answer).unwrap();
        assert_eq!(parsed.iter().map(|s| s.delay_id.as_deref()).collect::<Vec<_>>(), vec![Some("d1"), Some("d2")]);
        assert_eq!(
            parsed[0],
            Scheduled {
                id: "server-d1".into(),
                room_id: "!a:x".into(),
                body: "hi".into(),
                at: 3_601_000,
                reply_to: Some("$e".into()),
                delay_id: Some("d1".into()),
            }
        );
        assert_eq!(parsed[1].at, 15);
    }

    #[test]
    fn an_answer_without_a_list_isnt_a_list() {
        assert_eq!(parse_server(&json!({"errcode": "M_UNRECOGNIZED"})), None);
        assert_eq!(parse_server(&json!({"delayed_events": "x"})), None);
    }

    #[test]
    fn merging_keeps_the_servers_messages_and_the_apps_own_and_drops_what_the_server_no_longer_holds() {
        let local = [
            message("pc", 1, None),
            message("held", 2, Some("d1")),
            message("gone", 3, Some("d2")),
        ];
        let from_server = vec![message("server-d1", 2, Some("d1")), message("server-d3", 0, Some("d3"))];
        let merged = merge_server(&local, from_server);
        assert_eq!(merged.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["server-d3", "pc", "held"]);
    }

    #[test]
    fn the_apps_own_messages_are_sent_when_due_and_server_ones_leave_after_a_grace_time() {
        let list = [message("pc", 100, None), message("later", 200, None), message("held", 100, Some("d"))];
        assert_eq!(due_local(&list, 150).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["pc"]);
        assert_eq!(drop_sent(&list, 100 + SENT_GRACE_MS - 1).len(), 3);
        assert_eq!(drop_sent(&list, 100 + SENT_GRACE_MS).iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), vec!["pc", "later"]);
        assert_eq!(next_wake(&list, 50), Some(100));
        assert_eq!(next_wake(&[message("held", 100, Some("d"))], 50), Some(100 + SENT_GRACE_MS));
        // Due but not sent: tried again later, not at once.
        assert_eq!(next_wake(&[message("pc", 100, None)], 150), Some(150 + RETRY_MS));
        assert_eq!(next_wake(&[], 0), None);
    }

    #[test]
    fn the_send_later_view_sorts_by_each_rooms_soonest_message() {
        let mut other = message("b", 5, None);
        other.room_id = "!b:x".into();
        let list = [message("a1", 20, None), message("a2", 10, Some("d")), other];
        let soonest = soonest_by_room(&list);
        assert_eq!((soonest["!a:x"], soonest["!b:x"]), (10, 5));
    }

    #[test]
    fn the_apps_own_messages_survive_the_file_for_their_user_only() {
        let mut reply = message("reply", 7, None);
        reply.reply_to = Some("$e".into());
        let list = [message("held", 1, Some("d")), reply.clone(), message("pc", 3, None)];
        let file = write_local("@me:x", &list);
        assert_eq!(read_local("@me:x", &file), vec![message("pc", 3, None), reply]);
        assert!(read_local("@other:x", &file).is_empty());
        assert!(read_local("@me:x", &json!("junk")).is_empty());
        let partly_bad = json!({"user": "@me:x", "messages": [{"id": 1}, message("ok", 1, None)]});
        assert_eq!(read_local("@me:x", &partly_bad).len(), 1);
    }
}
