//! The account's other sessions (devices) and blocked people, for Settings.

use anyhow::{Context, Result, anyhow};
use matrix_sdk::ruma::api::client::uiaa;
use matrix_sdk::ruma::{OwnedDeviceId, UserId};
use serde::Serialize;

use super::Omnia;
use crate::omnia::display_names;

/// One of the account's sessions (Matrix devices).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub device_id: String,
    pub name: Option<String>,
    /// When it was last online (ms) and from where, as the server saw it.
    pub last_seen_at: Option<i64>,
    pub last_seen_ip: Option<String>,
    /// This computer.
    pub current: bool,
    /// Verified with cross-signing (its messages are trusted); `None` when the encryption keys aren't known.
    pub verified: Option<bool>,
}

/// Someone the user blocked (Matrix's ignored users): their messages and invites don't show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockedUser {
    pub user_id: String,
    pub name: Option<String>,
}

impl Omnia {
    /// The account's sessions, this one first, then the most recently seen.
    pub async fn sessions(&self) -> Result<Vec<Session>> {
        let response = self.client.devices().await.context("Couldn't get your sessions")?;
        let own = self.client.device_id().map(|d| d.to_owned());
        let user = self.client.user_id().context("not signed in")?.to_owned();
        let devices = self.client.encryption().get_user_devices(&user).await.ok();
        let mut sessions: Vec<Session> = response
            .devices
            .into_iter()
            .map(|d| Session {
                current: own.as_deref() == Some(&*d.device_id),
                verified: devices.as_ref().and_then(|all| all.get(&d.device_id)).map(|dev| dev.is_verified()),
                device_id: d.device_id.to_string(),
                name: d.display_name.filter(|n| !n.trim().is_empty()),
                last_seen_at: d.last_seen_ts.map(|t| i64::from(t.0)),
                last_seen_ip: d.last_seen_ip,
            })
            .collect();
        sessions.sort_by(|a, b| b.current.cmp(&a.current).then(b.last_seen_at.cmp(&a.last_seen_at)));
        Ok(sessions)
    }

    /// Signs another session out, with the account's password (the server asks for it).
    pub async fn sign_out_session(&self, device_id: &str, password: &str) -> Result<()> {
        if self.client.device_id().is_some_and(|d| d.as_str() == device_id) {
            return Err(anyhow!("Sign this computer out from Settings → Account."));
        }
        let devices = [OwnedDeviceId::from(device_id)];
        let user = self.client.user_id().context("not signed in")?.to_owned();
        match self.client.delete_devices(&devices, None).await {
            Ok(_) => return Ok(()),
            Err(e) => {
                let Some(info) = e.as_uiaa_response() else { return Err(anyhow!("Couldn't sign it out: {e}")) };
                let mut auth = uiaa::Password::new(
                    uiaa::UserIdentifier::Matrix(uiaa::MatrixUserIdentifier::new(user.to_string())),
                    password.to_owned(),
                );
                auth.session = info.session.clone();
                self.client.delete_devices(&devices, Some(uiaa::AuthData::Password(auth))).await.map_err(|e| {
                    if e.as_uiaa_response().is_some() {
                        anyhow!("That password isn't right.")
                    } else {
                        anyhow!("Couldn't sign it out: {e}")
                    }
                })?;
            }
        }
        Ok(())
    }

    /// Renames a session (what other sessions and people's verification see).
    pub async fn rename_session(&self, device_id: &str, name: &str) -> Result<()> {
        let device = OwnedDeviceId::from(device_id);
        self.client.rename_device(&device, name.trim()).await.map_err(|e| anyhow!("Couldn't rename it: {e}"))?;
        Ok(())
    }

    /// The people the user blocked, with their names where the server knows them.
    pub async fn blocked_users(&self) -> Result<Vec<BlockedUser>> {
        let ids = self.client.subscribe_to_ignore_user_list_changes().get();
        let mut users = Vec::with_capacity(ids.len());
        for id in ids {
            let name = match UserId::parse(&id) {
                Ok(user) => self
                    .client
                    .account()
                    .fetch_user_profile_of(&user)
                    .await
                    .ok()
                    .and_then(|p| p.get("displayname").and_then(|v| v.as_str()).map(display_names::clean))
                    .filter(|n| !n.trim().is_empty()),
                Err(_) => None,
            };
            users.push(BlockedUser { user_id: id, name });
        }
        users.sort_by_key(|u| u.name.clone().unwrap_or_else(|| u.user_id.clone()).to_lowercase());
        Ok(users)
    }

    /// Blocks or unblocks someone. A block hides their messages and invites everywhere, on every device.
    pub async fn set_blocked(&self, user_id: &str, blocked: bool) -> Result<()> {
        let user = UserId::parse(user_id).context("bad user id")?;
        let account = self.client.account();
        if blocked {
            account.ignore_user(&user).await.map_err(|e| anyhow!("Couldn't block them: {e}"))?;
        } else {
            account.unignore_user(&user).await.map_err(|e| anyhow!("Couldn't unblock them: {e}"))?;
        }
        Ok(())
    }
}
