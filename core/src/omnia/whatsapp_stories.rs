//! Port of the pure parts of omnia-android's `OmniaWhatsAppStories`: WhatsApp statuses as Stories.
//!
//! The WhatsApp bridge puts every status into one room, "WhatsApp Status Broadcast", which omnia leaves out of the chat
//! lists and shows as Stories instead (circles above the WhatsApp view's chats, and a viewer). A status is that room's
//! message from its poster in the last 24 hours. Which ones were seen is kept by the UI.

use serde::Serialize;

use super::network::Network;
use crate::matrix::media::MediaRef;

/// What the bridge names its status room (mautrix-whatsapp's `StatusBroadcastName`).
pub const STATUS_ROOM_NAME: &str = "WhatsApp Status Broadcast";

/// How long a status lasts.
pub const STORY_LIFETIME_MS: i64 = 24 * 60 * 60 * 1000;

/// Whether a chat is the WhatsApp bridge's status room: a WhatsApp chat of this name that isn't a folder or merged.
pub fn is_status_room(name: &str, network: Option<Network>, merged: bool, folder: bool) -> bool {
    network == Some(Network::WhatsApp) && !folder && !merged && name == STATUS_ROOM_NAME
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum StoryContent {
    Image { media: MediaRef, filename: String },
    Video { media: MediaRef, thumbnail: Option<MediaRef>, duration_ms: Option<u64>, filename: String },
    Text { text: String },
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Story {
    pub event_id: String,
    pub timestamp: i64,
    pub content: StoryContent,
    pub caption: Option<String>,
}

/// One person's statuses, oldest first. `own`: the user's own ("My status").
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoryPerson {
    pub user_id: String,
    pub name: String,
    /// An `mxc://` URL.
    pub avatar: Option<String>,
    pub own: bool,
    pub stories: Vec<Story>,
}

/// One message of the status room, as read from its timeline: `story` is what it shows, if it's a status at all.
#[derive(Clone, Debug)]
pub struct StoryEvent {
    pub event_id: Option<String>,
    pub sender: String,
    pub sender_name: Option<String>,
    pub avatar: Option<String>,
    pub timestamp: i64,
    pub own: bool,
    pub story: Option<(StoryContent, Option<String>)>,
}

/// The status of a text message, or `None` for a blank one.
pub fn text_story(body: &str) -> Option<StoryContent> {
    (!body.trim().is_empty()).then(|| StoryContent::Text { text: body.to_owned() })
}

/// The statuses among `events` since `since` (ms), grouped by poster in the order they first appear, oldest first
/// within a person; bridge bots' notices and messages that aren't a photo, video or text are left out.
pub fn stories_from(events: Vec<StoryEvent>, since: i64, own_user: &str) -> Vec<StoryPerson> {
    let mut people: Vec<(StoryPerson, i64)> = Vec::new();
    for event in events {
        if event.timestamp < since || Network::is_bridge_bot(&event.sender) {
            continue;
        }
        let (Some(event_id), Some((content, caption))) = (event.event_id.clone(), event.story.clone()) else { continue };
        let caption = caption.filter(|c| !c.trim().is_empty());
        let story = Story { event_id, timestamp: event.timestamp, content, caption };
        let own = event.sender == own_user || event.own;
        match people.iter_mut().find(|(p, _)| p.user_id == event.sender) {
            Some((person, latest)) => {
                person.stories.push(story);
                // The name and picture are the newest status's.
                if event.timestamp >= *latest {
                    *latest = event.timestamp;
                    person.name = name_of(&event);
                    person.avatar = event.avatar.clone();
                    person.own = own;
                }
            }
            None => people.push((
                StoryPerson { user_id: event.sender.clone(), name: name_of(&event), avatar: event.avatar.clone(), own, stories: vec![story] },
                event.timestamp,
            )),
        }
    }
    people
        .into_iter()
        .map(|(mut person, _)| {
            person.stories.sort_by_key(|s| s.timestamp);
            person
        })
        .collect()
}

fn name_of(event: &StoryEvent) -> String {
    event
        .sender_name
        .clone()
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| event.sender.trim_start_matches('@').split(':').next().unwrap_or_default().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "@me:server";
    const ALICE: &str = "@whatsapp_61400:server";
    const BOB: &str = "@whatsapp_61500:server";
    const BOT: &str = "@whatsappbot:server";

    fn media(key: &str) -> MediaRef {
        MediaRef { key: key.to_owned(), encrypted: false, mime: None, size: None }
    }

    fn text(id: &str, sender: &str, timestamp: i64, body: &str) -> StoryEvent {
        StoryEvent {
            event_id: Some(id.to_owned()),
            sender: sender.to_owned(),
            sender_name: None,
            avatar: None,
            timestamp,
            own: false,
            story: text_story(body).map(|c| (c, None)),
        }
    }

    #[test]
    fn statuses_of_the_last_day_are_grouped_by_poster_oldest_first() {
        let photo = StoryEvent {
            sender_name: Some("Alice".into()),
            story: Some((StoryContent::Image { media: media("server/photo"), filename: "photo.jpg".into() }, Some("At the beach".into()))),
            ..text("$a1", ALICE, 200, "")
        };
        let events = vec![
            text("$old", ALICE, 50, "too old"),
            text("$a2", ALICE, 300, "second"),
            photo,
            text("$b1", BOB, 250, "hello"),
            text("$m1", ME, 260, "mine"),
            text("$n1", BOT, 270, "State update"),
            text("$e1", BOB, 280, "   "),
        ];
        let people = stories_from(events, 100, ME);
        let ids: Vec<&str> = people.iter().map(|p| p.user_id.as_str()).collect();
        assert_eq!(ids.len(), 3);
        for id in [ALICE, BOB, ME] {
            assert!(ids.contains(&id), "{id} missing from {ids:?}");
        }
        let person = |id: &str| people.iter().find(|p| p.user_id == id).unwrap();
        let alice = person(ALICE);
        assert_eq!(alice.stories.iter().map(|s| s.event_id.as_str()).collect::<Vec<_>>(), ["$a1", "$a2"]);
        assert!(matches!(alice.stories[0].content, StoryContent::Image { .. }));
        assert_eq!(alice.stories[0].caption.as_deref(), Some("At the beach"));
        assert_eq!(alice.stories[1].content, StoryContent::Text { text: "second".into() });
        // The newest status has no name, so the localpart is shown.
        assert_eq!(alice.name, "whatsapp_61400");
        assert!(person(ME).own);
        assert!(!alice.own);
        assert_eq!(person(BOB).stories.iter().map(|s| s.event_id.as_str()).collect::<Vec<_>>(), ["$b1"]);
    }

    #[test]
    fn a_status_needs_an_event_and_something_to_show() {
        let mut no_id = text("$x", ALICE, 200, "hi");
        no_id.event_id = None;
        let mut no_story = text("$y", ALICE, 210, "hi");
        no_story.story = None;
        assert!(stories_from(vec![no_id, no_story], 100, ME).is_empty());
    }

    #[test]
    fn a_blank_caption_is_no_caption() {
        let mut event = text("$a", ALICE, 200, "");
        event.story = Some((StoryContent::Video { media: media("s/v"), thumbnail: None, duration_ms: Some(4000), filename: "v.mp4".into() }, Some("  ".into())));
        let people = stories_from(vec![event], 100, ME);
        assert_eq!(people[0].stories[0].caption, None);
    }

    #[test]
    fn the_status_chat_is_recognised_by_its_network_and_name() {
        assert!(is_status_room(STATUS_ROOM_NAME, Some(Network::WhatsApp), false, false));
        assert!(!is_status_room(STATUS_ROOM_NAME, Some(Network::Signal), false, false));
        assert!(!is_status_room("Alice", Some(Network::WhatsApp), false, false));
        assert!(!is_status_room(STATUS_ROOM_NAME, Some(Network::WhatsApp), true, false));
        assert!(!is_status_room(STATUS_ROOM_NAME, Some(Network::WhatsApp), false, true));
    }
}
