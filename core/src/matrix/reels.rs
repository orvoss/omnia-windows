//! Reels the bridge didn't fetch: asking it to, through omnia-server's `provision` service (see `omnia::reels`).

use anyhow::{Result, anyhow};
use matrix_sdk::ruma::events::room::message::{FormattedBody, MessageFormat, MessageType};
use serde_json::json;

use super::Omnia;
use crate::omnia::reels;
use crate::server::segment;

impl Omnia {
    /// Asks the bridge that sent a reel's preview to fetch the video. It answers once it has sent its edit, which
    /// turns the message into the video when it comes down sync.
    pub async fn resolve_reel(&self, generation: u64, id: &str) -> Result<()> {
        let (_, item) = self.open_item(generation, id).await?;
        let event_id = item.event_id().ok_or_else(|| anyhow!("That reel isn't sent yet"))?;
        let url = item
            .content()
            .as_message()
            .and_then(|m| reel_text_of(m.msgtype()))
            .and_then(|t| t.reel_url())
            .ok_or_else(|| anyhow!("That isn't a reel"))?;
        let unresolved = reels::unresolved_media_in(item.original_json().map(|j| j.json().get()))
            .ok_or_else(|| anyhow!("The bridge can't fetch that reel. Open it in the browser instead."))?;
        let bridge = reels::reel_bridge_of(item.sender().as_str(), &url);
        let path = format!("provision/{bridge}/v3/resolve_media/{}", segment(event_id.as_str()));
        let api = self.server_api()?;
        let response = api
            .request(reqwest::Method::POST, &api.url(&path))
            .json(&json!({ reels::UNRESOLVED_MEDIA_KEY: unresolved }))
            .send()
            .await
            .map_err(|_| anyhow!("Can't reach omnia's server. Is Tailscale connected?"))?;
        // The answer's body doesn't matter (the edit brings the video); only whether the bridge managed.
        if !response.status().is_success() {
            tracing::warn!("The {bridge} bridge couldn't fetch a reel: {}", response.status());
            anyhow::bail!("The bridge couldn't fetch the reel");
        }
        Ok(())
    }
}

/// Where a reel's preview image or fetched video holds its link: the caption, else (a fetched video often has no
/// caption or separate `filename`) the file name, which is then its body.
pub(super) struct ReelText<'a> {
    pub text: &'a str,
    /// The caption's formatted form; `None` without a caption.
    pub formatted: Option<&'a FormattedBody>,
    /// Whether `text` is a caption the bubble shows (else the file name, which it doesn't).
    pub captioned: bool,
}

impl ReelText<'_> {
    /// The reel link in `text`, falling back to the caption's HTML when `body` doesn't carry the URL itself.
    pub fn reel_url(&self) -> Option<String> {
        reels::reel_url_in(Some(self.text)).or_else(|| {
            let html = self.formatted.filter(|f| f.format == MessageFormat::Html)?.body.as_str();
            reels::reel_url_in(Some(&reels::html_text(html)))
        })
    }
}

pub(super) fn reel_text_of(msgtype: &MessageType) -> Option<ReelText<'_>> {
    let (caption, filename, formatted) = match msgtype {
        MessageType::Image(i) => (i.caption(), i.filename(), i.formatted.as_ref()),
        MessageType::Video(v) => (v.caption(), v.filename(), v.formatted.as_ref()),
        _ => return None,
    };
    Some(match caption {
        Some(text) => ReelText { text, formatted, captioned: true },
        None => ReelText { text: filename, formatted: None, captioned: false },
    })
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::events::room::message::{ImageMessageEventContent, TextMessageEventContent, VideoMessageEventContent};
    use matrix_sdk::ruma::mxc_uri;

    use super::*;

    const LINK: &str = "https://www.instagram.com/reel/Deuz27hhTDV/";

    #[test]
    fn a_reels_link_is_its_caption_else_its_file_name() {
        let mxc = mxc_uri!("mxc://x/y").to_owned();
        // A fetched video without a `filename`: its body is the link.
        let video = MessageType::Video(VideoMessageEventContent::plain(LINK.to_owned(), mxc.clone()));
        let text = reel_text_of(&video).unwrap();
        assert_eq!((text.text, text.captioned), (LINK, false));
        // A preview image captioned with the link.
        let mut image = ImageMessageEventContent::plain(format!("{LINK} wow"), mxc.clone());
        image.filename = Some("reel.jpg".to_owned());
        let image = MessageType::Image(image);
        let text = reel_text_of(&image).unwrap();
        assert_eq!((text.text, text.captioned), (format!("{LINK} wow").as_str(), true));
        assert_eq!(text.reel_url().as_deref(), Some(LINK));
        // A preview image whose reel link only appears in its HTML caption.
        let mut html_image = ImageMessageEventContent::plain("shared a reel".to_owned(), mxc);
        html_image.filename = Some("reel.jpg".to_owned());
        html_image.formatted = Some(FormattedBody::html(format!(r#"<a href="{LINK}">{LINK}</a>"#)));
        let html_image = MessageType::Image(html_image);
        let text = reel_text_of(&html_image).unwrap();
        assert_eq!(text.reel_url().as_deref(), Some(LINK));
        assert!(reel_text_of(&MessageType::Text(TextMessageEventContent::plain(LINK))).is_none());
    }
}
