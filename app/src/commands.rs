//! The UI's commands. Errors go back as plain sentences the UI can show.

use omnia_core::Omnia;
use omnia_core::matrix::chat::{AdReport, FileSource, MessageActions};
use omnia_core::omnia::reported_ads::{AdFilter, HiddenAd};
use omnia_core::matrix::composer::{ComposerInfo, ComposerMentions, RoomMembers};
use omnia_core::matrix::omnia_data::SettingsChange;
use omnia_core::omnia::arrange::{ListFilter, View};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::{AppState, sink};

fn shown(e: anyhow::Error) -> String {
    tracing::warn!("{e:#}");
    e.to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppInfo {
    /// The build's version (CI sets it per build, e.g. `0.1.0-42`), which the updater compares.
    version: String,
    /// AGPL: anyone with a build can get its source.
    source: &'static str,
    homeserver: String,
}

#[tauri::command]
pub fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        source: env!("CARGO_PKG_REPOSITORY"),
        homeserver: omnia_core::config::homeserver_url(),
    }
}

/// Where `<video>` plays from on Linux (`stream_http`): `http://127.0.0.1:<port>/<secret>`. `None` elsewhere, when the
/// server couldn't start, and for any window but the main one, so the secret stays with omnia's own page.
#[tauri::command]
pub fn stream_base(webview: tauri::Webview, app: AppHandle) -> Option<String> {
    if webview.label() != "main" {
        return None;
    }
    app.try_state::<crate::stream::StreamBase>().map(|base| base.0.clone())
}

/// Signs back in with the saved session. Returns the user id, or `None` to show sign-in.
#[tauri::command]
pub async fn restore_session(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>, String> {
    let mut slot = state.omnia.write().await;
    if let Some(omnia) = slot.as_ref() {
        // The window was reloaded; the session is still running.
        return Ok(Some(omnia.user_id()));
    }
    let Some(omnia) = Omnia::restore(sink(&app)).await.map_err(shown)? else { return Ok(None) };
    crate::desktop::session_started(&app, &omnia);
    let user = omnia.user_id();
    *slot = Some(omnia);
    Ok(Some(user))
}

#[tauri::command]
pub async fn login(
    app: AppHandle,
    state: State<'_, AppState>,
    homeserver: Option<String>,
    user: String,
    password: String,
) -> Result<String, String> {
    let mut slot = state.omnia.write().await;
    if let Some(old) = slot.take() {
        let _ = old.logout().await;
    }
    let hs = homeserver.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if let Some(hs) = hs {
        omnia_core::config::configure_for_login(hs, &user).await.map_err(shown)?;
    } else if !omnia_core::config::is_configured() {
        return Err("Enter your homeserver URL".to_owned());
    }
    let omnia = Omnia::login(&user, &password, sink(&app)).await.map_err(shown)?;
    crate::desktop::session_started(&app, &omnia);
    let user = omnia.user_id();
    *slot = Some(omnia);
    Ok(user)
}

#[tauri::command]
pub async fn logout(state: State<'_, AppState>) -> Result<(), String> {
    let omnia = state.omnia.write().await.take();
    match omnia {
        Some(omnia) => omnia.logout().await.map_err(shown),
        None => Ok(()),
    }
}

#[tauri::command]
pub async fn recover(state: State<'_, AppState>, key: String) -> Result<(), String> {
    state.session().await?.recover(&key).await.map_err(shown)
}

/// Sends the whole chat list again: the window's list was out of step with the core's (`reason` says how).
#[tauri::command]
pub async fn resend_chat_list(state: State<'_, AppState>, reason: String) -> Result<(), String> {
    tracing::warn!("The window's chat list was out of step ({reason}); sending it whole");
    state.session().await?.resend_chat_list();
    Ok(())
}

/// Sends the whole chat list and every synced setting again, for a window that was reloaded.
#[tauri::command]
pub async fn resend_state(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.resend_state();
    Ok(())
}

/// Shows a view of the chat list (`inbox`, `archive`, ...), filtered to a network (a bridge name) and by the filter
/// chips, and/or inside a folder.
#[tauri::command]
pub async fn set_chat_list_view(
    state: State<'_, AppState>,
    view: View,
    network: Option<String>,
    filters: Option<Vec<ListFilter>>,
    folder: Option<String>,
) -> Result<(), String> {
    state.session().await?.set_selection(view, network.as_deref(), filters.unwrap_or_default(), folder);
    Ok(())
}

/// This computer's colours and chat style (also before signing in).
#[tauri::command]
pub fn appearance() -> omnia_core::omnia::appearance::Appearance {
    omnia_core::matrix::appearance::local()
}

/// What one-to-one and group chats notify for by default, and the chats muted by hand (Settings → Notifications).
#[tauri::command]
pub async fn notification_defaults(state: State<'_, AppState>) -> Result<omnia_core::matrix::notification_defaults::NotificationDefaults, String> {
    state.session().await?.notification_defaults().await.map_err(shown)
}

/// Sets what one-to-one (or group) chats notify for by default: `all`, `mentions` or `mute`.
#[tauri::command]
pub async fn set_default_notification_mode(state: State<'_, AppState>, one_to_one: bool, mode: String) -> Result<(), String> {
    state.session().await?.set_default_notification_mode(one_to_one, &mode).await.map_err(shown)
}

/// The last day's WhatsApp statuses, by person (Stories above the WhatsApp view's chats).
#[tauri::command]
pub async fn whatsapp_stories(state: State<'_, AppState>) -> Result<Vec<omnia_core::omnia::whatsapp_stories::StoryPerson>, String> {
    state.session().await?.whatsapp_stories().await.map_err(shown)
}

/// The signed-in user's name and picture (Settings' profile).
#[tauri::command]
pub async fn my_profile(state: State<'_, AppState>) -> Result<omnia_core::matrix::profile::MyProfile, String> {
    state.session().await?.my_profile().await.map_err(shown)
}

/// Makes the picture (the request's raw body) the user's own and returns its `mxc://` URL.
#[tauri::command]
pub async fn set_my_avatar(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("No picture was sent".to_owned());
    };
    state.session().await?.set_my_avatar(bytes.clone()).await.map_err(shown)
}

/// Changes the colours and chat style, here and on the account (the newest change wins on other devices).
#[tauri::command]
pub async fn set_appearance(state: State<'_, AppState>, appearance: omnia_core::omnia::appearance::Appearance) -> Result<(), String> {
    state.session().await?.set_appearance(appearance).await.map_err(shown)
}

/// The chat menu's "Show deleted and hidden messages" (lib/messageVisibility.ts keeps the choice on this computer).
#[tauri::command]
pub fn set_show_hidden_messages(show: bool) {
    omnia_core::omnia::message_visibility::set_shown(show);
}

/// The VS Code colour themes imported on this computer (lib/vscode-theme.ts's `LibraryTheme`s).
#[tauri::command]
pub fn themes() -> Vec<serde_json::Value> {
    omnia_core::matrix::themes::list()
}

/// Keeps imported themes on this computer, each replacing one with the same name.
#[tauri::command]
pub fn add_themes(themes: Vec<serde_json::Value>) -> Result<(), String> {
    omnia_core::matrix::themes::add(&themes).map_err(shown)
}

#[tauri::command]
pub fn remove_theme(name: String) -> Result<(), String> {
    omnia_core::matrix::themes::remove(&name).map_err(shown)
}

/// Searches Open VSX for VS Code colour theme extensions (or lists popular themes when `query` is empty).
#[tauri::command]
pub async fn search_marketplace_themes(
    query: String,
    offset: u32,
) -> Result<omnia_core::theme_marketplace::MarketplacePage, String> {
    omnia_core::theme_marketplace::search(&query, offset).await.map_err(shown)
}

/// Downloads a `.vsix` package from Open VSX and returns its raw bytes to the UI for theme parsing.
#[tauri::command]
pub async fn download_marketplace_theme(url: String) -> Result<tauri::ipc::Response, String> {
    let bytes = omnia_core::theme_marketplace::download_vsix(&url).await.map_err(shown)?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Changes omnia's synced settings; see `SettingsChange` for what the UI can send.
#[tauri::command]
pub async fn change_settings(state: State<'_, AppState>, change: SettingsChange) -> Result<(), String> {
    state.session().await?.change_settings(change).await.map_err(shown)
}

#[tauri::command]
pub async fn set_pinned(state: State<'_, AppState>, rooms: Vec<String>, pinned: bool) -> Result<(), String> {
    state.session().await?.set_pinned(&rooms, pinned).await.map_err(shown)
}

#[tauri::command]
pub async fn set_low_priority(state: State<'_, AppState>, rooms: Vec<String>, low_priority: bool) -> Result<(), String> {
    state.session().await?.set_low_priority(&rooms, low_priority).await.map_err(shown)
}

#[tauri::command]
pub async fn open_room(state: State<'_, AppState>, room_id: String) -> Result<u64, String> {
    state.session().await?.open_room(&room_id).await.map_err(shown)
}

#[tauri::command]
pub async fn close_room(state: State<'_, AppState>, generation: u64) -> Result<(), String> {
    state.session().await?.close_room(generation).await;
    Ok(())
}

#[tauri::command]
pub async fn paginate_back(state: State<'_, AppState>, generation: u64) -> Result<(), String> {
    state.session().await?.paginate_back(generation).await.map_err(shown)
}

/// Sends a Markdown message, as a reply to `reply_to` (an event id) if given, with the mentions picked in the
/// composer.
#[tauri::command]
pub async fn send_text(
    state: State<'_, AppState>,
    generation: u64,
    body: String,
    reply_to: Option<String>,
    mentions: Option<ComposerMentions>,
    translate_to: Option<String>,
) -> Result<(), String> {
    let mentions = mentions.unwrap_or_default();
    let session = state.session().await?;
    session.send_text_in(generation, &body, reply_to.as_deref(), &mentions, translate_to.as_deref()).await.map_err(shown)
}

/// This computer's translation settings and the reader's language.
#[tauri::command]
pub async fn translation_info(state: State<'_, AppState>) -> Result<omnia_core::matrix::translation::TranslationInfo, String> {
    Ok(state.session().await?.translation_info())
}

#[tauri::command]
pub async fn change_translation(
    state: State<'_, AppState>,
    change: omnia_core::matrix::translation::TranslationChange,
) -> Result<omnia_core::matrix::translation::TranslationInfo, String> {
    Ok(state.session().await?.change_translation(change).await)
}

/// Tries a Gemini key (the saved one when `key` is blank) with one short translation.
#[tauri::command]
pub async fn check_gemini_key(
    state: State<'_, AppState>,
    key: String,
) -> Result<omnia_core::omnia::translation::GeminiKeyCheck, String> {
    state.session().await?.check_gemini_key(&key).await.map_err(shown)
}

/// Translates texts into `target` (the reader's language when `None`).
#[tauri::command]
pub async fn translate(
    state: State<'_, AppState>,
    texts: Vec<String>,
    target: Option<String>,
) -> Result<omnia_core::omnia::translation::Answer, String> {
    Ok(state.session().await?.translate(texts, target).await)
}

/// The language most of `texts` are in.
#[tauri::command]
pub async fn detect_language(state: State<'_, AppState>, texts: Vec<String>) -> Result<Option<String>, String> {
    Ok(state.session().await?.detect_language(texts).await)
}

/// The open chat's members for the composer's `@` list.
#[tauri::command]
pub async fn room_members(state: State<'_, AppState>, generation: u64) -> Result<RoomMembers, String> {
    state.session().await?.room_members(generation).await.map_err(shown)
}

/// The open chat's network and its features, for the composer.
#[tauri::command]
pub async fn composer_info(state: State<'_, AppState>, generation: u64) -> Result<ComposerInfo, String> {
    state.session().await?.composer_info(generation).await.map_err(shown)
}

/// Sends a recorded voice message: the request's raw body is the audio, with `x-omnia-generation`,
/// `x-omnia-mime`, `x-omnia-duration` (ms), `x-omnia-waveform` (comma-separated 0 to 1 values) and, if any,
/// `x-omnia-reply-to` headers.
#[tauri::command]
pub async fn send_voice(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("No recording was sent".to_owned());
    };
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(percent_decode);
    let generation: u64 = header("x-omnia-generation").and_then(|g| g.parse().ok()).ok_or("No chat is open")?;
    let mime = header("x-omnia-mime").unwrap_or_else(|| "audio/ogg".to_owned());
    let duration_ms: u64 = header("x-omnia-duration").and_then(|d| d.parse().ok()).unwrap_or(0);
    let waveform: Vec<f32> =
        header("x-omnia-waveform").unwrap_or_default().split(',').filter_map(|v| v.trim().parse().ok()).collect();
    state
        .session()
        .await?
        .send_voice(generation, bytes.clone(), &mime, duration_ms, waveform, header("x-omnia-reply-to").as_deref())
        .await
        .map_err(shown)
}

/// Sends a file: the request's raw body, with `x-omnia-generation`, `x-omnia-filename` and, if any,
/// `x-omnia-caption`, `x-omnia-reply-to` and `x-omnia-translate-to` (the chat's outgoing translation) headers (the
/// last four URL-encoded).
#[tauri::command]
pub async fn send_file(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("No file was sent".to_owned());
    };
    let header = |name: &str| {
        request
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(percent_decode)
    };
    let generation: u64 = header("x-omnia-generation").and_then(|g| g.parse().ok()).ok_or("No chat is open")?;
    let filename = header("x-omnia-filename").filter(|f| !f.is_empty()).unwrap_or_else(|| "file".to_owned());
    let file = FileSource::Bytes { bytes: bytes.clone(), filename };
    state
        .session()
        .await?
        .send_file(
            generation,
            file,
            header("x-omnia-caption"),
            header("x-omnia-reply-to").as_deref(),
            header("x-omnia-translate-to").filter(|l| !l.is_empty()).as_deref(),
        )
        .await
        .map_err(shown)
}

pub(crate) fn percent_decode(s: &str) -> String {
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1).copied().and_then(hex), bytes.get(i + 2).copied().and_then(hex)) {
            (b'%', Some(high), Some(low)) => {
                out.push(high << 4 | low);
                i += 3;
            }
            (b, _, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn headers_are_percent_decoded() {
        assert_eq!(super::percent_decode("caf%C3%A9%20%F0%9F%91%8D"), "café 👍");
        assert_eq!(super::percent_decode("100%"), "100%");
        assert_eq!(super::percent_decode("%zz%4"), "%zz%4");
    }
}

#[tauri::command]
pub async fn edit_message(
    state: State<'_, AppState>,
    generation: u64,
    id: String,
    body: String,
    mentions: Option<ComposerMentions>,
) -> Result<(), String> {
    state.session().await?.edit(generation, &id, &body, &mentions.unwrap_or_default()).await.map_err(shown)
}

#[tauri::command]
pub async fn remove_message(state: State<'_, AppState>, generation: u64, id: String) -> Result<(), String> {
    state.session().await?.remove(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn toggle_reaction(state: State<'_, AppState>, generation: u64, id: String, key: String) -> Result<(), String> {
    state.session().await?.toggle_reaction(generation, &id, &key).await.map_err(shown)
}

#[tauri::command]
pub async fn vote(state: State<'_, AppState>, generation: u64, id: String, answers: Vec<String>) -> Result<(), String> {
    state.session().await?.vote(generation, &id, answers).await.map_err(shown)
}

#[tauri::command]
pub async fn end_poll(state: State<'_, AppState>, generation: u64, id: String) -> Result<(), String> {
    state.session().await?.end_poll(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn retry_send(state: State<'_, AppState>, generation: u64, id: String) -> Result<(), String> {
    state.session().await?.retry_send(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn cancel_send(state: State<'_, AppState>, generation: u64, id: String) -> Result<(), String> {
    state.session().await?.cancel_send(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn message_actions(state: State<'_, AppState>, generation: u64, id: String) -> Result<MessageActions, String> {
    state.session().await?.message_actions(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn spaces(state: State<'_, AppState>) -> Result<Vec<omnia_core::matrix::spaces::Space>, String> {
    Ok(state.session().await?.spaces().await)
}

#[tauri::command]
pub async fn space_children(state: State<'_, AppState>, space_id: String) -> Result<Vec<omnia_core::matrix::spaces::SpaceChild>, String> {
    state.session().await?.space_children(&space_id).await.map_err(shown)
}

#[tauri::command]
pub async fn create_space(state: State<'_, AppState>, name: String, topic: String) -> Result<String, String> {
    state.session().await?.create_space(&name, &topic).await.map_err(shown)
}

#[tauri::command]
pub async fn start_device_verification(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.start_device_verification().await.map_err(shown)
}

#[tauri::command]
pub async fn accept_device_verification(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.accept_device_verification().await.map_err(shown)
}

#[tauri::command]
pub async fn confirm_emojis(state: State<'_, AppState>, matching: bool) -> Result<(), String> {
    state.session().await?.confirm_emojis(matching).await.map_err(shown)
}

#[tauri::command]
pub async fn cancel_device_verification(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.cancel_device_verification().await.map_err(shown)
}

/// Sends a bug report (and the crash it's about, if any) to omnia's server, with the recent logs if `logs`.
#[tauri::command]
pub async fn send_bug_report(
    app: AppHandle,
    state: State<'_, AppState>,
    text: String,
    logs: bool,
    crash: Option<String>,
) -> Result<(), String> {
    let session = state.omnia.read().await.clone();
    let report = omnia_core::bug_report::Report {
        text,
        version: app.package_info().version.to_string(),
        user_id: session.as_ref().map(|o| o.user_id()),
        device_id: session.as_ref().and_then(|o| o.device_id()),
        logs,
        crash,
    };
    let data_dir = omnia_core::matrix::store::data_dir();
    omnia_core::bug_report::send(&report, &data_dir.join("logs")).await.map_err(shown)
}

/// The crash from the last run, if any, to offer reporting it (once).
#[tauri::command]
pub fn take_crash() -> Option<omnia_core::bug_report::Crash> {
    omnia_core::bug_report::take_crash(&omnia_core::matrix::store::data_dir())
}

#[tauri::command]
pub async fn search_people(state: State<'_, AppState>, query: String) -> Result<Vec<omnia_core::matrix::details::Person>, String> {
    state.session().await?.search_people(&query).await.map_err(shown)
}

#[tauri::command]
pub async fn create_room(state: State<'_, AppState>, name: String, topic: String, invite: Vec<String>) -> Result<String, String> {
    state.session().await?.create_room(&name, &topic, &invite).await.map_err(shown)
}

#[tauri::command]
pub async fn sessions(state: State<'_, AppState>) -> Result<Vec<omnia_core::matrix::account::Session>, String> {
    state.session().await?.sessions().await.map_err(shown)
}

#[tauri::command]
pub async fn sign_out_session(state: State<'_, AppState>, device_id: String, password: String) -> Result<(), String> {
    state.session().await?.sign_out_session(&device_id, &password).await.map_err(shown)
}

#[tauri::command]
pub async fn rename_session(state: State<'_, AppState>, device_id: String, name: String) -> Result<(), String> {
    state.session().await?.rename_session(&device_id, &name).await.map_err(shown)
}

#[tauri::command]
pub async fn blocked_users(state: State<'_, AppState>) -> Result<Vec<omnia_core::matrix::account::BlockedUser>, String> {
    state.session().await?.blocked_users().await.map_err(shown)
}

#[tauri::command]
pub async fn set_blocked(state: State<'_, AppState>, user_id: String, blocked: bool) -> Result<(), String> {
    state.session().await?.set_blocked(&user_id, blocked).await.map_err(shown)
}

#[tauri::command]
pub async fn telegram_comments(
    state: State<'_, AppState>,
    room: String,
    event_id: String,
) -> Result<omnia_core::omnia::telegram_extras::Comments, String> {
    state.session().await?.telegram_comments(&room, &event_id).await.map_err(shown)
}

/// Opens a channel post's comments: from its bridged discussion group's Matrix room when it has one (the answer is
/// `live`, and changes arrive as `telegramComments` events until `close_telegram_comments`), else from the server.
#[tauri::command]
pub async fn open_telegram_comments(
    state: State<'_, AppState>,
    room: String,
    event_id: String,
) -> Result<omnia_core::omnia::telegram_extras::Comments, String> {
    state.session().await?.open_telegram_comments(&room, &event_id).await.map_err(shown)
}

/// Stops the live comments `open_telegram_comments` started.
#[tauri::command]
pub async fn close_telegram_comments(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.close_telegram_comments();
    Ok(())
}

/// Posts a comment under a Telegram channel post (`reply_to`: the comment it answers).
#[tauri::command]
pub async fn send_telegram_comment(
    state: State<'_, AppState>,
    generation: u64,
    room: String,
    event_id: String,
    text: String,
    reply_to: Option<i64>,
) -> Result<(), String> {
    state.session().await?.send_telegram_comment(generation, &room, &event_id, &text, reply_to).await.map_err(shown)
}

/// Sets (or with a null `emoji` takes back) the user's reaction to a comment.
#[tauri::command]
pub async fn react_to_telegram_comment(
    state: State<'_, AppState>,
    room: String,
    event_id: String,
    comment: i64,
    emoji: Option<String>,
) -> Result<(), String> {
    state.session().await?.react_to_telegram_comment(&room, &event_id, comment, emoji).await.map_err(shown)
}

/// Posts a photo, video or file as a comment. The file is the raw body; the rest are the `x-omnia-generation`,
/// `x-omnia-room`, `x-omnia-event`, `x-omnia-filename`, `x-omnia-mime`, `x-omnia-caption` and `x-omnia-reply-to`
/// headers (URL-encoded, the last three optional).
#[tauri::command]
pub async fn send_telegram_comment_file(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("No file was sent".to_owned());
    };
    let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(percent_decode);
    let generation: u64 = header("x-omnia-generation").and_then(|g| g.parse().ok()).ok_or("No chat is open")?;
    let room = header("x-omnia-room").filter(|r| !r.is_empty()).ok_or("No chat was given")?;
    let event = header("x-omnia-event").filter(|e| !e.is_empty()).ok_or("No post was given")?;
    let filename = header("x-omnia-filename").filter(|f| !f.is_empty()).unwrap_or_else(|| "file".to_owned());
    let reply_to = header("x-omnia-reply-to").and_then(|r| r.parse::<i64>().ok());
    state
        .session()
        .await?
        .send_telegram_comment_file(
            generation,
            &room,
            &event,
            bytes.clone(),
            &filename,
            header("x-omnia-mime").filter(|m| !m.is_empty()).as_deref(),
            header("x-omnia-caption").as_deref(),
            reply_to,
        )
        .await
        .map_err(shown)
}

/// The discussion group of a Telegram channel (or the channel of a group), if it has one.
#[tauri::command]
pub async fn telegram_linked_chat(
    state: State<'_, AppState>,
    room: String,
) -> Result<Option<omnia_core::omnia::telegram_extras::LinkedChat>, String> {
    Ok(state.session().await?.telegram_linked_chat(&room).await)
}

#[tauri::command]
pub async fn ad_report(state: State<'_, AppState>, generation: u64, id: String) -> Result<AdReport, String> {
    state.session().await?.ad_report(generation, &id).await.map_err(shown)
}

/// The last 50 ads hidden from chats (kept across restarts), newest first, for Settings' "Recently hidden".
#[tauri::command]
pub fn recently_hidden_ads() -> Vec<HiddenAd> {
    AdFilter::recently_hidden()
}

#[tauri::command]
pub async fn message_text(state: State<'_, AppState>, generation: u64, id: String) -> Result<String, String> {
    state.session().await?.message_text(generation, &id).await.map_err(shown)
}

/// "Make task": the message's text (or caption) to To-Do's quick add, with who sent it and a `matrix:` link back
/// (`sender` is None for the user's own messages; the room is the message's own, in a merged chat).
#[tauri::command]
pub async fn make_task(
    state: State<'_, AppState>,
    generation: u64,
    id: String,
    sender: Option<String>,
    sender_name: Option<String>,
    room_id: Option<String>,
    event_id: Option<String>,
) -> Result<(), String> {
    let text = state.session().await?.message_text(generation, &id).await.map_err(shown)?;
    if text.trim().is_empty() {
        return Err("That message has no text to make a task of".into());
    }
    let from = sender.as_deref().and_then(|s| crate::todo::from_line(sender_name.as_deref(), s));
    let link = room_id.zip(event_id).map(|(room, event)| crate::todo::message_link(&room, &event));
    crate::todo::open_quick_add(text.trim(), from.as_deref(), link.as_deref())
}

#[tauri::command]
pub async fn message_source(state: State<'_, AppState>, generation: u64, id: String) -> Result<String, String> {
    state.session().await?.message_source(generation, &id).await.map_err(shown)
}

#[tauri::command]
pub async fn set_typing(state: State<'_, AppState>, generation: u64, typing: bool) -> Result<(), String> {
    state.session().await?.set_typing(generation, typing).await.map_err(shown)
}

/// Says which rooms the chat list shows, to watch who is typing in them.
#[tauri::command]
pub async fn watch_typing(state: State<'_, AppState>, rooms: Vec<String>) -> Result<(), String> {
    state.session().await?.watch_typing(&rooms);
    Ok(())
}

/// Picks which room of the open merged chat new messages go to (the Send via bar).
#[tauri::command]
pub async fn select_send_room(state: State<'_, AppState>, generation: u64, room_id: String) -> Result<(), String> {
    state.session().await?.select_send_room(generation, &room_id).await.map_err(shown)
}

#[tauri::command]
pub async fn mark_read(state: State<'_, AppState>, generation: u64) -> Result<(), String> {
    state.session().await?.mark_read(generation).await.map_err(shown)
}

/// Marks a chat (every room of a merged chat) read or unread.
#[tauri::command]
pub async fn set_read(state: State<'_, AppState>, rooms: Vec<String>, read: bool) -> Result<(), String> {
    state.session().await?.set_read(&rooms, read).await.map_err(shown)
}

#[tauri::command]
pub async fn set_muted(
    state: State<'_, AppState>,
    rooms: Vec<String>,
    muted: bool,
    duration: Option<omnia_core::omnia::muted_until::MuteDuration>,
) -> Result<(), String> {
    // A mute with no length is for good.
    let duration = muted.then_some(duration.unwrap_or(omnia_core::omnia::muted_until::MuteDuration::Always));
    state.session().await?.mute_chat(&rooms, duration).await.map_err(shown)
}

/// Leaves a chat (every room of a merged chat), or declines an invite.
#[tauri::command]
pub async fn leave(state: State<'_, AppState>, rooms: Vec<String>) -> Result<(), String> {
    state.session().await?.leave(&rooms).await.map_err(shown)
}

/// Accepts an invite.
#[tauri::command]
pub async fn join(state: State<'_, AppState>, room_id: String) -> Result<(), String> {
    state.session().await?.join(&room_id).await.map_err(shown)
}

/// Uploads a picture (the request's raw body) to omnia's server and returns its `mxc://` URL.
#[tauri::command]
pub async fn upload_picture(state: State<'_, AppState>, request: tauri::ipc::Request<'_>) -> Result<String, String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("No picture was sent".to_owned());
    };
    state.session().await?.upload_picture(bytes.clone()).await.map_err(shown)
}

/// Every chat that isn't hidden or an invite, newest first, for the folder picker.
/// Schedules a message for a chat at `at` (ms since the epoch), as a reply to `reply_to` (an event id) if given.
#[tauri::command]
pub async fn schedule_message(
    state: State<'_, AppState>,
    room_id: String,
    body: String,
    at: i64,
    reply_to: Option<String>,
) -> Result<(), String> {
    state.session().await?.schedule_message(&room_id, &body, at, reply_to.as_deref()).await.map_err(shown)
}

#[tauri::command]
pub async fn cancel_scheduled(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.session().await?.cancel_scheduled(&id).await.map_err(shown)
}

#[tauri::command]
pub async fn send_scheduled_now(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state.session().await?.send_scheduled_now(&id).await.map_err(shown)
}

/// Reads the server's scheduled messages again (a chat was opened); the list comes as `CoreEvent::SendLater`.
#[tauri::command]
pub async fn refresh_scheduled(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.refresh_scheduled().await;
    Ok(())
}

/// "Find chats to merge": the groups of chats that look like one person, without the `skipped` ones.
#[tauri::command]
pub async fn merge_review(
    state: State<'_, AppState>,
    skipped: Vec<String>,
) -> Result<Vec<omnia_core::omnia::merge_review::MergeGroup>, String> {
    Ok(state.session().await?.merge_review(&skipped))
}

/// What a chat can be merged with (the merge picker): its rooms, suggestions, and every other room, matching `query`.
#[tauri::command]
pub async fn merge_candidates(
    state: State<'_, AppState>,
    room: String,
    query: String,
) -> Result<omnia_core::omnia::arrange::MergeCandidates, String> {
    Ok(state.session().await?.merge_candidates(&room, &query))
}

#[tauri::command]
pub async fn every_chat(state: State<'_, AppState>) -> Result<Vec<omnia_core::omnia::arrange::ChatRow>, String> {
    Ok(state.session().await?.every_chat())
}

/// The person whose chats include `room`, for the chat header's network tabs.
#[tauri::command]
pub async fn person_of(state: State<'_, AppState>, room: String) -> Result<Option<omnia_core::omnia::people::Person>, String> {
    Ok(state.session().await?.person_of(&room))
}

/// The chats whose name has `query` in it (Ctrl+K), newest first.
#[tauri::command]
pub async fn search_chats(state: State<'_, AppState>, query: String) -> Result<Vec<omnia_core::omnia::arrange::ChatRow>, String> {
    Ok(state.session().await?.search_chats(&query))
}

/// Starts a message search in `rooms` (a chat's rooms; every chat if none) and gives its first page.
#[tauri::command]
pub async fn search_messages(
    state: State<'_, AppState>,
    query: String,
    rooms: Option<Vec<String>>,
) -> Result<omnia_core::matrix::search::SearchPage, String> {
    state.session().await?.search_messages(&query, rooms).await.map_err(shown)
}

/// The next page of a message search.
#[tauri::command]
pub async fn search_more(state: State<'_, AppState>, search: u64) -> Result<omnia_core::matrix::search::SearchPage, String> {
    state.session().await?.search_more(search).await.map_err(|e| e.to_string())
}

/// Saves a message's file (`key` from its media) to `path`, which the user picked in the save dialog.
#[tauri::command]
pub async fn save_media(state: State<'_, AppState>, key: String, path: String) -> Result<(), String> {
    if !omnia_core::matrix::media::is_media_key(&key) {
        return Err("That file can't be saved".to_owned());
    }
    let (bytes, _) = state.session().await?.media(&key, None).await.map_err(shown)?;
    tokio::fs::write(&path, bytes).await.map_err(|e| format!("Couldn't save the file: {e}"))
}

// Telegram extras, top messages and WhatsApp links (core/src/matrix/telegram.rs).

/// Presses a Telegram bot's callback button; the bot's answer.
#[tauri::command]
pub async fn press_telegram_button(
    state: State<'_, AppState>,
    generation: u64,
    event_id: String,
    data: String,
) -> Result<omnia_core::omnia::telegram_extras::PressAnswer, String> {
    state.session().await?.press_telegram_button(generation, &event_id, &data).await.map_err(shown)
}

/// The `tg://` link of a bridged Telegram message, if the server knows it.
#[tauri::command]
pub async fn telegram_link(state: State<'_, AppState>, room: String, event_id: String) -> Result<Option<String>, String> {
    state.session().await?.telegram_link(&room, &event_id).await.map_err(shown)
}

/// Where a Telegram link leads in omnia: the bridged chat and post, from the server's `/resolve`.
#[tauri::command]
pub async fn resolve_telegram_link(
    state: State<'_, AppState>,
    url: String,
) -> Result<omnia_core::omnia::telegram_extras::ResolvedLink, String> {
    state.session().await?.resolve_telegram_link(&url).await.map_err(shown)
}

/// Telegram's own top messages of `rooms` since `since` (ms; null for all time).
#[tauri::command]
pub async fn top_messages(
    state: State<'_, AppState>,
    rooms: Vec<String>,
    since: Option<u64>,
) -> Result<omnia_core::omnia::telegram_extras::Top, String> {
    state.session().await?.top_messages(&rooms, since).await.map_err(shown)
}

/// The `wa.me` link of a WhatsApp DM's person, if it has one.
#[tauri::command]
pub async fn whatsapp_link(state: State<'_, AppState>, room: String) -> Result<Option<String>, String> {
    state.session().await?.whatsapp_link(&room).await.map_err(shown)
}

/// Loads older messages of the open chat towards `since` (ms) for Top messages; call again until `done`.
#[tauri::command]
pub async fn paginate_until(
    state: State<'_, AppState>,
    generation: u64,
    since: u64,
) -> Result<omnia_core::matrix::telegram::PaginateProgress, String> {
    state.session().await?.paginate_until(generation, since).await.map_err(shown)
}

// The chat's details pane (core/src/matrix/details.rs).

#[tauri::command]
pub async fn room_details(state: State<'_, AppState>, room_id: String) -> Result<omnia_core::matrix::details::RoomDetails, String> {
    state.session().await?.room_details(&room_id).await.map_err(shown)
}

/// `mode` is `default`, `all`, `mentions` or `mute`.
#[tauri::command]
pub async fn set_notification_mode(state: State<'_, AppState>, room_id: String, mode: String) -> Result<(), String> {
    state.session().await?.set_notification_mode(&room_id, &mode).await.map_err(shown)
}

#[tauri::command]
pub async fn chat_members(state: State<'_, AppState>, room_id: String) -> Result<Vec<omnia_core::matrix::details::MemberInfo>, String> {
    state.session().await?.members(&room_id).await.map_err(shown)
}

/// Opens (or creates, unencrypted) the direct chat with a user and returns its room id.
#[tauri::command]
pub async fn start_dm(state: State<'_, AppState>, user_id: String) -> Result<String, String> {
    state.session().await?.start_dm(&user_id).await.map_err(shown)
}

#[tauri::command]
pub async fn set_room_name(state: State<'_, AppState>, room_id: String, name: String) -> Result<(), String> {
    state.session().await?.set_room_name(&room_id, &name).await.map_err(shown)
}

#[tauri::command]
pub async fn set_room_topic(state: State<'_, AppState>, room_id: String, topic: String) -> Result<(), String> {
    state.session().await?.set_room_topic(&room_id, &topic).await.map_err(shown)
}

/// Sets the room's photo to an uploaded picture's `mxc://` URL, or removes it.
#[tauri::command]
pub async fn set_room_avatar(state: State<'_, AppState>, room_id: String, mxc_url: Option<String>) -> Result<(), String> {
    state.session().await?.set_room_avatar(&room_id, mxc_url.as_deref()).await.map_err(shown)
}

#[tauri::command]
pub async fn pin_event(state: State<'_, AppState>, room_id: String, event_id: String, pinned: bool) -> Result<(), String> {
    state.session().await?.pin_event(&room_id, &event_id, pinned).await.map_err(shown)
}

#[tauri::command]
pub async fn pinned_messages(state: State<'_, AppState>, room_id: String) -> Result<Vec<omnia_core::matrix::details::PinnedMessage>, String> {
    state.session().await?.pinned_messages(&room_id).await.map_err(shown)
}

#[tauri::command]
pub async fn room_threads(state: State<'_, AppState>, room_id: String) -> Result<Vec<omnia_core::matrix::details::ThreadSummary>, String> {
    state.session().await?.threads(&room_id).await.map_err(shown)
}

/// Opens a thread; its timeline arrives as `thread` events carrying the returned generation.
#[tauri::command]
pub async fn open_thread(state: State<'_, AppState>, room_id: String, root_event_id: String) -> Result<u64, String> {
    state.session().await?.open_thread(&room_id, &root_event_id).await.map_err(shown)
}

#[tauri::command]
pub async fn close_thread(state: State<'_, AppState>, generation: u64) -> Result<(), String> {
    state.session().await?.close_thread(generation).await;
    Ok(())
}

/// Loads older messages of the open thread; returns whether its start was reached.
#[tauri::command]
pub async fn paginate_thread(state: State<'_, AppState>, generation: u64) -> Result<bool, String> {
    state.session().await?.paginate_thread(generation).await.map_err(shown)
}

#[tauri::command]
pub async fn nsfw_mode(state: State<'_, AppState>) -> Result<bool, String> {
    state.session().await?.nsfw_mode().await.map_err(shown)
}

#[tauri::command]
pub async fn set_nsfw_mode(state: State<'_, AppState>, on: bool) -> Result<(), String> {
    state.session().await?.set_nsfw_mode(on).await.map_err(shown)
}

/// Opens a chat at one of its messages (a focused timeline); returns its generation like `open_room`.
#[tauri::command]
pub async fn open_room_at(state: State<'_, AppState>, room_id: String, event_id: String) -> Result<u64, String> {
    state.session().await?.open_room_at(&room_id, Some(&event_id)).await.map_err(shown)
}

/// Loads newer messages of a chat opened at a message; returns whether the newest one was reached.
#[tauri::command]
pub async fn paginate_forward(state: State<'_, AppState>, generation: u64) -> Result<bool, String> {
    state.session().await?.paginate_forward(generation).await.map_err(shown)
}

/// Asks the bridge to fetch a reel it only sent the preview of.
#[tauri::command]
pub async fn resolve_reel(state: State<'_, AppState>, generation: u64, id: String) -> Result<(), String> {
    state.session().await?.resolve_reel(generation, &id).await.map_err(shown)
}

/// Where a `matrix.to` or `matrix:` link leads.
#[tauri::command]
pub async fn resolve_link(state: State<'_, AppState>, url: String) -> Result<omnia_core::matrix::links::LinkTarget, String> {
    state.session().await?.resolve_link(&url).await.map_err(shown)
}

#[tauri::command]
pub async fn link_preview(state: State<'_, AppState>, url: String) -> Result<Option<omnia_core::matrix::links::LinkPreview>, String> {
    state.session().await?.link_preview(&url).await.map_err(shown)
}

#[tauri::command]
pub async fn forward_message(state: State<'_, AppState>, generation: u64, id: String, rooms: Vec<String>) -> Result<(), String> {
    state.session().await?.forward(generation, &id, &rooms).await.map_err(shown)
}

#[tauri::command]
pub async fn report_message(state: State<'_, AppState>, generation: u64, id: String, reason: Option<String>) -> Result<(), String> {
    state.session().await?.report(generation, &id, reason).await.map_err(shown)
}

/// Reports a plain Matrix chat to the server's admins.
#[tauri::command]
pub async fn report_chat(state: State<'_, AppState>, room: String, reason: Option<String>) -> Result<(), String> {
    state.session().await?.report_chat(&room, reason).await.map_err(shown)
}

/// The bridges the server has set up for logging in from the app (empty: log in through the bots' chats).
#[tauri::command]
pub async fn login_networks(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.session().await?.login_networks().await)
}

/// Clears cached bridge availability and re-queries the server.
#[tauri::command]
pub async fn refresh_login_networks(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.session().await?.refresh_login_networks().await)
}

/// Lists the live logged-in accounts on a bridged network (`v3/whoami`, or `v1/ping` for Discord).
#[tauri::command]
pub async fn network_accounts(
    state: State<'_, AppState>,
    network: String,
) -> Result<Vec<omnia_core::omnia::bridge_login::BridgeAccount>, String> {
    state.session().await?.network_accounts(&network).await.map_err(shown)
}

/// The networks a chat with someone new can be started on (empty: the server has no provision service).
#[tauri::command]
pub async fn new_chat_networks(
    state: State<'_, AppState>,
) -> Result<Vec<omnia_core::matrix::new_chat::NewChatNetwork>, String> {
    Ok(state.session().await?.new_chat_networks().await)
}

/// The contacts a network's account has (kept for `new_chat_people`).
#[tauri::command]
pub async fn new_chat_contacts(
    state: State<'_, AppState>,
    network: String,
) -> Result<Vec<omnia_core::omnia::new_chat::BridgeContact>, String> {
    state.session().await?.new_chat_contacts(&network).await.map_err(shown)
}

/// The contacts that match, then the network's search results.
#[tauri::command]
pub async fn new_chat_people(
    state: State<'_, AppState>,
    network: String,
    query: String,
) -> Result<Vec<omnia_core::omnia::new_chat::BridgeContact>, String> {
    state.session().await?.new_chat_people(&network, &query).await.map_err(shown)
}

/// Opens the chat with a contact or typed identifier on a network, starting it first; gives its room id.
#[tauri::command]
pub async fn start_network_chat(
    state: State<'_, AppState>,
    network: String,
    typed: Option<String>,
    contact: Option<omnia_core::omnia::new_chat::BridgeContact>,
) -> Result<String, String> {
    state.session().await?.start_network_chat(&network, typed, contact).await.map_err(shown)
}

/// Logs out of a network through its bridge's provisioning API.
#[tauri::command]
pub async fn log_out_of_network(state: State<'_, AppState>, network: String) -> Result<(), String> {
    state.session().await?.log_out_of_network(&network).await.map_err(shown)
}

/// Logs out of one specific account on a network through its bridge's provisioning API.
#[tauri::command]
pub async fn log_out_of_account(state: State<'_, AppState>, network: String, login_id: String) -> Result<(), String> {
    state.session().await?.log_out_of_account(&network, &login_id).await.map_err(shown)
}

/// Opens the login window for a network; what it shows comes as `networkLogin` events.
#[tauri::command]
pub async fn open_network_login(state: State<'_, AppState>, network: String) -> Result<(), String> {
    state.session().await?.open_network_login(&network).map_err(shown)
}

#[tauri::command]
pub async fn network_login_event(
    state: State<'_, AppState>,
    event: omnia_core::omnia::bridge_login::LoginEvent,
) -> Result<(), String> {
    state.session().await?.network_login_event(event).map_err(shown)
}

/// Closes the login window, cancelling a login that isn't finished.
#[tauri::command]
pub async fn close_network_login(state: State<'_, AppState>) -> Result<(), String> {
    state.session().await?.close_network_login();
    Ok(())
}

/// The chat with a network's bridge bot (found or made), after sending it the login command if `login`.
#[tauri::command]
pub async fn open_bridge_chat(state: State<'_, AppState>, network: String, login: bool) -> Result<String, String> {
    state.session().await?.open_bridge_chat(&network, login).await.map_err(shown)
}

/// A QR code as SVG, black on white whatever the theme (phones scan that best), for the login window's QR steps.
#[tauri::command]
pub fn qr_svg(data: String) -> Result<String, String> {
    let code = qrcode::QrCode::new(data.as_bytes()).map_err(|e| e.to_string())?;
    Ok(code
        .render::<qrcode::render::svg::Color>()
        .quiet_zone(true)
        .dark_color(qrcode::render::svg::Color("#000000"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build())
}

static SAVED_KLIPY_KEY: std::sync::OnceLock<tokio::sync::Mutex<Option<Option<String>>>> = std::sync::OnceLock::new();

fn saved_klipy_cache() -> &'static tokio::sync::Mutex<Option<Option<String>>> {
    SAVED_KLIPY_KEY.get_or_init(|| tokio::sync::Mutex::new(None))
}

async fn saved_klipy_key() -> Option<String> {
    let mut cache = saved_klipy_cache().lock().await;
    if let Some(cached) = cache.as_ref() {
        return cached.clone();
    }
    let loaded = omnia_core::matrix::store::load_klipy_key()
        .await
        .map(|k| omnia_core::gifs::clean_key(&k))
        .filter(|k| !k.is_empty());
    *cache = Some(loaded.clone());
    loaded
}

/// Whether the GIF picker has a KLIPY key available (built-in / env, or saved in the OS secret store).
#[tauri::command]
pub async fn gif_status() -> omnia_core::gifs::GifStatus {
    if omnia_core::gifs::builtin_key().is_some() {
        return omnia_core::gifs::GifStatus { configured: true, built_in: true };
    }
    let configured = saved_klipy_key().await.is_some();
    omnia_core::gifs::GifStatus { configured, built_in: false }
}

/// Saves or clears the user's KLIPY API key (for builds without a built-in `OMNIA_KLIPY_KEY`, such as local macOS builds).
#[tauri::command]
pub async fn set_gif_key(key: Option<String>) -> Result<omnia_core::gifs::GifStatus, String> {
    let cleaned = key.map(|k| omnia_core::gifs::clean_key(&k)).filter(|k| !k.is_empty());
    match cleaned.as_deref() {
        Some(k) => omnia_core::matrix::store::save_klipy_key(k).await.map_err(shown)?,
        None => omnia_core::matrix::store::clear_klipy_key().await,
    }
    *saved_klipy_cache().lock().await = Some(cleaned);
    Ok(gif_status().await)
}

/// GIFs for the composer's GIF picker: trending (`query` empty) or a search (core/src/gifs.rs).
#[tauri::command]
pub async fn gif_search(
    query: String,
    page: u32,
    customer_id: String,
    locale: Option<String>,
) -> Result<omnia_core::gifs::GifPage, String> {
    let saved = if omnia_core::gifs::builtin_key().is_some() { None } else { saved_klipy_key().await };
    omnia_core::gifs::search(&query, page, &customer_id, locale.as_deref(), saved.as_deref())
        .await
        .map_err(shown)
}

/// Sends a GIF picked in the GIF picker (its `send` URL) to the open chat, as a reply if given.
#[tauri::command]
pub async fn send_gif(
    state: State<'_, AppState>,
    generation: u64,
    url: String,
    title: String,
    reply_to: Option<String>,
) -> Result<(), String> {
    let (bytes, filename) = omnia_core::gifs::download(&url, &title).await.map_err(shown)?;
    state
        .session()
        .await?
        .send_file(generation, FileSource::Bytes { bytes, filename }, None, reply_to.as_deref(), None)
        .await
        .map_err(shown)
}

/// The clipboard's text when the web view found none: on Linux, a clipboard that only offers `text/plain` (as
/// Omarchy's emoji picker does before pasting with Shift+Insert), which GTK 3 never asks for, so WebKitGTK pastes
/// nothing. `None` if there's no such text (and always on Windows, where pasting works).
#[tauri::command]
pub async fn clipboard_text(app: AppHandle) -> Result<Option<String>, String> {
    #[cfg(target_os = "linux")]
    {
        let (tx, rx) = tokio::sync::oneshot::channel();
        app.run_on_main_thread(move || {
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            clipboard.request_contents(&gtk::gdk::Atom::intern("text/plain"), move |_, data| {
                let bytes = data.data();
                let text = (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned());
                let _ = tx.send(text);
            });
        })
        .map_err(|e| e.to_string())?;
        Ok(tokio::time::timeout(std::time::Duration::from_secs(2), rx).await.ok().and_then(Result::ok).flatten())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        Ok(None)
    }
}
