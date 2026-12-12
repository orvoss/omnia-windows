//! Settings → Notifications' Matrix side (omnia-android's `OmniaNotificationsPresenter` and Element's default screens):
//! the default for one-to-one and group chats, and the chats muted from the chat list. All of it is the account's room
//! push rules, so every device and the server's push see the same.

use anyhow::{Result, anyhow, bail};
use matrix_sdk::notification_settings::{IsEncrypted, IsOneToOne, RoomNotificationMode};
use serde::Serialize;

use super::Omnia;
use crate::omnia::display_names;

/// What a chat notifies for by default, and the chats muted by hand.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationDefaults {
    /// `all`, `mentions` or `mute`.
    pub one_to_one: &'static str,
    pub group: &'static str,
    pub muted: Vec<MutedChat>,
}

/// A chat whose own notification mode is mute.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MutedChat {
    pub room_id: String,
    pub name: String,
}

pub fn mode_name(mode: RoomNotificationMode) -> &'static str {
    match mode {
        RoomNotificationMode::AllMessages => "all",
        RoomNotificationMode::MentionsAndKeywordsOnly => "mentions",
        RoomNotificationMode::Mute => "mute",
    }
}

pub fn parse_mode(name: &str) -> Option<RoomNotificationMode> {
    match name {
        "all" => Some(RoomNotificationMode::AllMessages),
        "mentions" => Some(RoomNotificationMode::MentionsAndKeywordsOnly),
        "mute" => Some(RoomNotificationMode::Mute),
        _ => None,
    }
}

impl Omnia {
    /// The default notification mode for one-to-one and group chats, and the chats whose own mode is mute, by name (each
    /// room of a merged chat on its own, as on the phone). Timed mutes are the same rule with an end time kept elsewhere.
    pub async fn notification_defaults(&self) -> Result<NotificationDefaults> {
        let settings = self.client.notification_settings().await;
        // Element reads the unencrypted rule; the two are kept the same when set here.
        let one_to_one = settings.get_default_room_notification_mode(IsEncrypted::No, IsOneToOne::Yes).await;
        let group = settings.get_default_room_notification_mode(IsEncrypted::No, IsOneToOne::No).await;
        let mut muted = Vec::new();
        for id in settings.get_rooms_with_user_defined_rules(Some(true)).await {
            let Ok(room_id) = matrix_sdk::ruma::RoomId::parse(&id) else { continue };
            if settings.get_user_defined_room_notification_mode(&room_id).await != Some(RoomNotificationMode::Mute) {
                continue;
            }
            let Some(room) = self.client.get_room(&room_id) else { continue };
            if room.state() != matrix_sdk::RoomState::Joined {
                continue;
            }
            let name = match room.cached_display_name() {
                Some(name) => name.to_string(),
                None => room.display_name().await.map(|n| n.to_string()).unwrap_or_else(|_| id.clone()),
            };
            muted.push(MutedChat { room_id: id, name: display_names::clean(&name) });
        }
        muted.sort_by_key(|m| m.name.to_lowercase());
        Ok(NotificationDefaults { one_to_one: mode_name(one_to_one), group: mode_name(group), muted })
    }

    /// Sets what one-to-one (or group) chats notify for by default: `all`, `mentions` or `mute`; encrypted and
    /// unencrypted rooms alike.
    pub async fn set_default_notification_mode(&self, one_to_one: bool, mode: &str) -> Result<()> {
        let Some(mode) = parse_mode(mode) else { bail!("Unknown notification setting") };
        let settings = self.client.notification_settings().await;
        let one_to_one = if one_to_one { IsOneToOne::Yes } else { IsOneToOne::No };
        for encrypted in [IsEncrypted::No, IsEncrypted::Yes] {
            settings
                .set_default_room_notification_mode(encrypted, one_to_one, mode)
                .await
                .map_err(|e| anyhow!("Couldn't change the notifications: {e}"))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_have_names_both_ways() {
        for name in ["all", "mentions", "mute"] {
            assert_eq!(mode_name(parse_mode(name).unwrap()), name);
        }
        assert_eq!(parse_mode("default"), None);
    }
}
