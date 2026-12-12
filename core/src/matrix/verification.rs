//! Verifying this session with another of the user's devices (the phone), by comparing emoji (SAS), like the phone's
//! "Verify with another device". Either side can start it: this computer asks every other session, or the phone
//! asks and this computer accepts. One verification at a time; what it's doing goes to the UI as
//! [`CoreEvent::DeviceVerification`].

use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use futures_util::StreamExt;
use matrix_sdk::Client;
use matrix_sdk::encryption::verification::{
    SasState, SasVerification, Verification, VerificationRequest, VerificationRequestState,
};
use matrix_sdk::ruma::events::key::verification::cancel::CancelCode;
use matrix_sdk::ruma::events::key::verification::request::ToDeviceKeyVerificationRequestEvent;
use serde::Serialize;
use tracing::warn;

use super::Omnia;
use crate::events::{CoreEvent, Sink};

/// Where a verification is, for the UI.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum VerifyState {
    /// Another session (`device`, its name or ID) asks to verify this one: Accept or Decline.
    Incoming { device: String },
    /// This computer asked; waiting for another session to accept.
    Waiting,
    /// Accepted; the emoji are on their way.
    Starting,
    /// Compare these with the other session's: (emoji, its name).
    Emojis { emojis: Vec<(String, String)> },
    /// Confirmed here; waiting for the other session to confirm.
    Confirmed,
    Done,
    /// Ended without verifying: why, in a sentence.
    Cancelled { reason: String },
}

#[derive(Default)]
struct Active {
    request: Option<VerificationRequest>,
    sas: Option<SasVerification>,
}

/// The verification under way, if any.
#[derive(Default, Clone)]
pub struct Verifier {
    active: Arc<Mutex<Active>>,
}

impl Verifier {
    fn emit(sink: &Sink, state: VerifyState) {
        sink(CoreEvent::DeviceVerification { state });
    }

    /// Follows `request` until it ends, starting or accepting the emoji when it's ready.
    fn follow(&self, request: VerificationRequest, sink: Sink) {
        *self.active.lock().unwrap_or_else(|e| e.into_inner()) = Active { request: Some(request.clone()), sas: None };
        let verifier = self.clone();
        tokio::spawn(async move {
            let mut changes = request.changes();
            let mut state = Some(request.state());
            loop {
                let Some(current) = state.take() else { break };
                match current {
                    VerificationRequestState::Created { .. } => Self::emit(&sink, VerifyState::Waiting),
                    VerificationRequestState::Requested { other_device_data, .. } => {
                        let device = other_device_data.display_name().unwrap_or(other_device_data.device_id().as_str()).to_owned();
                        Self::emit(&sink, VerifyState::Incoming { device });
                    }
                    VerificationRequestState::Ready { .. } => {
                        Self::emit(&sink, VerifyState::Starting);
                        if request.we_started() {
                            match request.start_sas().await {
                                Ok(Some(sas)) => verifier.follow_sas(sas, sink.clone()),
                                Ok(None) => warn!("The other session can't compare emoji"),
                                Err(e) => warn!("Couldn't start comparing emoji: {e}"),
                            }
                        }
                    }
                    VerificationRequestState::Transitioned { verification: Verification::SasV1(sas) } => {
                        verifier.follow_sas(sas, sink.clone());
                    }
                    VerificationRequestState::Transitioned { .. } => {}
                    VerificationRequestState::Done => {
                        Self::emit(&sink, VerifyState::Done);
                        break;
                    }
                    VerificationRequestState::Cancelled(info) => {
                        Self::emit(&sink, VerifyState::Cancelled { reason: cancel_reason(info.cancel_code(), info.cancelled_by_us()) });
                        break;
                    }
                }
                state = changes.next().await;
            }
        });
    }

    /// Follows the emoji comparison: accepts it if the other side started it, shows the emoji, and says how it ended.
    fn follow_sas(&self, sas: SasVerification, sink: Sink) {
        {
            let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
            // One emoji comparison per request (the request's state can report it again).
            if active.sas.is_some() {
                return;
            }
            active.sas = Some(sas.clone());
        }
        tokio::spawn(async move {
            if !sas.we_started()
                && let Err(e) = sas.accept().await
            {
                warn!("Couldn't accept comparing emoji: {e}");
            }
            let mut changes = sas.changes();
            let mut state = Some(sas.state());
            while let Some(current) = state.take() {
                match current {
                    SasState::KeysExchanged { .. } => {
                        let emojis = sas
                            .emoji()
                            .map(|e| e.iter().map(|e| (e.symbol.to_owned(), e.description.to_owned())).collect())
                            .unwrap_or_default();
                        Self::emit(&sink, VerifyState::Emojis { emojis });
                    }
                    SasState::Confirmed => Self::emit(&sink, VerifyState::Confirmed),
                    SasState::Done { .. } => {
                        Self::emit(&sink, VerifyState::Done);
                        break;
                    }
                    SasState::Cancelled(info) => {
                        Self::emit(&sink, VerifyState::Cancelled { reason: cancel_reason(info.cancel_code(), info.cancelled_by_us()) });
                        break;
                    }
                    _ => {}
                }
                state = changes.next().await;
            }
        });
    }

    /// Listens for other sessions of the user asking to verify this one.
    pub fn listen(&self, client: &Client, sink: Sink) {
        let verifier = self.clone();
        client.add_event_handler(move |event: ToDeviceKeyVerificationRequestEvent, client: Client| {
            let (verifier, sink) = (verifier.clone(), sink.clone());
            async move {
                if Some(event.sender.as_ref()) != client.user_id() {
                    return;
                }
                let flow = event.content.transaction_id.to_string();
                if let Some(request) = client.encryption().get_verification_request(&event.sender, &flow).await {
                    verifier.follow(request, sink);
                }
            }
        });
    }
}

/// A cancellation's reason as a sentence.
fn cancel_reason(code: &CancelCode, by_us: bool) -> String {
    match code {
        CancelCode::MismatchedSas => "The emoji didn't match, so this session wasn't verified.",
        CancelCode::Timeout => "It took too long. Try again.",
        CancelCode::Accepted => "Another session answered first.",
        _ if by_us => "Verification cancelled.",
        _ => "The other session cancelled.",
    }
    .to_owned()
}

impl Omnia {
    /// Asks the user's other sessions to verify this one.
    pub async fn start_device_verification(&self) -> Result<()> {
        let user = self.client.user_id().context("not signed in")?.to_owned();
        let identity = self
            .client
            .encryption()
            .get_user_identity(&user)
            .await
            .context("Couldn't read your encryption identity")?
            .ok_or_else(|| anyhow!("Your other sessions aren't set up for verifying yet. Use your recovery key."))?;
        // The request only goes to sessions already verified (signed by the user's cross-signing key).
        let own_device = self.client.device_id().map(|d| d.to_owned());
        let devices = self.client.encryption().get_user_devices(&user).await.context("Couldn't read your sessions")?;
        if !devices.devices().any(|d| Some(d.device_id()) != own_device.as_deref() && d.is_cross_signed_by_owner()) {
            return Err(anyhow!("None of your other sessions is verified, so none can verify this one. Use your recovery key."));
        }
        let request = identity.request_verification().await.context("Couldn't ask your other sessions")?;
        self.verifier.follow(request, self.sink.clone());
        Ok(())
    }

    /// Accepts another session's request to verify this one.
    pub async fn accept_device_verification(&self) -> Result<()> {
        let request = self.verifier.active.lock().unwrap_or_else(|e| e.into_inner()).request.clone().context("Nothing to accept")?;
        request.accept().await.context("Couldn't accept")?;
        Ok(())
    }

    /// The emoji match (`true`) or don't.
    pub async fn confirm_emojis(&self, matching: bool) -> Result<()> {
        let sas = self.verifier.active.lock().unwrap_or_else(|e| e.into_inner()).sas.clone().context("No emoji to compare")?;
        if matching { sas.confirm().await } else { sas.mismatch().await }.context("Couldn't answer")?;
        Ok(())
    }

    /// Stops the verification under way.
    pub async fn cancel_device_verification(&self) -> Result<()> {
        let active = std::mem::take(&mut *self.verifier.active.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some(sas) = active.sas {
            let _ = sas.cancel().await;
        }
        if let Some(request) = active.request
            && !request.is_done()
            && !request.is_cancelled()
        {
            let _ = request.cancel().await;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_why_a_verification_ended() {
        assert_eq!(cancel_reason(&CancelCode::User, true), "Verification cancelled.");
        assert_eq!(cancel_reason(&CancelCode::User, false), "The other session cancelled.");
        assert_eq!(cancel_reason(&CancelCode::MismatchedSas, true), "The emoji didn't match, so this session wasn't verified.");
        assert_eq!(cancel_reason(&CancelCode::Timeout, false), "It took too long. Try again.");
        assert_eq!(
            serde_json::to_value(VerifyState::Emojis { emojis: vec![("🐶".into(), "Dog".into())] }).unwrap(),
            serde_json::json!({"type": "emojis", "emojis": [["🐶", "Dog"]]})
        );
    }
}
