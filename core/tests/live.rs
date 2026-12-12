//! omnia-core against a real (throwaway) Synapse: sign-in, sync, the chat list, a timeline, sending, notifications,
//! and omnia's account data with the server's poke. Run with `python3 tools/test-server/run.py`, which starts the server, seeds
//! it and sets the `OMNIA_TEST_*` variables; without them every test here is skipped.
//!
//! One test, run in order: a session's data directory is process-wide (`$OMNIA_DATA_DIR`).

#![recursion_limit = "256"]

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use matrix_sdk::{
    Client,
    ruma::{
        TransactionId, UserId,
        api::client::to_device::send_event_to_device::v3::Request as ToDeviceRequest,
        events::ToDeviceEventType, serde::Raw, to_device::DeviceIdOrAllDevices,
    },
};
use omnia_core::{
    CoreEvent, Omnia, Sink,
    matrix::account_data::{self, Store, poke_type, run_live_sync},
    matrix::omnia_data::SettingsChange,
    omnia::arrange::{ChatRow, ListFilter, View},
    matrix::timeline::{Content, EventEntry, TimelineEntry},
    omnia::account_data::{AccountDataType, object, overlay, strings},
};
use serde::Serialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

struct Env {
    homeserver: String,
    user: String,
    password: String,
    rooms: HashMap<String, String>,
}

fn env() -> Option<Env> {
    let var = |k: &str| std::env::var(k).ok();
    let homeserver = var("OMNIA_TEST_HOMESERVER")?;
    omnia_core::config::use_test_server(&homeserver, &var("OMNIA_TEST_SERVER_NAME")?);
    Some(Env {
        homeserver,
        user: var("OMNIA_TEST_USER")?,
        password: var("OMNIA_TEST_PASSWORD")?,
        rooms: serde_json::from_str(&var("OMNIA_TEST_ROOMS")?).expect("OMNIA_TEST_ROOMS is JSON"),
    })
}

/// Everything the core sent, plus a channel to wait on.
struct Events {
    rx: mpsc::UnboundedReceiver<CoreEvent>,
    rooms: Vec<ChatRow>,
    timeline: Vec<TimelineEntry>,
    /// The open thread's messages.
    thread: Vec<TimelineEntry>,
    account_data: HashMap<String, Value>,
    /// The scheduled (send later) messages, as last sent.
    scheduled: Vec<omnia_core::omnia::send_later::Scheduled>,
    /// Every toast the core asked for, and every chat whose toasts it took down.
    toasts: Vec<omnia_core::omnia::notification_rules::Toast>,
    cleared: Vec<String>,
    /// The open merged chat's Send via rooms and the selected one.
    send_via: Option<(Vec<String>, String)>,
    /// Where verifying with another device got to, in order.
    verify: Vec<omnia_core::matrix::verification::VerifyState>,
}

impl Events {
    fn new() -> (Sink, Self) {
        let (tx, rx) = mpsc::unbounded_channel();
        let sink: Sink = Arc::new(move |e| {
            let _ = tx.send(e);
        });
        (sink, Self { rx, rooms: vec![], timeline: vec![], thread: vec![], account_data: HashMap::new(), scheduled: vec![], toasts: vec![], cleared: vec![], send_via: None, verify: vec![] })
    }

    /// Takes in events until `done` holds, or fails after `secs`.
    async fn until(&mut self, what: &str, secs: u64, mut done: impl FnMut(&Self) -> bool) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(secs);
        while !done(self) {
            let event = tokio::time::timeout_at(deadline, self.rx.recv())
                .await
                .unwrap_or_else(|_| {
                    let last: Vec<String> = self
                        .timeline
                        .iter()
                        .rev()
                        .take(4)
                        .map(|t| match t {
                            TimelineEntry::Event(e) => format!("{:?} {:?}", e.content, e.send_state),
                            other => format!("{other:?}"),
                        })
                        .collect();
                    panic!("timed out waiting for {what}; newest timeline entries: {last:#?}; verification: {:?}", self.verify)
                })
                .expect("the sink was dropped");
            match event {
                CoreEvent::ChatList { diffs, .. } => diffs.into_iter().for_each(|d| d.apply(&mut self.rooms)),
                CoreEvent::Timeline { diffs, .. } => diffs.into_iter().for_each(|d| d.apply(&mut self.timeline)),
                CoreEvent::Thread { diffs, .. } => diffs.into_iter().for_each(|d| d.apply(&mut self.thread)),
                CoreEvent::AccountData { name, value } => {
                    self.account_data.insert(name, value);
                }
                CoreEvent::SendLater { scheduled } => self.scheduled = scheduled,
                CoreEvent::Notify { toast } => self.toasts.push(toast),
                CoreEvent::ClearNotifications { room_id } => self.cleared.push(room_id),
                CoreEvent::DeviceVerification { state } => self.verify.push(state),
                CoreEvent::SendVia { options, selected, .. } => {
                    self.send_via = Some((options.into_iter().map(|o| o.room_id).collect(), selected));
                }
                _ => {}
            }
        }
    }

    fn event(&self, summary: &str) -> Option<&EventEntry> {
        self.timeline.iter().find_map(|e| match e {
            TimelineEntry::Event(e) if e.summary.contains(summary) => Some(&**e),
            _ => None,
        })
    }

    fn texts(&self) -> Vec<&str> {
        self.timeline
            .iter()
            .filter_map(|e| match e {
                TimelineEntry::Event(e) => Some(e.summary.as_str()),
                _ => None,
            })
            .collect()
    }
}

/// A made-up omnia type, so the test doesn't depend on any real store's rules.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct Probe {
    names: Vec<String>,
}

impl AccountDataType for Probe {
    const EVENT_SUFFIX: &'static str = "live_test";
    fn parse(content: &Value) -> Self {
        Probe { names: strings(content.get("names")).into_iter().map(str::to_owned).collect() }
    }
    fn write(&self, previous: &Value) -> Value {
        overlay(object(previous), [("names", Some(json!(self.names)))])
    }
}

/// Another session of the same user, standing in for the phone and for omnia's server (which pokes as the user).
async fn other_device(env: &Env) -> Client {
    let client = Client::builder().homeserver_url(&env.homeserver).build().await.unwrap();
    client.matrix_auth().login_username(&env.user, &env.password).send().await.unwrap();
    client
}

async fn poke(client: &Client, event_type: &str) {
    let user = client.user_id().unwrap().to_owned();
    let content: Raw<_> = Raw::from_json(serde_json::value::to_raw_value(&json!({"type": event_type})).unwrap());
    let messages = BTreeMap::from([(user, BTreeMap::from([(DeviceIdOrAllDevices::AllDevices, content)]))]);
    client
        .send(ToDeviceRequest::new_raw(ToDeviceEventType::from(poke_type()), TransactionId::new(), messages))
        .await
        .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_session_against_a_real_server() {
    let Some(env) = env() else {
        eprintln!("skipped: no OMNIA_TEST_HOMESERVER (run tools/test-server/run.py)");
        return;
    };
    // RUST_LOG=matrix_sdk=debug and so on, for when it fails.
    let _ = tracing_subscriber::fmt().with_env_filter(tracing_subscriber::EnvFilter::from_default_env()).try_init();
    let (sink, mut events) = Events::new();

    // Signing in starts sync and the chat list.
    let omnia = Omnia::login(&env.user, &env.password, sink.clone()).await.expect("signing in");
    assert!(UserId::parse(omnia.user_id()).is_ok());
    let whatsapp = env.rooms["whatsapp"].clone();
    let telegram = env.rooms["telegram"].clone();
    events
        .until("both seeded chats in the list", 60, |e| {
            [&whatsapp, &telegram].iter().all(|id| e.rooms.iter().any(|r| &&r.id == id))
        })
        .await;
    // The name comes with the room's state, which can follow the room by a sync; "(WA)" is dropped from it.
    events
        .until("the WhatsApp chat named Alice", 30, |e| e.rooms.iter().any(|r| r.id == whatsapp && r.name == "Alice"))
        .await;
    // A group bridged twice, merged and renamed in omnia: one row with omnia's name and the
    // main room's group picture, which loads.
    let group = env.rooms["group"].clone();
    events
        .until("the merged group with its picture", 30, |e| {
            e.rooms.iter().any(|r| r.id == group && r.name == "group tools" && r.avatar.is_some())
        })
        .await;
    let picture = events.rooms.iter().find(|r| r.id == group).and_then(|r| r.avatar.clone()).unwrap();
    let (bytes, mime) = omnia.thumbnail(&picture, 92).await.expect("the group's picture");
    assert!(!bytes.is_empty() && mime.starts_with("image/"), "{mime}");

    // Opening a chat sends its timeline; sending shows the message in it.
    let generation = omnia.open_room(&whatsapp).await.expect("opening the chat");
    events.until("the chat's history", 30, |e| e.texts().contains(&"second")).await;
    // Send order (the backfilled message between the two it was sent between), bridge noise hidden.
    let texts = events.texts();
    let at = |t: &str| texts.iter().position(|x| *x == t).unwrap_or_else(|| panic!("{t} in {texts:?}"));
    assert!(at("hello from whatsapp") < at("backfilled earlier") && at("backfilled earlier") < at("second"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.starts_with("State update")), "{texts:?}");
    omnia.send_text(generation, "sent from **omnia-windows**", None, &Default::default()).await.expect("sending");
    events
        .until("the sent message", 30, |e| e.event("omnia-windows").is_some_and(|m| m.event_id.is_some()))
        .await;
    let sent = events.event("omnia-windows").unwrap().clone();
    assert!(sent.own);
    assert!(
        matches!(&sent.content, Content::Text { html: Some(h), .. } if h.contains("<strong>omnia-windows</strong>")),
        "{:?}",
        sent.content
    );

    // A reply shows the message it answers; reactions, edits and removing change the message in place.
    let second = events.event("second").unwrap().clone();
    let actions = omnia.message_actions(generation, &second.id).await.expect("the message's actions");
    assert!(actions.reply && actions.react && actions.copy && !actions.edit, "{actions:?}");
    omnia.send_text(generation, "a reply", second.event_id.as_deref(), &Default::default()).await.expect("replying");
    events
        .until("the reply with its original", 30, |e| {
            e.event("a reply").and_then(|m| m.reply_to.as_ref()).is_some_and(|r| r.text.as_deref() == Some("second"))
        })
        .await;
    omnia.toggle_reaction(generation, &second.id, "👍").await.expect("reacting");
    events
        .until("the reaction", 30, |e| {
            e.event("second").is_some_and(|m| m.reactions.iter().any(|r| r.key == "👍" && r.own && r.count == 1))
        })
        .await;
    assert!(omnia.message_actions(generation, &sent.id).await.unwrap().edit);
    omnia.edit(generation, &sent.id, "edited from omnia-windows", &Default::default()).await.expect("editing");
    events.until("the edit", 30, |e| e.event("edited from").is_some_and(|m| m.edited)).await;
    omnia.remove(generation, &sent.id).await.expect("removing");
    events
        .until("the removed message", 30, |e| {
            e.timeline.iter().any(|t| matches!(t, TimelineEntry::Event(m) if m.id == sent.id && m.content == Content::Deleted))
        })
        .await;
    assert!(omnia.message_source(generation, &second.id).await.unwrap().contains("\"event_id\""));

    // Someone else's message is kept as the chat shows it, and still reads (dimmed, "deleted") after they delete it.
    let ghost: Value = serde_json::from_str(&std::env::var("OMNIA_TEST_GHOST").expect("OMNIA_TEST_GHOST")).expect("JSON");
    let ghost_token = ghost["token"].as_str().expect("the ghost's token");
    let ghost_id = ghost["id"].as_str().expect("the ghost's id");
    let as_ghost = |path: String, body: Value| {
        // The bridge's appservice token, acting as the ghost.
        let as_user = ghost_id.replace('@', "%40").replace(':', "%3A");
        let url = format!("{}/_matrix/client/v3/rooms/{whatsapp}/{path}?user_id={as_user}", env.homeserver);
        let http = reqwest::Client::new();
        async move {
            let answer = http.put(url).bearer_auth(ghost_token).json(&body).send().await.expect("reaching the server");
            assert!(answer.status().is_success(), "{:?}", answer.text().await);
            answer
        }
    };
    let answer = as_ghost("send/m.room.message/kept-1".into(), json!({"msgtype": "m.text", "body": "kept for later"})).await;
    let ghost_event = answer.json::<Value>().await.unwrap()["event_id"].as_str().unwrap().to_owned();
    events
        .until("alice's message", 30, |e| e.event("kept for later").is_some_and(|m| m.event_id.as_deref() == Some(ghost_event.as_str())))
        .await;
    assert!(!events.event("kept for later").unwrap().deleted);
    as_ghost(format!("redact/{ghost_event}/kept-2"), json!({})).await;
    events
        .until("alice's message from its copy", 30, |e| {
            e.event("kept for later").is_some_and(|m| {
                m.deleted && m.reactions.is_empty() && matches!(&m.content, Content::Text { body, .. } if body == "kept for later")
            })
        })
        .await;
    let kept = events.event("kept for later").unwrap().clone();
    let actions = omnia.message_actions(generation, &kept.id).await.expect("the deleted message's actions");
    assert!(actions.copy && actions.view_source && !actions.reply && !actions.react && !actions.remove && !actions.edit, "{actions:?}");
    assert_eq!(omnia.message_text(generation, &kept.id).await.unwrap(), "kept for later");
    assert!(omnia.message_source(generation, &kept.id).await.unwrap().contains("kept for later"));

    // Desktop notifications: with the window in front, the open chat doesn't notify; in the tray it does, with omnia's
    // name for the sender, the network, and a sound (a person on a network). Marking it read takes the toast down.
    as_ghost("send/m.room.message/toast-1".into(), json!({"msgtype": "m.text", "body": "while you look"})).await;
    events.until("the message on screen", 30, |e| e.event("while you look").is_some()).await;
    omnia.set_window_in_front(false);
    as_ghost("send/m.room.message/toast-2".into(), json!({"msgtype": "m.text", "body": "while you're away"})).await;
    events.until("a toast", 30, |e| e.toasts.iter().any(|t| t.body.contains("while you're away"))).await;
    assert!(!events.toasts.iter().any(|t| t.body.contains("while you look")), "{:?}", events.toasts);
    let toast = events.toasts.iter().find(|t| t.body.contains("while you're away")).unwrap().clone();
    assert_eq!((toast.room_id.as_str(), toast.reply_room_id.as_str()), (whatsapp.as_str(), whatsapp.as_str()));
    assert_eq!((toast.network, toast.noisy), (Some("whatsapp"), true));
    assert!(toast.title == "Alice" && toast.body.ends_with("while you're away"), "{toast:?}");
    omnia.mark_chat_read(&whatsapp).await.expect("marking the chat read");
    events.until("the toast taken down", 30, |e| e.cleared.contains(&whatsapp)).await;
    // A quick reply goes to the chat.
    omnia.quick_reply(&whatsapp, "a quick reply").await.expect("replying from the toast");
    events.until("the quick reply", 30, |e| e.event("a quick reply").is_some_and(|m| m.own && m.event_id.is_some())).await;
    omnia.set_window_in_front(true);

    // A file goes up and comes back through the media the protocol serves.
    let png = b"\x89PNG\r\n\x1a\n-not-really-a-png".to_vec();
    omnia
        .send_file(generation, omnia_core::matrix::chat::FileSource::Bytes { bytes: png.clone(), filename: "dot.png".into() }, Some("a dot".into()), None, None)
        .await
        .expect("sending a file");
    events
        .until("the picture", 30, |e| {
            e.timeline.iter().any(|t| matches!(t, TimelineEntry::Event(m) if matches!(&m.content, Content::Image { caption: Some(c), .. } if c == "a dot") && m.event_id.is_some()))
        })
        .await;
    let key = events
        .timeline
        .iter()
        .find_map(|t| match t {
            TimelineEntry::Event(m) => match &m.content {
                Content::Image { media, .. } => Some(media.key.clone()),
                _ => None,
            },
            _ => None,
        })
        .unwrap();
    let (bytes, mime) = omnia.media(&key, None).await.expect("the picture's file");
    assert_eq!((bytes, mime.as_str()), (png, "image/png"));

    // Send later in an unencrypted chat: the server holds the message (a delayed event, so it has a delay id), the Send
    // later view lists the chat, and sending it now makes the server send it. A cancelled one is gone from the server's
    // list as well. The test server has MSC4140 on (`max_event_delay_duration`), like omnia's.
    let in_an_hour = chrono::Utc::now().timestamp_millis() + 3_600_000;
    omnia.schedule_message(&whatsapp, "scheduled **for later**", in_an_hour, None).await.expect("scheduling");
    events
        .until("the message held by the server", 30, |e| {
            e.scheduled.iter().any(|s| s.body.starts_with("scheduled") && s.delay_id.is_some() && s.room_id == whatsapp)
        })
        .await;
    assert!(events.event("scheduled").is_none(), "not sent yet: {:?}", events.texts());
    omnia.set_selection(View::SendLater, None, vec![], None);
    events.until("the Send later view", 30, |e| e.rooms.len() == 1 && e.rooms[0].id == whatsapp).await;
    omnia.set_selection(View::Inbox, None, vec![], None);
    events.until("the inbox again after Send later", 30, |e| e.rooms.len() > 1).await;
    // Read back from the server, the way the phone's messages come in.
    omnia.refresh_scheduled().await;
    let held = events.scheduled.iter().find(|s| s.body.starts_with("scheduled")).cloned().expect("still scheduled");
    assert!((held.at - in_an_hour).abs() < 5_000, "{held:?}");
    omnia.send_scheduled_now(&held.id).await.expect("sending it now");
    events
        .until("the scheduled message sent by the server", 30, |e| {
            e.event("scheduled").is_some_and(|m| m.own && m.event_id.is_some())
        })
        .await;
    events.until("the sent message off the list", 30, |e| e.scheduled.is_empty()).await;

    // As a reply, then cancelled.
    omnia.schedule_message(&whatsapp, "a reply for later", in_an_hour, second.event_id.as_deref()).await.expect("scheduling a reply");
    events.until("the scheduled reply", 30, |e| e.scheduled.iter().any(|s| s.reply_to == second.event_id)).await;
    let reply = events.scheduled[0].clone();
    omnia.cancel_scheduled(&reply.id).await.expect("cancelling");
    events.until("the cancelled message off the list", 30, |e| e.scheduled.is_empty()).await;
    omnia.refresh_scheduled().await;
    assert!(events.scheduled.is_empty(), "{:?}", events.scheduled);

    // A merged chat: one row; one timeline with both rooms' messages, each marked with its room and network; new
    // messages go to the room picked in the Send via bar, a reply to its original's room (which it then picks), and
    // actions on a message to the message's room.
    omnia.change_settings(SettingsChange::Merge { room: whatsapp.clone(), other: telegram.clone() }).await.expect("merging");
    events
        .until("the merged row", 30, |e| {
            e.rooms.iter().any(|r| r.room_id == whatsapp && r.merged_room_ids == vec![telegram.clone()])
                && !e.rooms.iter().any(|r| r.room_id == telegram)
        })
        .await;
    let merged = omnia.open_room(&whatsapp).await.expect("opening the merged chat");
    for _ in 0..5 {
        omnia.paginate_back(merged).await.expect("loading older messages");
    }
    events.until("both rooms' messages", 30, |e| e.event("hello from telegram").is_some() && e.event("second").is_some()).await;
    let from_telegram = events.event("hello from telegram").unwrap().clone();
    assert_eq!(from_telegram.room_id.as_deref(), Some(telegram.as_str()));
    assert_eq!(from_telegram.network.map(|n| n.bridge()), Some("telegram"));
    assert_eq!(events.event("second").unwrap().network.map(|n| n.bridge()), Some("whatsapp"));
    let texts = events.texts();
    let at = |t: &str| texts.iter().position(|x| x.contains(t)).unwrap_or_else(|| panic!("{t} in {texts:?}"));
    assert!(at("second") < at("hello from telegram") && at("hello from telegram") < at("a reply"), "send order: {texts:?}");
    events.until("the Send via rooms", 30, |e| e.send_via.as_ref().is_some_and(|(o, _)| o.len() == 2)).await;
    // The latest message is the reply sent to WhatsApp above.
    assert_eq!(events.send_via.as_ref().unwrap().1, whatsapp);
    omnia.select_send_room(merged, &telegram).await.expect("picking Telegram");
    events.until("Telegram picked", 30, |e| e.send_via.as_ref().is_some_and(|(_, s)| *s == telegram)).await;
    omnia.send_text(merged, "sent via telegram", None, &Default::default()).await.expect("sending via Telegram");
    events
        .until("the message in the Telegram room", 30, |e| {
            e.event("sent via telegram").is_some_and(|m| m.event_id.is_some() && m.room_id.as_deref() == Some(telegram.as_str()))
        })
        .await;
    omnia.send_text(merged, "answering on whatsapp", second.event_id.as_deref(), &Default::default()).await.expect("replying");
    events
        .until("the reply in WhatsApp, which is picked again", 30, |e| {
            e.event("answering on whatsapp").is_some_and(|m| m.room_id.as_deref() == Some(whatsapp.as_str()))
                && e.send_via.as_ref().is_some_and(|(_, s)| *s == whatsapp)
        })
        .await;
    omnia.toggle_reaction(merged, &from_telegram.id, "🎉").await.expect("reacting in the Telegram room");
    events
        .until("the reaction on the Telegram message", 30, |e| {
            e.event("hello from telegram").is_some_and(|m| m.reactions.iter().any(|r| r.key == "🎉" && r.own))
        })
        .await;
    omnia.close_room(merged).await;
    omnia.change_settings(SettingsChange::Unmerge { room: whatsapp.clone() }).await.expect("unmerging");
    events.until("two rows again", 30, |e| e.rooms.iter().any(|r| r.room_id == telegram)).await;
    // The WhatsApp chat on its own again, for what follows.
    let generation = omnia.open_room(&whatsapp).await.expect("opening the chat again");
    events.until("the chat again", 30, |e| e.event("second").is_some() && e.event("sent via telegram").is_none()).await;

    // Archiving through omnia's settings takes the chat out of the inbox and into the Archive view; a newer
    // message would bring it back.
    omnia.change_settings(SettingsChange::Archive { room: telegram.clone(), archived: true }).await.expect("archiving");
    events.until("the archived chat out of the inbox", 30, |e| !e.rooms.iter().any(|r| r.id == telegram)).await;
    omnia.set_selection(View::Archive, None, vec![], None);
    events.until("the Archive view", 30, |e| e.rooms.len() == 1 && e.rooms[0].id == telegram).await;
    omnia.set_selection(View::Inbox, None, vec![], None);
    events.until("the inbox again", 30, |e| e.rooms.iter().any(|r| r.id == whatsapp)).await;

    // The bridged chats get their networks from the bridges' users.
    let wa = events.rooms.iter().find(|r| r.id == whatsapp).unwrap();
    assert_eq!(wa.network.map(|n| n.bridge()), Some("whatsapp"));

    // Every chat for the folder picker: archived ones too, flat.
    let every: Vec<String> = omnia.every_chat().into_iter().map(|c| c.id).collect();
    assert!(every.contains(&whatsapp) && every.contains(&telegram), "{every:?}");

    // Marked unread (Matrix's unread mark), the Unread chip finds it, then read again.
    let row = |e: &Events| e.rooms.iter().find(|r| r.id == whatsapp).cloned();
    omnia.set_read(std::slice::from_ref(&whatsapp), true).await.expect("marking read");
    events.until("the chat read", 30, |e| row(e).is_some_and(|r| !r.marked_unread && r.notifications == 0)).await;
    omnia.set_read(std::slice::from_ref(&whatsapp), false).await.expect("marking unread");
    events.until("the chat marked unread", 30, |e| row(e).is_some_and(|r| r.marked_unread)).await;
    omnia.set_selection(View::Inbox, None, vec![ListFilter::Unread], None);
    events.until("only the unread chat", 30, |e| e.rooms.len() == 1 && e.rooms[0].id == whatsapp).await;
    omnia.set_selection(View::Inbox, None, vec![], None);
    omnia.set_read(std::slice::from_ref(&whatsapp), true).await.expect("marking read");
    events.until("the chat read again", 30, |e| row(e).is_some_and(|r| !r.marked_unread)).await;

    // Muting sets the room's push rule; a muted folder mutes the rooms put in it, and taking one out unmutes it.
    omnia.set_muted(std::slice::from_ref(&whatsapp), true).await.expect("muting");
    events.until("the chat muted", 30, |e| row(e).is_some_and(|r| r.muted)).await;
    omnia.set_muted(std::slice::from_ref(&whatsapp), false).await.expect("unmuting");
    events.until("the chat unmuted", 30, |e| row(e).is_some_and(|r| !r.muted)).await;
    omnia
        .change_settings(SettingsChange::CreateFolder { name: "Quiet".into(), rooms: vec![] })
        .await
        .expect("making a folder");
    events.until("the folder in account data", 30, |e| e.account_data.get("folders").is_some_and(|f| f["folders"].as_array().is_some_and(|a| !a.is_empty()))).await;
    let folder = events.account_data["folders"]["folders"][0]["id"].as_str().unwrap().to_owned();
    omnia.change_settings(SettingsChange::MuteFolder { folder: folder.clone(), muted: true }).await.expect("muting the folder");
    omnia
        .change_settings(SettingsChange::AddToFolder { folder: folder.clone(), rooms: vec![whatsapp.clone()] })
        .await
        .expect("adding to the folder");
    omnia.set_selection(View::Inbox, None, vec![], Some(folder.clone()));
    events.until("the chat muted by its folder", 30, |e| e.rooms.iter().any(|r| r.id == whatsapp && r.muted)).await;
    omnia.change_settings(SettingsChange::DeleteFolder { folder }).await.expect("deleting the folder");
    omnia.set_selection(View::Inbox, None, vec![], None);
    events.until("the chat unmuted with its folder gone", 30, |e| row(e).is_some_and(|r| !r.muted)).await;

    // The details pane: facts, members (the user, with a role), pinning, the topic, and a thread.
    let details = omnia.room_details(&whatsapp).await.expect("the room's details");
    assert!(details.member_count >= 1 && details.notifications == "default", "{details:?}");
    let members = omnia.members(&whatsapp).await.expect("the members");
    assert!(members.iter().any(|m| m.user_id == omnia.user_id()), "{members:?}");
    let second = events.event("second").unwrap().clone();
    let second_id = second.event_id.clone().unwrap();
    assert!(omnia.message_actions(generation, &second.id).await.unwrap().pin == details.can_pin);
    if details.can_pin {
        omnia.pin_event(&whatsapp, &second_id, true).await.expect("pinning");
        // The pin reaches the room's state with the next sync.
        let mut pinned = vec![];
        for _ in 0..60 {
            pinned = omnia.pinned_messages(&whatsapp).await.expect("the pinned messages");
            if !pinned.is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert!(pinned.iter().any(|p| p.event_id == second_id && p.text == "second"), "{pinned:?}");
        omnia.pin_event(&whatsapp, &second_id, false).await.expect("unpinning");
    }
    if details.can_set_topic {
        omnia.set_room_topic(&whatsapp, "a topic from omnia").await.expect("changing the topic");
        tokio::time::sleep(Duration::from_secs(2)).await;
        let topic = omnia.room_details(&whatsapp).await.unwrap().topic;
        assert!(topic.is_none() || topic.as_deref() == Some("a topic from omnia"), "{topic:?}");
    }
    omnia.set_notification_mode(&whatsapp, "mentions").await.expect("changing the notifications");
    assert_eq!(omnia.room_details(&whatsapp).await.unwrap().notifications, "mentions");
    omnia.set_notification_mode(&whatsapp, "default").await.expect("back to the default");
    assert_eq!(omnia.room_details(&whatsapp).await.unwrap().notifications, "default");
    let thread = omnia.open_thread(&whatsapp, &second_id).await.expect("opening a thread");
    omnia.send_text(thread, "in the thread", None, &Default::default()).await.expect("sending into the thread");
    events.until("the thread reply", 30, |e| e.thread.iter().any(|t| matches!(t, TimelineEntry::Event(m) if m.summary.contains("in the thread")))).await;
    omnia.close_thread(thread).await;

    // A chat photo for omnia only: uploaded to the media repository, then served back as a thumbnail.
    let png = include_bytes!("../../app/icons/32x32.png").to_vec();
    let mxc = omnia.upload_picture(png).await.expect("uploading a picture");
    assert!(mxc.starts_with("mxc://"), "{mxc}");
    let (thumbnail, mime) = omnia.thumbnail(&mxc, 96).await.expect("its thumbnail");
    assert!(!thumbnail.is_empty());
    assert!(mime.starts_with("image/"), "{mime}");
    assert!(omnia.upload_picture(b"not a picture".to_vec()).await.is_err());

    // omnia's account data: the server's poke brings another device's write in, and a write here keeps keys this
    // version doesn't know.
    let phone = other_device(&env).await;
    let store = Arc::new(Store::<Probe>::default());
    let live = tokio::spawn(run_live_sync(omnia.client().clone(), sink.clone(), Arc::from([store.clone() as _]), || async {}));
    let probe_type = Probe::event_type();
    account_data::write(&phone, &probe_type, &json!({"names": ["from phone"], "future": 1}))
        .await
        .unwrap();
    poke(&phone, &probe_type).await;
    events.until("the poked type", 30, |e| e.account_data.contains_key("live_test")).await;
    assert_eq!(store.get().names, vec!["from phone"]);

    store.update(omnia.client(), &sink, |p| p.names.push("from desktop".into())).await.expect("writing");
    let on_server = phone.account().fetch_account_data(probe_type.as_str().into()).await.unwrap().unwrap();
    let on_server: Value = on_server.deserialize_as_unchecked().unwrap();
    assert_eq!(on_server, json!({"names": ["from phone", "from desktop"], "future": 1}));

    // Hidden chats and folders from the phone, and back: the session's own stores follow the phone's writes, and the
    // phone reads the desktop's.
    let hidden_type = omnia_core::omnia::account_data::event_type("hidden");
    let folders_type = omnia_core::omnia::account_data::event_type("folders");
    let hidden_type = hidden_type.as_str();
    let folders_type = folders_type.as_str();
    omnia.set_selection(View::Inbox, None, vec![], None);
    events.until("the chat in the inbox", 30, |e| row(e).is_some()).await;
    account_data::write(&phone, hidden_type, &json!({"rooms": [whatsapp], "folders": []})).await.unwrap();
    poke(&phone, hidden_type).await;
    events.until("the chat hidden by the phone", 30, |e| row(e).is_none()).await;
    omnia.set_selection(View::Hidden, None, vec![], None);
    events.until("the chat in the Hidden view", 30, |e| row(e).is_some()).await;
    omnia.change_settings(SettingsChange::Hide { rooms: vec![whatsapp.clone()], hidden: false }).await.expect("showing");
    let on_server: Value = phone.account().fetch_account_data(hidden_type.into()).await.unwrap().unwrap().deserialize_as_unchecked().unwrap();
    assert_eq!(on_server["rooms"], json!([]), "{on_server}");
    omnia.set_selection(View::Inbox, None, vec![], None);
    events.until("the chat back in the inbox", 30, |e| row(e).is_some()).await;
    // A change made here just after the phone's, before any poke: the phone's isn't lost.
    account_data::write(&phone, hidden_type, &json!({"rooms": [whatsapp], "folders": []})).await.unwrap();
    omnia.change_settings(SettingsChange::HideFolder { folder: "a-folder".into(), hidden: true }).await.expect("hiding a folder");
    let on_server: Value = phone.account().fetch_account_data(hidden_type.into()).await.unwrap().unwrap().deserialize_as_unchecked().unwrap();
    assert_eq!(on_server, json!({"rooms": [whatsapp], "folders": ["a-folder"]}));
    events.until("the chat hidden by both", 30, |e| row(e).is_none()).await;
    account_data::write(&phone, hidden_type, &json!({"rooms": [], "folders": []})).await.unwrap();
    poke(&phone, hidden_type).await;
    events.until("the chat shown again", 30, |e| row(e).is_some()).await;
    // A folder the phone made and hid, just after the desktop changed its folders (the phone's change isn't held
    // back by the desktop's settle time).
    account_data::write(&phone, folders_type, &json!({"folders": [{"id": "phone-folder", "name": "From the phone", "rooms": [whatsapp], "muted": false}]}))
        .await
        .unwrap();
    poke(&phone, folders_type).await;
    account_data::write(&phone, hidden_type, &json!({"rooms": [], "folders": ["phone-folder"]})).await.unwrap();
    poke(&phone, hidden_type).await;
    events
        .until("the phone's folder", 30, |e| e.account_data.get("folders").is_some_and(|f| f.to_string().contains("phone-folder")))
        .await;
    // In the inbox a chat in a folder shows as the folder's row (arrange.rs `folder_row`), not its own.
    let folder_row = |e: &Events| e.rooms.iter().any(|r| r.id.ends_with("phone-folder"));
    events.until("the chat hidden by its folder", 30, |e| row(e).is_none() && !folder_row(e)).await;
    omnia.change_settings(SettingsChange::HideFolder { folder: "phone-folder".into(), hidden: false }).await.expect("showing the folder");
    events.until("the chat shown in its folder", 30, folder_row).await;
    omnia.change_settings(SettingsChange::DeleteFolder { folder: "phone-folder".into() }).await.expect("deleting the folder");
    let on_server: Value = phone.account().fetch_account_data(folders_type.into()).await.unwrap().unwrap().deserialize_as_unchecked().unwrap();
    assert_eq!(on_server["folders"], json!([]), "{on_server}");

    // The note to self: made once, named in account data, and not made again.
    assert!(!omnia.ensure_note_to_self().await.expect("making the note to self"));
    events.until("the note to self in account data", 30, |e| e.account_data.contains_key("note_to_self")).await;
    let room = events.account_data["note_to_self"]["room"].as_str().expect("a room").to_owned();
    events.until("the note to self in the list", 30, |e| e.rooms.iter().any(|r| r.id == room && r.name == "Note to self")).await;
    assert!(omnia.ensure_note_to_self().await.unwrap(), "no picture yet, so it's left to the phone");
    let notes = events.rooms.iter().filter(|r| r.name == "Note to self").count();
    assert_eq!(notes, 1);

    // Leaving takes a chat off every list.
    omnia.set_selection(View::Archive, None, vec![], None);
    events.until("the archived chat to leave", 30, |e| e.rooms.iter().any(|r| r.id == telegram)).await;
    omnia.leave(std::slice::from_ref(&telegram)).await.expect("leaving");
    events.until("the left chat gone", 30, |e| !e.rooms.iter().any(|r| r.id == telegram)).await;
    assert!(!omnia.every_chat().iter().any(|c| c.id == telegram));

    // Logging in to a network: the test server has no `provision` service, so it's through the bridge bot's chat,
    // which is made once and gets the login command.
    assert!(omnia.login_networks().await.is_empty());
    let bot_chat = omnia.open_bridge_chat("whatsapp", true).await.expect("opening the bot's chat");
    assert_eq!(omnia.open_bridge_chat("whatsapp", false).await.unwrap(), bot_chat, "the same chat again");
    let room = omnia.client().get_room(&matrix_sdk::ruma::RoomId::parse(&bot_chat).unwrap()).unwrap();
    let messages = room.messages(matrix_sdk::room::MessagesOptions::backward()).await.unwrap();
    let bodies: Vec<String> = messages
        .chunk
        .iter()
        .filter_map(|e| e.raw().get_field::<Value>("content").ok().flatten())
        .filter_map(|c| c["body"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(bodies, ["login"], "only the one login command");
    assert!(omnia.open_network_login("whatsapp").is_ok(), "the window opens (its flows then fail without provision)");
    omnia.close_network_login();

    // Search: chats by name, any case; messages through the server's `/search` (and the index of what this session
    // saw), each with its chat, page after page, every message once, bridge housekeeping left out; a chat's rooms only.
    assert!(omnia.search_chats("ALICE").iter().any(|c| c.room_ids().contains(&whatsapp)), "found by name");
    assert!(omnia.search_chats("nobody by this name").is_empty());
    let all_pages = |query: &'static str, rooms: Option<Vec<String>>| {
        let omnia = omnia.clone();
        async move {
            let first = omnia.search_messages(query, rooms).await.expect("searching messages");
            let (id, mut results, mut end) = (first.search, first.results, first.end);
            while !end {
                let more = omnia.search_more(id).await.expect("more results");
                results.extend(more.results);
                end = more.end;
            }
            results
        }
    };
    let found = all_pages("whatsapp", None).await;
    let hello = found.iter().find(|r| r.body == "hello from whatsapp").expect("the seeded message found");
    assert_eq!(hello.room_id, whatsapp);
    assert!(!hello.chat_name.is_empty() && !hello.sender_name.is_empty(), "{hello:?}");
    let mut ids: Vec<&str> = found.iter().map(|r| r.event_id.as_str()).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), found.len(), "every message once");
    assert!(all_pages("CONNECTED", None).await.is_empty(), "bridge housekeeping isn't found");
    let in_chat = all_pages("second", Some(vec![whatsapp.clone()])).await;
    assert!(!in_chat.is_empty() && in_chat.iter().all(|r| r.room_id == whatsapp), "{in_chat:?}");
    assert!(omnia.search_messages("  ", None).await.unwrap().results.is_empty());
    // The index on this computer has the messages this session saw (the one source for encrypted chats).
    let wa_room = omnia.client().get_room(&matrix_sdk::ruma::RoomId::parse(&whatsapp).unwrap()).unwrap();
    let indexed = wa_room.search("thread", 10, None).await.expect("searching the index");
    assert!(!indexed.is_empty(), "the thread reply sent here is in the index");

    // New chat: the directory finds the bridged people the user shares rooms with, never the bridge bots; a new room
    // is made unencrypted.
    let people = omnia.search_people("alice").await.expect("searching people");
    assert!(people.iter().any(|p| p.user_id.starts_with("@whatsapp_") && p.name.as_deref() == Some("Alice")), "{people:?}");
    let bots = omnia.search_people("bridge bot").await.expect("searching people");
    assert!(bots.iter().all(|p| !omnia_core::omnia::network::Network::is_bridge_bot(&p.user_id)), "{bots:?}");
    let new_room = omnia.create_room("Climbing plans", "Saturdays", &[]).await.expect("making a room");
    let made = omnia.client().get_room(&matrix_sdk::ruma::RoomId::parse(&new_room).unwrap()).expect("the new room is known");
    tokio::time::timeout(Duration::from_secs(10), async {
        while made.name().as_deref() != Some("Climbing plans") {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the new room's name synced");
    assert!(!made.latest_encryption_state().await.unwrap().is_encrypted(), "new rooms aren't encrypted");
    assert!(omnia.create_room("  ", "", &[]).await.is_err());

    // Matrix spaces: a new space lists, holds the room put in it, and stays out of the chat list.
    let space = omnia.create_space("Climbing club", "").await.expect("making a space");
    let space_room = omnia.client().get_room(&matrix_sdk::ruma::RoomId::parse(&space).unwrap()).unwrap();
    let server = omnia.client().user_id().unwrap().server_name().to_string();
    space_room
        .send_state_event_raw("m.space.child", &new_room, json!({"via": [server]}))
        .await
        .expect("putting the room in the space");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !omnia.spaces().await.iter().any(|s| s.room_id == space && s.name == "Climbing club") {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the space is listed");
    let children = omnia.space_children(&space).await.expect("the space's rooms");
    assert_eq!(children.len(), 1, "{children:?}");
    assert_eq!((children[0].room_id.as_str(), children[0].name.as_str(), children[0].joined), (new_room.as_str(), "Climbing plans", true));
    assert!(omnia.every_chat().iter().all(|c| c.room_id != space), "spaces stay out of the chat list");
    assert!(omnia.create_space(" ", "").await.is_err());

    // Sessions: this one first, the phone's listed; renamed; signing the phone out needs the right password.
    let sessions = omnia.sessions().await.expect("listing the sessions");
    assert!(sessions[0].current, "{sessions:?}");
    let phone_id = phone.device_id().unwrap().to_string();
    assert!(sessions.iter().any(|s| s.device_id == phone_id && !s.current), "{sessions:?}");
    omnia.rename_session(&phone_id, "The phone").await.expect("renaming");
    let renamed = omnia.sessions().await.unwrap();
    assert_eq!(renamed.iter().find(|s| s.device_id == phone_id).and_then(|s| s.name.as_deref()), Some("The phone"));
    let own_id = sessions[0].device_id.clone();
    assert!(omnia.sign_out_session(&own_id, &env.password).await.is_err(), "this computer signs out from Account");
    let wrong = omnia.sign_out_session(&phone_id, "not the password").await.unwrap_err();
    assert_eq!(wrong.to_string(), "That password isn't right.");
    omnia.sign_out_session(&phone_id, &env.password).await.expect("signing the phone out");
    assert!(omnia.sessions().await.unwrap().iter().all(|s| s.device_id != phone_id));

    // Blocking someone, and unblocking them.
    let spammer = format!("@spammer:{}", omnia.client().user_id().unwrap().server_name());
    assert!(omnia.blocked_users().await.unwrap().is_empty());
    omnia.set_blocked(&spammer, true).await.expect("blocking");
    tokio::time::timeout(Duration::from_secs(10), async {
        while omnia.blocked_users().await.unwrap().iter().all(|u| u.user_id != spammer) {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the block synced");
    omnia.set_blocked(&spammer, false).await.expect("unblocking");
    tokio::time::timeout(Duration::from_secs(10), async {
        while !omnia.blocked_users().await.unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    })
    .await
    .expect("the unblock synced");

    // The recovery key: remembered once it works, used by the next sign-in on this computer (a new device, which
    // verifies itself), forgotten on signing out.
    use matrix_sdk::encryption::VerificationState;
    let key = omnia.client().encryption().recovery().enable().await.expect("setting up recovery");
    let key_file = std::path::PathBuf::from(std::env::var_os("OMNIA_DATA_DIR").unwrap()).join("recovery-key");
    assert!(omnia.recover("not the key").await.is_err());
    assert!(!key_file.exists(), "a key that didn't work isn't remembered");
    omnia.recover(&key).await.expect("recovering");
    assert!(key_file.exists());
    live.abort();
    drop(omnia);

    let (sink, mut again_events) = Events::new();
    let again = Omnia::login(&env.user, &env.password, sink).await.expect("signing in again");
    let first_device = phone.device_id().map(|d| d.to_owned());
    assert_ne!(again.client().device_id().map(|d| d.to_owned()), first_device);
    let mut verified = again.client().encryption().verification_state();
    tokio::time::timeout(Duration::from_secs(60), async {
        while verified.get() != VerificationState::Verified {
            verified.next().await;
        }
    })
    .await
    .expect("the new device verified with the remembered key");
    // Verifying with another device: asking goes to the verified sessions; then a new session of the same user
    // (standing in for the phone) asks this computer, which accepts, and both compare emoji.
    {
        use futures_util::StreamExt;
        use matrix_sdk::encryption::verification::{SasState, Verification, VerificationRequestState};
        use omnia_core::matrix::verification::VerifyState;

        let other = other_device(&env).await;
        let syncing = {
            let other = other.clone();
            tokio::spawn(async move {
                let _ = other.sync(matrix_sdk::config::SyncSettings::default()).await;
            })
        };
        let own = again.client().user_id().unwrap().to_owned();
        // Each has to know the other's keys first.
        let other_id = other.device_id().unwrap().to_owned();
        let again_id = again.client().device_id().unwrap().to_owned();
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let seen = again.client().encryption().get_device(&own, &other_id).await.ok().flatten().is_some();
                let seen_back = other.encryption().get_device(&own, &again_id).await.ok().flatten().is_some()
                    && other.encryption().get_user_identity(&own).await.ok().flatten().is_some();
                if seen && seen_back {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .expect("both sessions saw each other's keys");

        // Asking goes to the verified sessions (the first one of this test is); cancelled here.
        again.start_device_verification().await.expect("asking the verified sessions");
        again_events.until("waiting", 10, |e| e.verify.last() == Some(&VerifyState::Waiting)).await;
        again.cancel_device_verification().await.unwrap();

        let identity = other.encryption().get_user_identity(&own).await.unwrap().unwrap();
        let request = identity.request_verification().await.expect("the other session asks");
        tokio::spawn(async move {
            let mut changes = request.changes();
            while let Some(state) = changes.next().await {
                let sas = match state {
                    VerificationRequestState::Ready { .. } => request.start_sas().await.unwrap().unwrap(),
                    VerificationRequestState::Transitioned { verification: Verification::SasV1(sas) } => sas,
                    VerificationRequestState::Done | VerificationRequestState::Cancelled(_) => break,
                    _ => continue,
                };
                let mut sas_changes = sas.changes();
                while let Some(s) = sas_changes.next().await {
                    match s {
                        SasState::KeysExchanged { .. } => sas.confirm().await.unwrap(),
                        SasState::Done { .. } | SasState::Cancelled(_) => break,
                        _ => {}
                    }
                }
                break;
            }
        });
        again_events.until("the other session's request", 30, |e| matches!(e.verify.last(), Some(VerifyState::Incoming { .. }))).await;
        again.accept_device_verification().await.expect("accepting");
        again_events.until("the emoji", 60, |e| matches!(e.verify.last(), Some(VerifyState::Emojis { .. }))).await;
        let Some(VerifyState::Emojis { emojis }) = again_events.verify.last().cloned() else { unreachable!() };
        assert_eq!(emojis.len(), 7, "{emojis:?}");
        again.confirm_emojis(true).await.expect("confirming");
        again_events
            .until("verified", 60, |e| matches!(e.verify.last(), Some(VerifyState::Done | VerifyState::Cancelled { .. })))
            .await;
        assert_eq!(again_events.verify.last(), Some(&VerifyState::Done), "{:?}", again_events.verify);
        tokio::time::timeout(Duration::from_secs(15), async {
            loop {
                let device = again.client().encryption().get_device(&own, &other_id).await.unwrap().unwrap();
                if device.is_verified() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(300)).await;
            }
        })
        .await
        .expect("this computer now trusts the other session");
        syncing.abort();
    }

    again.logout().await.unwrap();
    assert!(!key_file.exists(), "signing out forgets the key");
}
