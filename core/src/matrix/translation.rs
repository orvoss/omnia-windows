//! The session's translator (`omnia::translation`), what the UI asks of it, and translated chat-list previews (the
//! phone's `OmniaRoomListArranger.withTranslatedPreview`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use super::Omnia;
use crate::omnia::arrange::Arranged;
use crate::omnia::translation::{self, Answer, Settings, Translator};
use crate::server::translate::HttpEngines;

pub type SessionTranslator = Translator<HttpEngines>;

/// One re-arrangement a second at most while previews come back translated, not one each.
const PREVIEW_REFRESH: Duration = Duration::from_secs(1);

pub struct Translation {
    pub translator: Arc<SessionTranslator>,
    /// Previews already asked to be translated, so each is only asked once.
    requested: Mutex<HashSet<String>>,
    refresh_pending: AtomicBool,
}

impl Translation {
    pub async fn new(api: crate::server::ServerApi) -> Arc<Self> {
        let dir = super::store::data_dir();
        let key = super::store::load_gemini_key().await;
        let locale = sys_locale::get_locale().unwrap_or_else(|| "en".to_owned());
        let translator = Arc::new(Translator::new(
            HttpEngines { api },
            Some(dir.join("translations.jsonl")),
            Some(dir.join("translation.json")),
            key,
            &locale,
        ));
        // The saved translations and the language model, off the async threads.
        let preload = translator.clone();
        tokio::task::spawn_blocking(move || {
            preload.preload();
            translation::preload_language_detection();
        });
        Arc::new(Translation { translator, requested: Default::default(), refresh_pending: Default::default() })
    }

    /// In a chat shown translated, its preview in the reader's language: from the cache, else asked for in the
    /// background (the list is arranged again once it's back).
    pub fn translate_previews(self: &Arc<Self>, arranged: &mut Arranged, changed: &Arc<Notify>) {
        let settings = self.translator.settings();
        if settings.rooms.is_empty() {
            return;
        }
        // A folder's chats come with its row: their previews are translated too.
        let listed = arranged.rows.iter_mut().chain(arranged.pinned.iter_mut());
        let chats = listed.flat_map(|row| match row.folder.is_some() {
            true => row.folder.as_mut().map(|f| f.chats.iter_mut().collect::<Vec<_>>()).unwrap_or_default(),
            false => vec![row],
        });
        for row in chats {
            if row.folder.is_some() || !settings.rooms.contains(&row.room_id) {
                continue;
            }
            let Some(preview) = row.preview.as_mut().filter(|p| !p.text.trim().is_empty()) else { continue };
            if let Some(translated) = self.translator.cached_translation(&preview.text) {
                preview.text = translated;
            } else if self.requested.lock().unwrap_or_else(|e| e.into_inner()).insert(preview.text.clone()) {
                let (this, text, changed) = (self.clone(), preview.text.clone(), changed.clone());
                tokio::spawn(async move {
                    let answer = this.translator.translate(&[text], None).await;
                    if answer.results.first().is_some_and(Option::is_some) && !this.refresh_pending.swap(true, Ordering::Relaxed) {
                        tokio::time::sleep(PREVIEW_REFRESH).await;
                        this.refresh_pending.store(false, Ordering::Relaxed);
                        changed.notify_one();
                    }
                });
            }
        }
    }
}

/// What the chat screen needs to know: this computer's settings and the reader's language.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TranslationInfo {
    #[serde(flatten)]
    pub settings: Settings,
    /// The language translated into (the one picked, else the computer's).
    pub target_language: String,
    pub has_gemini_key: bool,
}

/// A change from the chat's bar, its menus or Settings.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TranslationChange {
    /// Show a chat (its main room) translated, or not.
    Room { room: String, on: bool },
    /// Translate what's sent to the chat into `language` first, or stop.
    Outgoing { room: String, language: Option<String> },
    /// The bar's ✕: no more offers for the chat, and its translation off.
    DismissOffer { room: String },
    GeminiKey { key: Option<String> },
    /// The language to translate into; `None` for the computer's.
    Target { language: Option<String> },
}

impl Omnia {
    pub fn translation_info(&self) -> TranslationInfo {
        let t = &self.translation.translator;
        TranslationInfo { settings: t.settings(), target_language: t.target_language(), has_gemini_key: t.has_gemini_key() }
    }

    pub async fn change_translation(&self, change: TranslationChange) -> TranslationInfo {
        let t = &self.translation.translator;
        match change {
            TranslationChange::Room { room, on } => t.set_room_translated(&room, on),
            TranslationChange::Outgoing { room, language } => t.set_outgoing_language(&room, language.as_deref()),
            TranslationChange::DismissOffer { room } => t.dismiss_offer(&room),
            TranslationChange::GeminiKey { key } => {
                let key = key.map(|k| translation::clean_gemini_key(&k)).filter(|k| !k.is_empty());
                match &key {
                    Some(k) => super::store::save_gemini_key(k).await,
                    None => super::store::clear_gemini_key().await,
                }
                t.set_gemini_key(key);
            }
            TranslationChange::Target { language } => t.change_settings(|s| s.target = language.and_then(|l| translation::two_letters(&l))),
        }
        // Previews follow which chats are translated.
        self.data.list_changed.notify_one();
        self.translation_info()
    }

    /// Tries a Gemini key (the saved one when `key` is blank) with one short translation.
    pub async fn check_gemini_key(&self, key: &str) -> Result<translation::GeminiKeyCheck> {
        let t = &self.translation.translator;
        let cleaned = translation::clean_gemini_key(key);
        let Some(tried) = Some(cleaned).filter(|k| !k.is_empty()).or_else(|| t.gemini_key()) else {
            return Ok(translation::GeminiKeyCheck::Failed { problem: translation::GeminiKeyProblem::NoKey, detail: None });
        };
        let check = HttpEngines { api: self.server_api()? }.check_gemini_key(&tried).await;
        if matches!(check, translation::GeminiKeyCheck::Works { .. }) && t.gemini_key().as_deref() == Some(tried.as_str()) {
            t.resume_gemini();
        }
        Ok(check)
    }

    /// Translates `texts` into `target` (the reader's language when `None`).
    pub async fn translate(&self, texts: Vec<String>, target: Option<String>) -> Answer {
        self.translation.translator.translate(&texts, target.as_deref()).await
    }

    /// The language most of `texts` are in (the chat's), or `None` if it can't tell.
    pub async fn detect_language(&self, texts: Vec<String>) -> Option<String> {
        tokio::task::spawn_blocking(move || translation::detect_language(&texts)).await.ok().flatten()
    }

    /// `body` in `language` for sending, as plain text (formatting is lost), or as written if it couldn't be translated.
    pub(super) async fn outgoing_text(&self, body: &str, language: Option<&str>) -> Option<String> {
        let language = language?;
        let answer = self.translation.translator.translate(&[body.to_owned()], Some(language)).await;
        answer.results.into_iter().next().flatten().map(|t| t.text)
    }
}
