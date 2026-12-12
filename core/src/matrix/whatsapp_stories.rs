//! WhatsApp statuses as Stories: reads the last day of the bridge's "WhatsApp Status Broadcast" room (see
//! [`crate::omnia::whatsapp_stories`]), the way omnia-android's `OmniaStoriesPresenter.load` does.

use anyhow::{Context, Result};
use matrix_sdk::Room;
use matrix_sdk_ui::timeline::{MsgLikeKind, RoomExt, TimelineDetails, TimelineItemContent};

use super::Omnia;
use super::timeline::{Content, message_content};
use crate::omnia::network::Network;
use crate::omnia::whatsapp_stories::{STORY_LIFETIME_MS, StoryContent, StoryEvent, StoryPerson, is_status_room, stories_from, text_story};

/// How many pages of the room are read before giving up (like the phone).
const MAX_PAGES: usize = 20;
const PAGE_EVENTS: u16 = 40;

impl Omnia {
    /// The joined room that is the WhatsApp bridge's status room, if the user has one.
    async fn status_room(&self) -> Option<Room> {
        for room in self.client.joined_rooms() {
            let name = match room.cached_display_name() {
                Some(name) => name.to_string(),
                None => continue,
            };
            // Cheap check first: the name; the network only for a room of that name.
            if name != crate::omnia::whatsapp_stories::STATUS_ROOM_NAME {
                continue;
            }
            let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
            let creators: Vec<String> = room.creators().unwrap_or_default().iter().map(|u| u.to_string()).collect();
            if is_status_room(&name, Network::of_room(&creators, &heroes), false, false) {
                return Some(room);
            }
        }
        None
    }

    /// The last 24 hours' statuses, by person (empty when the user has no status room).
    pub async fn whatsapp_stories(&self) -> Result<Vec<StoryPerson>> {
        let Some(room) = self.status_room().await else { return Ok(Vec::new()) };
        let since = super::account_data::now_ms() - STORY_LIFETIME_MS;
        let timeline = room.timeline().await.context("opening the status room")?;
        for _ in 0..MAX_PAGES {
            let items = timeline.items().await;
            let oldest = items.iter().filter_map(|i| i.as_event()).map(|e| i64::from(e.timestamp().0)).min();
            if oldest.is_some_and(|at| at < since) {
                break;
            }
            if timeline.paginate_backwards(PAGE_EVENTS).await.context("loading older statuses")? {
                break;
            }
        }
        let own = self.client.user_id().map(|u| u.to_string()).unwrap_or_default();
        let events = timeline
            .items()
            .await
            .iter()
            .filter_map(|i| i.as_event())
            .map(|event| {
                let profile = match event.sender_profile() {
                    TimelineDetails::Ready(p) => Some(p.clone()),
                    _ => None,
                };
                let story = match event.content() {
                    TimelineItemContent::MsgLike(m) => match &m.kind {
                        MsgLikeKind::Message(msg) => story_of(message_content(msg.msgtype(), &self.media)),
                        _ => None,
                    },
                    _ => None,
                };
                StoryEvent {
                    event_id: event.event_id().map(|id| id.to_string()),
                    sender: event.sender().to_string(),
                    sender_name: profile.as_ref().and_then(|p| p.display_name.clone()).map(|n| crate::omnia::display_names::clean(&n)),
                    avatar: profile.as_ref().and_then(|p| p.avatar_url.as_ref()).map(|u| u.to_string()),
                    timestamp: i64::from(event.timestamp().0),
                    own: event.is_own(),
                    story,
                }
            })
            .collect();
        Ok(stories_from(events, since, &own))
    }
}

/// What a message shows as a status: a photo, a video or text (anything else isn't one).
fn story_of(content: Content) -> Option<(StoryContent, Option<String>)> {
    match content {
        Content::Image { media, caption, filename, .. } => Some((StoryContent::Image { media, filename }, caption)),
        Content::Video { media, thumbnail, duration_ms, caption, filename, .. } => {
            Some((StoryContent::Video { media, thumbnail, duration_ms, filename }, caption))
        }
        Content::Text { body, .. } => text_story(&body).map(|c| (c, None)),
        _ => None,
    }
}
