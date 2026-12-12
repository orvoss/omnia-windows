//! Links in messages that stay inside omnia (`matrix.to` and `matrix:` permalinks and mentions), link previews, and
//! the message menu's Forward and Report.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::ruma::events::room::message::{MessageType, RoomMessageEventContent, TextMessageEventContent};
use matrix_sdk::ruma::matrix_uri::MatrixId;
use matrix_sdk::ruma::{MatrixToUri, MatrixUri, OwnedRoomId, OwnedRoomOrAliasId, RoomId};
use serde::Serialize;
use serde_json::Value;

use super::Omnia;
use super::media::{MediaRef, MediaRegistry};
use crate::omnia::link_previews::{BridgePreview, cached_answer_holds};
use matrix_sdk::ruma::events::room::MediaSource;

/// Where a Matrix link leads.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum LinkTarget {
    /// A chat (at one of its messages if `event_id`); `joined` says whether omnia can open it.
    Room { room_id: String, event_id: Option<String>, joined: bool },
    /// A person (a mention): the UI offers their profile and a message.
    User { user_id: String },
    /// Not a Matrix link omnia understands (it opens in the browser).
    Other,
}

/// A web page's preview (Synapse's OpenGraph summary of it).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkPreview {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    /// An `mxc://` URL of the page's picture, served like chat photos.
    pub image: Option<String>,
    pub image_width: Option<u64>,
    pub image_height: Option<u64>,
    /// A bridge's preview image as a file the UI can load (also when it's encrypted, `beeper:image:encryption`); a
    /// server preview's picture is `image`.
    pub image_media: Option<MediaRef>,
}

/// Link previews asked for this session, by URL, with when they were asked (`None`: the server had none, asked again
/// after [`FAILURE_RETRY_MS`]). Kept so scrolling back doesn't ask again; bounded so a long session doesn't keep them
/// all. At most [`MAX_PARALLEL`] are asked of the server at a time.
pub struct PreviewCache {
    found: Mutex<HashMap<String, (i64, Option<LinkPreview>)>>,
    limit: tokio::sync::Semaphore,
}

impl Default for PreviewCache {
    fn default() -> Self {
        PreviewCache { found: Mutex::default(), limit: tokio::sync::Semaphore::new(MAX_PARALLEL) }
    }
}

const PREVIEW_CACHE_MAX: usize = 500;
const MAX_PARALLEL: usize = 3;

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// A bridge's preview (`com.beeper.linkpreviews`) as the UI's, its image registered to be served.
pub fn preview_from_bridge(p: BridgePreview, media: &MediaRegistry) -> LinkPreview {
    let image_media = p.image.as_deref().map(|mxc| {
        let source = p
            .image_encryption
            .clone()
            .and_then(|json| serde_json::from_value::<matrix_sdk::ruma::events::room::EncryptedFile>(json).ok())
            .map_or_else(|| MediaSource::Plain(mxc.into()), |file| MediaSource::Encrypted(Box::new(file)));
        media.register(&source, None, None)
    });
    LinkPreview {
        url: p.url,
        title: p.title,
        description: p.description,
        site_name: p.site_name,
        image: None,
        image_width: p.image_width,
        image_height: p.image_height,
        image_media,
    }
}

/// The room (or alias) and event of a `matrix.to` or `matrix:` link, or the user it mentions.
pub fn parse_matrix_link(url: &str) -> Option<MatrixId> {
    if url.starts_with("https://matrix.to/") {
        MatrixToUri::parse(url).ok().map(|u| u.id().clone())
    } else if url.starts_with("matrix:") {
        MatrixUri::parse(url).ok().map(|u| u.id().clone())
    } else {
        None
    }
}

/// The preview's fields from Synapse's OpenGraph answer (`og:title`, `og:image`, ...), or `None` if it has nothing
/// to show.
pub fn preview_from_og(url: &str, og: &Value) -> Option<LinkPreview> {
    let text = |key: &str| {
        og.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(|s| s.chars().take(300).collect::<String>())
    };
    let number = |key: &str| og.get(key).and_then(|v| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok())));
    let preview = LinkPreview {
        url: url.to_owned(),
        title: text("og:title"),
        description: text("og:description"),
        site_name: text("og:site_name"),
        image: text("og:image").filter(|i| i.starts_with("mxc://")),
        image_width: number("og:image:width"),
        image_height: number("og:image:height"),
        image_media: None,
    };
    // Like the phone, a card needs a title or a description.
    (preview.title.is_some() || preview.description.is_some()).then_some(preview)
}

impl Omnia {
    /// Where a `matrix.to` / `matrix:` link leads.
    pub async fn resolve_link(&self, url: &str) -> Result<LinkTarget> {
        let Some(id) = parse_matrix_link(url) else { return Ok(LinkTarget::Other) };
        let (room, event_id) = match id {
            MatrixId::User(user) => return Ok(LinkTarget::User { user_id: user.to_string() }),
            MatrixId::Room(room) => (OwnedRoomOrAliasId::from(room), None),
            MatrixId::RoomAlias(alias) => (OwnedRoomOrAliasId::from(alias), None),
            MatrixId::Event(room, event) => (room, Some(event.to_string())),
            _ => return Ok(LinkTarget::Other),
        };
        let room_id: OwnedRoomId = match RoomId::parse(room.as_str()) {
            Ok(id) => id,
            Err(_) => {
                let alias = matrix_sdk::ruma::RoomAliasId::parse(room.as_str()).context("bad room alias")?;
                self.client.resolve_room_alias(&alias).await.map_err(|_| anyhow!("That chat couldn't be found"))?.room_id
            }
        };
        let joined = self.client.get_room(&room_id).is_some_and(|r| r.state() == matrix_sdk::RoomState::Joined);
        Ok(LinkTarget::Room { room_id: room_id.to_string(), event_id, joined })
    }

    /// A web link's preview from omnia's server (which fetches the page; the PC never does), cached for the session.
    pub async fn link_preview(&self, url: &str) -> Result<Option<LinkPreview>> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            return Ok(None);
        }
        if let Some((asked_at, found)) = self.previews.found.lock().unwrap_or_else(|e| e.into_inner()).get(url)
            && cached_answer_holds(found.is_some(), *asked_at, now_ms())
        {
            return Ok(found.clone());
        }
        let Ok(_turn) = self.previews.limit.acquire().await else { return Ok(None) };
        use matrix_sdk::ruma::api::client::authenticated_media::get_media_preview::v1::Request;
        let preview = match self.client.send(Request::new(url.to_owned())).await {
            Ok(response) => response
                .data
                .and_then(|raw| serde_json::from_str::<Value>(raw.get()).ok())
                .and_then(|og| preview_from_og(url, &og)),
            // Pages the server can't fetch (or won't: its blacklist) have no preview; that's no error to show.
            Err(e) => {
                tracing::debug!("No preview for a link: {e}");
                None
            }
        };
        let mut cache = self.previews.found.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= PREVIEW_CACHE_MAX {
            cache.clear();
        }
        cache.insert(url.to_owned(), (now_ms(), preview.clone()));
        Ok(preview)
    }

    /// Sends a copy of a message (text, or a file without uploading it again) to other chats. A file's caption goes as
    /// its own message after it to a chat whose network drops captions (the phone's rule for sending files).
    pub async fn forward(&self, generation: u64, id: &str, rooms: &[String]) -> Result<()> {
        let (_, item) = self.open_item(generation, id).await?;
        let message = item.content().as_message().ok_or_else(|| anyhow!("That message can't be forwarded"))?;
        let content = RoomMessageEventContent::new(message.msgtype().clone());
        let split = split_caption(message.msgtype());
        if rooms.is_empty() {
            bail!("Pick a chat to forward it to");
        }
        for room in rooms {
            let drops_caption = split.is_some()
                && self.data.room_features.get().get(room).is_some_and(|f| f.drops_caption(message.msgtype().msgtype()));
            let target = self.room(room)?;
            match (&split, drops_caption) {
                (Some((without, caption)), true) => {
                    target.send(RoomMessageEventContent::new(without.clone())).await.context("forwarding the message")?;
                    target
                        .send(RoomMessageEventContent::new(MessageType::Text(caption.clone())))
                        .await
                        .context("forwarding the caption")?;
                }
                _ => {
                    target.send(content.clone()).await.context("forwarding the message")?;
                }
            }
        }
        Ok(())
    }

    /// Reports a message to the server's admins (omnia's owner), with a reason.
    pub async fn report(&self, generation: u64, id: &str, reason: Option<String>) -> Result<()> {
        let (timeline, item) = self.open_item(generation, id).await?;
        let event_id = item.event_id().ok_or_else(|| anyhow!("That message isn't sent yet"))?.to_owned();
        let reason = reason.map(|r| r.trim().to_owned()).filter(|r| !r.is_empty());
        timeline.room().report_content(event_id, reason).await.context("reporting the message")?;
        Ok(())
    }
}

/// A picture, video, audio or file with a caption as the file without it and the caption as a text message, or `None`
/// for anything else (a file with no caption, a text).
fn split_caption(message: &MessageType) -> Option<(MessageType, TextMessageEventContent)> {
    let text = |caption: &str, formatted: &Option<matrix_sdk::ruma::events::room::message::FormattedBody>| {
        let mut text = TextMessageEventContent::plain(caption);
        text.formatted = formatted.clone();
        text
    };
    match message {
        MessageType::Image(m) => {
            let caption = text(m.caption()?, &m.formatted);
            let mut without = m.clone();
            without.body = m.filename().to_owned();
            without.formatted = None;
            Some((MessageType::Image(without), caption))
        }
        MessageType::Video(m) => {
            let caption = text(m.caption()?, &m.formatted);
            let mut without = m.clone();
            without.body = m.filename().to_owned();
            without.formatted = None;
            Some((MessageType::Video(without), caption))
        }
        MessageType::Audio(m) => {
            let caption = text(m.caption()?, &m.formatted);
            let mut without = m.clone();
            without.body = m.filename().to_owned();
            without.formatted = None;
            Some((MessageType::Audio(without), caption))
        }
        MessageType::File(m) => {
            let caption = text(m.caption()?, &m.formatted);
            let mut without = m.clone();
            without.body = m.filename().to_owned();
            without.formatted = None;
            Some((MessageType::File(without), caption))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use matrix_sdk::ruma::events::room::message::ImageMessageEventContent;
    use matrix_sdk::ruma::{OwnedMxcUri, events::room::MediaSource};
    use serde_json::json;

    #[test]
    fn a_files_caption_is_split_off_for_a_network_that_drops_it() {
        let mut image = ImageMessageEventContent::new("Dinner tonight".to_owned(), MediaSource::Plain(OwnedMxcUri::from("mxc://s/abc")));
        image.filename = Some("dinner.jpg".to_owned());
        let (without, caption) = split_caption(&MessageType::Image(image)).expect("it has a caption");
        let MessageType::Image(without) = without else { panic!("still a picture") };
        assert_eq!(without.caption(), None);
        assert_eq!(without.filename(), "dinner.jpg");
        assert_eq!(caption.body, "Dinner tonight");
    }

    #[test]
    fn a_file_without_a_caption_or_a_text_is_not_split() {
        let mut image = ImageMessageEventContent::new("dinner.jpg".to_owned(), MediaSource::Plain(OwnedMxcUri::from("mxc://s/abc")));
        image.filename = Some("dinner.jpg".to_owned());
        assert!(split_caption(&MessageType::Image(image)).is_none());
        assert!(split_caption(&MessageType::text_plain("hi")).is_none());
    }

    #[test]
    fn matrix_links_lead_to_rooms_events_and_people() {
        assert!(matches!(parse_matrix_link("https://matrix.to/#/@ana:example.org"), Some(MatrixId::User(u)) if u == "@ana:example.org"));
        assert!(matches!(
            parse_matrix_link("https://matrix.to/#/%21room%3Aexample.org/%24event?via=example.org"),
            Some(MatrixId::Event(r, e)) if r == "!room:example.org" && e == "$event"
        ));
        assert!(matches!(parse_matrix_link("https://matrix.to/#/#lobby:example.org"), Some(MatrixId::RoomAlias(_))));
        assert!(matches!(parse_matrix_link("matrix:roomid/room:example.org/e/event"), Some(MatrixId::Event(..))));
        assert!(parse_matrix_link("https://example.org/#/@ana:example.org").is_none());
        assert!(parse_matrix_link("https://matrix.to/#/nonsense").is_none());
    }

    #[test]
    fn previews_need_something_to_show() {
        let og = json!({"og:title": " A page ", "og:image": "mxc://s/abc", "og:image:width": 800, "og:image:height": "400"});
        let p = preview_from_og("https://a.b", &og).unwrap();
        assert_eq!(p.title.as_deref(), Some("A page"));
        assert_eq!(p.image.as_deref(), Some("mxc://s/abc"));
        assert_eq!((p.image_width, p.image_height), (Some(800), Some(400)));
        // Only pictures the server copied (mxc://) are shown: the PC never fetches the page's own.
        let p = preview_from_og("https://a.b", &json!({"og:description": "x", "og:image": "https://evil/x.png"})).unwrap();
        assert_eq!(p.image, None);
        assert_eq!(preview_from_og("https://a.b", &json!({"og:url": "https://a.b"})), None);
        // Like the phone, a picture alone isn't a card.
        assert_eq!(preview_from_og("https://a.b", &json!({"og:image": "mxc://s/abc"})), None);
    }
}
