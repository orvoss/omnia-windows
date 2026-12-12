//! Making the "Note to self" room (see `crate::omnia::note_to_self` and omnia-android's `OmniaNoteToSelf.ensure`).
//! Runs after each full re-read of omnia's settings, so a new session has synced the account data naming the room.

use anyhow::{Context, Result};
use matrix_sdk::{
    Client,
    ruma::{
        api::client::room::{Visibility, create_room::v3::{Request as CreateRoom, RoomPreset}},
        events::GlobalAccountDataEventType,
    },
};
use serde_json::Value;
use tracing::info;

use super::omnia_data::OmniaData;
use crate::events::Sink;
use crate::omnia::account_data::AccountDataType;
use crate::omnia::note_to_self::{NAME, NextStep, NoteToSelf, TOPIC};

/// Makes sure the room exists, then sets it up once like the phone: pinned, with the bookmark picture if it has none
/// (`set_up`, so unpinning or changing the picture sticks). Returns whether there's nothing left for this client to do.
pub async fn ensure(client: &Client, sink: &Sink, data: &OmniaData) -> Result<bool> {
    if !data.note_to_self.is_loaded() {
        return Ok(false);
    }
    match data.note_to_self.get().next_step() {
        NextStep::Done => Ok(true),
        NextStep::SetUp(room_id) => {
            let Some(room) = client.get_room(room_id.as_str().try_into().context("bad note to self room id")?) else {
                return Ok(false);
            };
            room.set_is_favourite(true, None).await.context("pinning the note to self")?;
            if room.avatar_url().is_none() {
                match bookmark_png() {
                    // A failed picture doesn't stop the set-up, as on the phone.
                    Some(png) => {
                        if let Err(e) = room.upload_avatar(&mime::IMAGE_PNG, png, None).await {
                            tracing::warn!("Couldn't set the note to self's picture: {e}");
                        }
                    }
                    None => tracing::warn!("Couldn't draw the note to self's picture"),
                }
            }
            data.note_to_self.update(client, sink, |n| *n = n.set_up_now()).await?;
            Ok(true)
        }
        NextStep::Create => {
            // The local copy may just not have synced yet: ask the server before making a second room.
            let on_server = client
                .account()
                .fetch_account_data(GlobalAccountDataEventType::from(NoteToSelf::event_type()))
                .await
                .context("reading the note to self from the server")?;
            if let Some(raw) = on_server {
                let content: Value = raw.deserialize_as_unchecked().unwrap_or(Value::Null);
                if NoteToSelf::parse(&content).room.is_some() {
                    return Ok(false);
                }
            }
            let mut request = CreateRoom::new();
            request.name = Some(NAME.to_owned());
            request.topic = Some(TOPIC.to_owned());
            request.visibility = Visibility::Private;
            request.preset = Some(RoomPreset::PrivateChat);
            let room = client.create_room(request).await.context("creating the note to self")?;
            info!("Made the note to self, {}", room.room_id());
            let room_id = room.room_id().to_string();
            data.note_to_self.update(client, sink, |n| *n = NoteToSelf::with_room(&room_id)).await?;
            Ok(false)
        }
    }
}

/// A white bookmark on omnia's purple, as a PNG: omnia-android's `noteToSelfAvatarPng`, the same shape on 256 px.
fn bookmark_png() -> Option<Vec<u8>> {
    use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
    let mut pixmap = Pixmap::new(256, 256)?;
    pixmap.fill(Color::from_rgba8(0x7B, 0x5C, 0xF5, 0xFF));
    let mut path = PathBuilder::new();
    path.move_to(88.0, 64.0);
    path.line_to(168.0, 64.0);
    path.line_to(168.0, 192.0);
    path.line_to(128.0, 160.0);
    path.line_to(88.0, 192.0);
    path.close();
    let mut paint = Paint::default();
    paint.set_color(Color::WHITE);
    paint.anti_alias = true;
    pixmap.fill_path(&path.finish()?, &paint, FillRule::Winding, Transform::identity(), None);
    pixmap.encode_png().ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_bookmark_picture_is_a_white_bookmark_on_purple() {
        let png = super::bookmark_png().unwrap();
        let pixmap = tiny_skia::Pixmap::decode_png(&png).unwrap();
        let at = |x, y| {
            let p = pixmap.pixel(x, y).unwrap();
            (p.red(), p.green(), p.blue())
        };
        assert_eq!(at(10, 10), (0x7B, 0x5C, 0xF5));
        assert_eq!(at(128, 100), (255, 255, 255));
        // The notch at the bottom.
        assert_eq!(at(128, 185), (0x7B, 0x5C, 0xF5));
    }
}
