//! Matrix spaces, which omnia keeps out of the chat list: their own list (the phone's "Matrix spaces" sheet), each
//! space's rooms from the server's hierarchy, and "New space".

use anyhow::{Context, Result, bail};
use matrix_sdk::ruma::api::client::room::create_room::v3::{CreationContent, Request as CreateRoom, RoomPreset};
use matrix_sdk::ruma::api::client::space::get_hierarchy;
use matrix_sdk::ruma::room::RoomType;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UInt};
use serde::Serialize;

use super::Omnia;

/// A space the user is in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub room_id: String,
    pub name: String,
    pub avatar: Option<String>,
}

/// A room or space in a space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpaceChild {
    pub room_id: String,
    pub name: String,
    pub topic: Option<String>,
    pub avatar: Option<String>,
    pub members: u64,
    pub is_space: bool,
    /// The user is in it (open it), or not yet (join it).
    pub joined: bool,
}

/// At most this many of a space's rooms are listed.
const MAX_CHILDREN: u32 = 200;

impl Omnia {
    /// The spaces the user is in, by name.
    pub async fn spaces(&self) -> Vec<Space> {
        let mut spaces = Vec::new();
        for room in self.client.joined_rooms().into_iter().filter(|r| r.is_space()) {
            let name = match room.cached_display_name() {
                Some(name) => name.to_string(),
                None => room.display_name().await.map(|n| n.to_string()).unwrap_or_else(|_| room.room_id().to_string()),
            };
            spaces.push(Space { room_id: room.room_id().to_string(), name, avatar: room.avatar_url().map(|a| a.to_string()) });
        }
        spaces.sort_by_key(|s| s.name.to_lowercase());
        spaces
    }

    /// A space's rooms and subspaces (one level down), from the server.
    pub async fn space_children(&self, space_id: &str) -> Result<Vec<SpaceChild>> {
        let space = RoomId::parse(space_id).context("bad room id")?;
        let mut request = get_hierarchy::v1::Request::new(space.clone());
        request.max_depth = Some(UInt::from(1u32));
        request.limit = Some(UInt::from(MAX_CHILDREN));
        let response = self.client.send(request).await.context("Couldn't get the space's rooms")?;
        let mut children: Vec<SpaceChild> = response
            .rooms
            .into_iter()
            .filter(|chunk| chunk.summary.room_id != space)
            .map(|chunk| {
                let s = chunk.summary;
                let joined = self.client.get_room(&s.room_id).is_some_and(|r| r.state() == matrix_sdk::RoomState::Joined);
                SpaceChild {
                    name: s
                        .name
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| s.canonical_alias.as_ref().map(|a| a.to_string()))
                        .unwrap_or_else(|| s.room_id.to_string()),
                    room_id: s.room_id.to_string(),
                    topic: s.topic.filter(|t| !t.trim().is_empty()),
                    avatar: s.avatar_url.map(|a| a.to_string()),
                    members: u64::from(s.num_joined_members),
                    is_space: s.room_type == Some(RoomType::Space),
                    joined,
                }
            })
            .collect();
        // Spaces first, then rooms, each by name.
        children.sort_by_key(|c| (!c.is_space, c.name.to_lowercase()));
        Ok(children)
    }

    /// Makes a new space (private, unencrypted like every room omnia makes); returns its ID.
    pub async fn create_space(&self, name: &str, topic: &str) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            bail!("Give the space a name");
        }
        let mut creation = CreationContent::new();
        creation.room_type = Some(RoomType::Space);
        let mut request = CreateRoom::new();
        request.name = Some(name.to_owned());
        request.topic = Some(topic.trim().to_owned()).filter(|t| !t.is_empty());
        request.preset = Some(RoomPreset::PrivateChat);
        request.creation_content = Some(Raw::new(&creation).context("the space's creation content")?);
        let room = self.client.create_room(request).await.context("Couldn't make the space")?;
        Ok(room.room_id().to_string())
    }
}
