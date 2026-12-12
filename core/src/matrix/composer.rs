//! The composer's needs from the open chat: who can be mentioned, what the chat's network allows, mentions in
//! the messages it sends, and voice messages.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::RoomMemberships;
use matrix_sdk::ruma::events::Mentions;
use matrix_sdk::ruma::events::room::message::{MessageType, RoomMessageEventContentWithoutRelation, TextMessageEventContent};
use matrix_sdk::ruma::{OwnedEventId, UInt};
use matrix_sdk::attachment::{AttachmentInfo, BaseAudioInfo};
use matrix_sdk_ui::timeline::{AttachmentConfig, AttachmentSource};
use serde::{Deserialize, Serialize};

use super::Omnia;
use super::chat::human_size;
use crate::omnia::display_names;
use crate::omnia::network::Network;
use crate::omnia::room_features::{ChatFeatures, FileProblem};

/// Someone the user picked in the composer's `@` list. The text has `@<name>` where they were picked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Mention {
    pub user_id: String,
    pub name: String,
}

/// The mentions the user picked for a message. Those whose `@name` is no longer in the text are ignored.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposerMentions {
    #[serde(default)]
    pub users: Vec<Mention>,
    /// The text has `@room` and the user meant it (the UI only offers it to those who may).
    #[serde(default)]
    pub room: bool,
}

/// A member of the open chat who can be mentioned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberRow {
    pub user_id: String,
    /// Display name with the bridge's "(WA)" and the like cleaned off.
    pub name: String,
    pub avatar: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoomMembers {
    pub members: Vec<MemberRow>,
    /// Whether the user's power level lets `@room` notify everyone.
    pub can_mention_room: bool,
}

/// What the composer needs to know about the open chat.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComposerInfo {
    pub features: Option<ChatFeatures>,
    pub network: Option<Network>,
    /// What to call the network to the user, e.g. "Google Messages".
    pub network_name: Option<&'static str>,
}

/// The Markdown to render for `body` with the picked users' `@name` turned into matrix.to links, and the ids of
/// the users whose name was found. A name matches only after a word boundary, longest first, so "@Anna" is not
/// taken for "@Ann".
pub fn link_mentions(body: &str, users: &[Mention]) -> (String, Vec<String>) {
    let mut by_length: Vec<&Mention> = users.iter().filter(|m| !m.name.is_empty()).collect();
    by_length.sort_by_key(|m| std::cmp::Reverse(m.name.chars().count()));
    let mut out = String::with_capacity(body.len());
    let mut found: Vec<String> = Vec::new();
    let mut previous: Option<char> = None;
    let mut rest = body;
    while let Some(c) = rest.chars().next() {
        let after_boundary = previous.is_none_or(|p| !p.is_alphanumeric());
        let hit = if c == '@' && after_boundary {
            by_length.iter().find(|m| {
                rest[1..].strip_prefix(m.name.as_str()).is_some_and(|tail| {
                    // "@Ann" must not match the start of "@Anna", but "@Ann," or "@Ann" at the end is fine.
                    tail.chars().next().is_none_or(|n| !n.is_alphanumeric())
                })
            })
        } else {
            None
        };
        match hit {
            Some(m) => {
                out.push_str(&format!("[@{}](https://matrix.to/#/{})", escape_markdown(&m.name), m.user_id));
                if !found.contains(&m.user_id) {
                    found.push(m.user_id.clone());
                }
                let len = 1 + m.name.len();
                previous = rest[..len].chars().last();
                rest = &rest[len..];
            }
            None => {
                out.push(c);
                previous = Some(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    (out, found)
}

/// A name as link text: Markdown's own characters taken literally.
fn escape_markdown(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\[]*_`<>&~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// Whether `body` has `@room` as a word of its own.
fn has_room_mention(body: &str) -> bool {
    body.match_indices("@room").any(|(at, token)| {
        body[..at].chars().next_back().is_none_or(|p| !p.is_alphanumeric())
            && body[at + token.len()..].chars().next().is_none_or(|n| !n.is_alphanumeric())
    })
}

/// The message content for Markdown `body`: HTML with the mentions as pills (matrix.to links) and the plain body
/// as typed, plus `m.mentions`. Without mentions it is plain Markdown. Returns the content's `body` too, for
/// length checks.
pub fn text_content(body: &str, mentions: &ComposerMentions, can_mention_room: bool) -> RoomMessageEventContentWithoutRelation {
    let (markdown, user_ids) = link_mentions(body, &mentions.users);
    let room = mentions.room && can_mention_room && has_room_mention(body);
    if user_ids.is_empty() && !room {
        return RoomMessageEventContentWithoutRelation::text_markdown(body);
    }
    let mut text = TextMessageEventContent::markdown(markdown);
    text.body = body.to_owned();
    let mut ids: Mentions = Mentions::with_user_ids(user_ids.into_iter().filter_map(|u| u.try_into().ok()));
    ids.room = room;
    RoomMessageEventContentWithoutRelation::new(MessageType::Text(text)).add_mentions(ids)
}

/// Plain text (a translation: its formatting is lost), still mentioning who the composer mentioned.
pub fn plain_content(body: &str, mentions: &ComposerMentions) -> RoomMessageEventContentWithoutRelation {
    let content = RoomMessageEventContentWithoutRelation::text_plain(body);
    let ids: Vec<_> = mentions.users.iter().filter_map(|m| m.user_id.as_str().try_into().ok()).collect();
    if ids.is_empty() { content } else { content.add_mentions(Mentions::with_user_ids(ids)) }
}

impl Omnia {
    /// The open chat's members for the `@` list: joined people, not the user and not bridge bots.
    /// A merged chat's are those of all its rooms, each person once.
    pub async fn room_members(&self, generation: u64) -> Result<RoomMembers> {
        let timelines = self.open_timelines(generation).await?;
        let mut rows: Vec<MemberRow> = Vec::new();
        for timeline in &timelines {
            let room = timeline.room();
            let own = room.own_user_id().to_owned();
            let members = room.members(RoomMemberships::JOIN).await.context("loading the members")?;
            for m in members.iter().filter(|m| m.user_id() != own && !Network::is_bridge_bot(m.user_id().as_str())) {
                if rows.iter().any(|r| r.user_id == m.user_id().as_str()) {
                    continue;
                }
                rows.push(MemberRow {
                    user_id: m.user_id().to_string(),
                    name: display_names::clean(m.display_name().unwrap_or_else(|| m.user_id().localpart())),
                    avatar: m.avatar_url().map(|u| u.to_string()),
                });
            }
        }
        // `@room` is for the room messages go to.
        let send = self.send_timeline(generation, None).await?;
        let (room, own) = (send.room(), send.room().own_user_id().to_owned());
        rows.sort_by_cached_key(|m| m.name.to_lowercase());
        let can_mention_room = room.power_levels().await.is_ok_and(|l| l.user_can_trigger_room_notification(&own));
        Ok(RoomMembers { members: rows, can_mention_room })
    }

    /// The open chat's network and what it supports, for the text length warning: in a merged chat, those of the
    /// room messages go to (ask again when it changes).
    pub async fn composer_info(&self, generation: u64) -> Result<ComposerInfo> {
        let timeline = self.send_timeline(generation, None).await?;
        let room = timeline.room();
        let heroes: Vec<String> = room.heroes().await.iter().map(|h| h.user_id.to_string()).collect();
        let creators: Vec<String> = room.creators().unwrap_or_default().iter().map(|u| u.to_string()).collect();
        let network = Network::of_room(&creators, &heroes);
        Ok(ComposerInfo { features: self.features(&timeline), network, network_name: network.map(Network::display_name) })
    }

    /// Sends a recorded voice message: `m.audio` with the voice marker, duration and waveform (values 0 to 1).
    pub async fn send_voice(
        &self,
        generation: u64,
        bytes: Vec<u8>,
        mime: &str,
        duration_ms: u64,
        waveform: Vec<f32>,
        reply_to: Option<&str>,
    ) -> Result<()> {
        let timeline = self.send_timeline(generation, reply_to).await?;
        let mime: mime::Mime = mime.parse().map_err(|_| anyhow!("That recording has an unknown format"))?;
        if mime.type_() != mime::AUDIO {
            bail!("That recording isn't audio");
        }
        if let Some(features) = self.features(&timeline)
            && let Some(problem) = features.file_problem("m.audio", Some(mime.essence_str()), Some(bytes.len() as i64))
        {
            bail!(match problem {
                FileProblem::UnsupportedType => "This network doesn't take voice messages".to_owned(),
                FileProblem::TooLarge { max_size } => format!("That recording is too big for this network (the most is {})", human_size(max_size)),
            });
        }
        let extension = match mime.subtype().as_str() {
            "ogg" => "ogg",
            "webm" => "webm",
            "mp4" => "m4a",
            _ => "audio",
        };
        let info = BaseAudioInfo {
            duration: Some(Duration::from_millis(duration_ms)),
            size: UInt::new(bytes.len() as u64),
            waveform: Some(waveform.into_iter().map(|v| v.clamp(0.0, 1.0)).collect()),
        };
        let config = AttachmentConfig {
            in_reply_to: reply_to.map(OwnedEventId::try_from).transpose().context("bad event id")?,
            info: Some(AttachmentInfo::Voice(info)),
            ..Default::default()
        };
        let filename = format!("voice-message.{extension}");
        timeline
            .send_attachment(AttachmentSource::Data { bytes, filename }, mime, config)
            .await
            .context("sending the voice message")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mention(id: &str, name: &str) -> Mention {
        Mention { user_id: id.into(), name: name.into() }
    }

    #[test]
    fn names_become_matrix_to_links() {
        let users = [mention("@ana:s", "Ana Souza")];
        let (md, ids) = link_mentions("hi @Ana Souza, **ready**?", &users);
        assert_eq!(md, "hi [@Ana Souza](https://matrix.to/#/@ana:s), **ready**?");
        assert_eq!(ids, ["@ana:s"]);
    }

    #[test]
    fn the_longest_name_wins_and_prefixes_are_not_matched() {
        let users = [mention("@a:s", "Ann"), mention("@b:s", "Anna")];
        let (md, ids) = link_mentions("@Anna and @Ann but not @Annabel or mail@Ann", &users);
        assert_eq!(
            md,
            "[@Anna](https://matrix.to/#/@b:s) and [@Ann](https://matrix.to/#/@a:s) but not @Annabel or mail@Ann"
        );
        assert_eq!(ids, ["@b:s", "@a:s"]);
    }

    #[test]
    fn names_with_markdown_characters_are_escaped_and_missing_names_ignored() {
        let users = [mention("@x:s", "a_b*"), mention("@y:s", "Gone")];
        let (md, ids) = link_mentions("@a_b*", &users);
        assert_eq!(md, "[@a\\_b\\*](https://matrix.to/#/@x:s)");
        assert_eq!(ids, ["@x:s"]);
    }

    // omnia-android's MarkdownTextEditorStateTest: the link's text is the name the pill shows, escaped, never the
    // Matrix ID (chat previews, notifications and other clients show the text).
    #[test]
    fn a_mentions_link_text_is_the_persons_name_not_their_matrix_id() {
        let users = [mention("@instagram_1:server.org", "Ann [IG]_")];
        let (md, ids) = link_mentions("Hi @Ann [IG]_", &users);
        assert_eq!(md, "Hi [@Ann \\[IG\\]\\_](https://matrix.to/#/@instagram_1:server.org)");
        assert_eq!(ids, ["@instagram_1:server.org"]);
        let content = text_content("Hi @Ann [IG]_", &ComposerMentions { users: users.to_vec(), room: false }, false);
        let MessageType::Text(text) = &content.msgtype else { panic!("not text") };
        assert_eq!(text.body, "Hi @Ann [IG]_");
        assert!(!text.body.contains("instagram_1"));
    }

    #[test]
    fn a_message_with_mentions_has_html_pills_and_a_plain_body() {
        let users = ComposerMentions { users: vec![mention("@ana:s", "Ana")], room: false };
        let content = text_content("@Ana look", &users, false);
        let MessageType::Text(text) = &content.msgtype else { panic!("not text") };
        assert_eq!(text.body, "@Ana look");
        let html = text.formatted.as_ref().expect("html").body.clone();
        assert!(html.contains(r#"<a href="https://matrix.to/#/@ana:s">@Ana</a>"#), "{html}");
        let mentions = content.mentions.expect("m.mentions");
        assert_eq!(mentions.user_ids.len(), 1);
        assert!(!mentions.room);
    }

    #[test]
    fn room_mentions_need_the_right_and_the_word() {
        let wants = ComposerMentions { users: vec![], room: true };
        assert!(text_content("@room hello", &wants, true).mentions.is_some_and(|m| m.room));
        assert!(text_content("@room hello", &wants, false).mentions.is_none());
        assert!(text_content("hello @rooms", &wants, true).mentions.is_none());
        assert!(text_content("plain", &ComposerMentions::default(), true).mentions.is_none());
    }
}
