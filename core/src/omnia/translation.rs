//! Translation like Telegram's, ported from omnia-android's `OmniaTranslator` (`OmniaTranslation.kt`) and
//! `OmniaTranslationDiskCache`.
//!
//! Telegram's free per-message translation goes first (through omnia's server, `telegram-reactions`' `/translate`,
//! which only passes the texts on); then Gemini when a Google AI Studio key is set (the free tier). The phone's last
//! resort, ML Kit on the phone, doesn't exist on a computer, so here a text neither could translate stays as it is and
//! the chat's bar says why. Messages already in the target language (told on this computer) aren't sent anywhere.
//! Translations are kept on disk, keyed by a hash so the originals aren't stored, so a chat isn't translated again
//! after a restart. The engines' HTTP side is in `server/translate.rs`; this file is everything else.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use async_trait::async_trait;
use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tracing::warn;

/// A pasted key without what pasting can add: spaces, line breaks, quotes (omnia-android's `cleanGeminiKey`).
pub fn clean_gemini_key(key: &str) -> String {
    let squeezed: String = key.chars().filter(|c| !c.is_whitespace()).collect();
    squeezed.trim_matches(['"', '\'', '`']).to_owned()
}

/// What went wrong when a Gemini key was tried.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GeminiKeyProblem {
    NoKey,
    Invalid,
    ApiNotEnabled,
    NotAllowed,
    LimitReached,
    ModelNotFound,
    NoConnection,
    Other,
}

/// What Google said when a Gemini key was tried (`Omnia::check_gemini_key`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GeminiKeyCheck {
    /// The key works: `translation` is its answer to a test message.
    Works { translation: String },
    /// It didn't: `detail` is Google's own message, when it gave one.
    Failed { problem: GeminiKeyProblem, detail: Option<String> },
}

/// What a Gemini error answer (`code` and its JSON `body`) means, and Google's message (`geminiKeyProblem`).
pub fn gemini_key_problem(code: u16, body: Option<&str>) -> GeminiKeyCheck {
    let error = body.and_then(|b| serde_json::from_str::<Value>(b).ok()).and_then(|v| v.get("error").cloned());
    let message = error.as_ref().and_then(|e| e.get("message")).and_then(Value::as_str).map(str::to_owned);
    let reasons: Vec<&str> = error
        .as_ref()
        .and_then(|e| e.get("details"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|d| d.get("reason").and_then(Value::as_str))
        .collect();
    let problem = if reasons.iter().any(|r| *r == "API_KEY_INVALID" || *r == "API_KEY_EXPIRED") {
        GeminiKeyProblem::Invalid
    } else if reasons.contains(&"SERVICE_DISABLED") {
        GeminiKeyProblem::ApiNotEnabled
    } else if code == 429 {
        GeminiKeyProblem::LimitReached
    } else if code == 404 {
        GeminiKeyProblem::ModelNotFound
    } else if code == 403 {
        GeminiKeyProblem::NotAllowed
    } else if code == 400 && message.as_deref().is_some_and(|m| m.to_lowercase().contains("api key")) {
        GeminiKeyProblem::Invalid
    } else {
        GeminiKeyProblem::Other
    };
    GeminiKeyCheck::Failed { problem, detail: Some(message.unwrap_or_else(|| format!("HTTP {code}"))) }
}

/// What translated a message, for the chat's bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Engine {
    Telegram,
    Gemini,
}

impl Engine {
    /// As the phone's disk cache writes it (`OmniaTranslationEngine.name`).
    fn name(self) -> &'static str {
        match self {
            Engine::Telegram => "Telegram",
            Engine::Gemini => "Gemini",
        }
    }

    fn from_name(name: &str) -> Option<Engine> {
        match name {
            "Telegram" => Some(Engine::Telegram),
            "Gemini" => Some(Engine::Gemini),
            _ => None,
        }
    }
}

/// A text's translation, and the language it was translated from.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Translated {
    pub text: String,
    pub source_language: Option<String>,
    pub engine: Option<Engine>,
}

/// Why an engine gave nothing back.
#[derive(Debug)]
pub enum EngineError {
    /// Don't ask again for this long (Telegram asked to wait; Gemini's free limits are reached).
    Paused(Duration),
    Failed(String),
}

/// The engines, behind a trait so the logic is tested without the network. Each answers one batch: a translation
/// (or `None`) per text, in order.
#[async_trait]
pub trait Engines: Send + Sync {
    async fn telegram(&self, texts: &[String], target: &str) -> Result<Vec<Option<String>>, EngineError>;
    async fn gemini(&self, key: &str, texts: &[String], target: &str, language_name: &str) -> Result<Vec<Option<String>>, EngineError>;
}

pub const TELEGRAM_BATCH: usize = 20;
pub const GEMINI_BATCH: usize = 25;
/// Telegram isn't asked for this long after an error without a `retry_after`.
pub const TELEGRAM_RETRY: Duration = Duration::from_secs(10 * 60);
/// Gemini isn't asked for this long after an error...
pub const GEMINI_RETRY: Duration = Duration::from_secs(60);
/// ...or this long once its free limits are reached (429).
pub const GEMINI_LIMIT_PAUSE: Duration = Duration::from_secs(5 * 60);
/// Texts shorter than this are told apart together, not one by one.
pub const MIN_DETECT_LENGTH: usize = 8;
const MAX_ENTRIES: usize = 4000;
/// How sure the guess of a text's language must be (ML Kit's default threshold on the phone; langid's normalised
/// score is a probability too).
const MIN_CONFIDENCE: f64 = 0.5;

/// What a call to [`Translator::translate`] gives back.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    /// One per text: its translation, or `None` when there's nothing to show (already in the target language, or no
    /// engine could translate it).
    pub results: Vec<Option<Translated>>,
    /// Why some texts weren't translated, when no engine could be asked (for the bar).
    pub problem: Option<String>,
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or_default()
}

/// Translates chats' messages, with its cache, pauses and this computer's settings.
pub struct Translator<E: Engines> {
    engines: E,
    cache: Mutex<DiskCache>,
    settings_file: Option<PathBuf>,
    settings: Mutex<Settings>,
    gemini_key: Mutex<Option<String>>,
    /// Until when (ms) Telegram and Gemini aren't asked.
    telegram_paused_until: Mutex<i64>,
    gemini_paused_until: Mutex<i64>,
    /// The computer's language, two letters (`en`).
    system_language: String,
}

/// This computer's translation settings (`translation.json`; the phone's SharedPreferences `omnia_translation`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// The chats shown translated (their main rooms).
    pub rooms: Vec<String>,
    /// The language a chat's own messages are translated into before sending, by main room.
    pub outgoing: std::collections::BTreeMap<String, String>,
    /// Chats whose "Translate to …" offer was closed.
    pub offer_dismissed: Vec<String>,
    /// The language to translate into; `None` is the computer's.
    pub target: Option<String>,
}

impl<E: Engines> Translator<E> {
    /// `cache_file` and `settings_file` are `None` in tests (memory only).
    pub fn new(engines: E, cache_file: Option<PathBuf>, settings_file: Option<PathBuf>, gemini_key: Option<String>, system_language: &str) -> Self {
        let settings = settings_file
            .as_ref()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        Translator {
            engines,
            cache: Mutex::new(DiskCache::new(cache_file, MAX_ENTRIES)),
            settings_file,
            settings: Mutex::new(settings),
            gemini_key: Mutex::new(gemini_key.map(|k| clean_gemini_key(&k)).filter(|k| !k.is_empty())),
            telegram_paused_until: Mutex::new(0),
            gemini_paused_until: Mutex::new(0),
            system_language: two_letters(system_language).unwrap_or_else(|| "en".to_owned()),
        }
    }

    /// Reads the saved translations now (e.g. on a blocking thread at start), so the first look-up doesn't.
    pub fn preload(&self) {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).loaded();
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let settings = {
            let mut settings = self.settings.lock().unwrap_or_else(|e| e.into_inner());
            change(&mut settings);
            settings.clone()
        };
        if let Some(file) = &self.settings_file
            && let Err(e) = std::fs::write(file, serde_json::to_vec_pretty(&settings).unwrap_or_default())
        {
            warn!("Couldn't save the translation settings: {e}");
        }
    }

    pub fn has_gemini_key(&self) -> bool {
        self.gemini_key.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Sets (or with a blank one, removes) the Gemini key; Gemini is asked again straight away.
    pub fn set_gemini_key(&self, key: Option<String>) {
        *self.gemini_key.lock().unwrap_or_else(|e| e.into_inner()) = key.map(|k| clean_gemini_key(&k)).filter(|k| !k.is_empty());
        *self.gemini_paused_until.lock().unwrap_or_else(|e| e.into_inner()) = 0;
    }

    /// The saved Gemini key, if any.
    pub fn gemini_key(&self) -> Option<String> {
        self.gemini_key.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Gemini is asked again straight away (a key just tried worked).
    pub fn resume_gemini(&self) {
        *self.gemini_paused_until.lock().unwrap_or_else(|e| e.into_inner()) = 0;
    }

    /// The language to translate into: the one picked, else the computer's.
    pub fn target_language(&self) -> String {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).target.clone().unwrap_or_else(|| self.system_language.clone())
    }

    pub fn is_room_translated(&self, room: &str) -> bool {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).rooms.iter().any(|r| r == room)
    }

    pub fn set_room_translated(&self, room: &str, on: bool) {
        self.change_settings(|s| {
            s.rooms.retain(|r| r != room);
            if on {
                s.rooms.push(room.to_owned());
            }
        });
    }

    pub fn outgoing_language(&self, room: &str) -> Option<String> {
        self.settings.lock().unwrap_or_else(|e| e.into_inner()).outgoing.get(room).cloned()
    }

    pub fn set_outgoing_language(&self, room: &str, language: Option<&str>) {
        self.change_settings(|s| match language {
            Some(l) => drop(s.outgoing.insert(room.to_owned(), l.to_owned())),
            None => drop(s.outgoing.remove(room)),
        });
    }

    /// Closes a chat's "Translate to …" offer for good, and turns its translation off (the bar's ✕).
    pub fn dismiss_offer(&self, room: &str) {
        self.change_settings(|s| {
            if !s.offer_dismissed.iter().any(|r| r == room) {
                s.offer_dismissed.push(room.to_owned());
            }
            s.rooms.retain(|r| r != room);
            s.outgoing.remove(room);
        });
    }

    /// A translation into the reader's language that's already been made, without waiting.
    pub fn cached_translation(&self, text: &str) -> Option<String> {
        let target = self.target_language();
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).get(&cache_key(text, &target)).filter(|t| is_useful(t, text, &target)).map(|t| t.text)
    }

    /// Translates `texts` into `target` (the reader's language when `None`). Never fails: a text that can't be
    /// translated (or needn't be) gives `None`.
    pub async fn translate(&self, texts: &[String], target: Option<&str>) -> Answer {
        let target = target.map(str::to_owned).unwrap_or_else(|| self.target_language());
        let mut results: Vec<Option<Translated>> = vec![None; texts.len()];
        let mut missing = Vec::new();
        {
            let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
            for (i, text) in texts.iter().enumerate() {
                match cache.get(&cache_key(text, &target)) {
                    Some(cached) => results[i] = Some(cached).filter(|c| is_useful(c, text, &target)),
                    None => missing.push(i),
                }
            }
        }
        if missing.is_empty() {
            return Answer { results, problem: None };
        }
        let to_translate: Vec<String> = missing.iter().map(|&i| texts[i].clone()).collect();
        let sources: Vec<Option<String>> = to_translate.iter().map(|t| identify(t)).collect();
        // Already in the target language: nothing to send anywhere.
        let mut translated: Vec<Option<Translated>> = to_translate
            .iter()
            .zip(&sources)
            .map(|(text, source)| {
                source.as_deref().filter(|s| same_language(s, &target)).map(|s| Translated { text: text.clone(), source_language: Some(s.to_owned()), engine: None })
            })
            .collect();

        let mut problems = Vec::new();
        // Telegram first, then Gemini: each gets what the ones before didn't translate.
        for engine in [Engine::Telegram, Engine::Gemini] {
            let left: Vec<usize> = (0..to_translate.len()).filter(|&i| translated[i].is_none()).collect();
            if left.is_empty() {
                break;
            }
            let left_texts: Vec<String> = left.iter().map(|&i| to_translate[i].clone()).collect();
            match self.ask(engine, &left_texts, &target).await {
                Ok(answer) => {
                    for (j, &i) in left.iter().enumerate() {
                        if let Some(text) = answer.get(j).cloned().flatten().filter(|t| !t.trim().is_empty()) {
                            translated[i] = Some(Translated { text, source_language: sources[i].clone(), engine: Some(engine) });
                        }
                    }
                }
                Err(problem) => problems.push(problem),
            }
        }

        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        let mut untranslated = false;
        for (j, &i) in missing.iter().enumerate() {
            let Some(result) = translated[j].take() else {
                untranslated = true;
                continue;
            };
            // Cached even when it's already in the target language, so it isn't sent again.
            cache.put(&cache_key(&texts[i], &target), result.clone());
            results[i] = Some(result).filter(|r| is_useful(r, &texts[i], &target));
        }
        Answer { results, problem: (untranslated && !problems.is_empty()).then(|| problems.join("; ")) }
    }

    /// One engine over `texts` in its batches, or why it couldn't be asked (it then pauses as it said).
    async fn ask(&self, engine: Engine, texts: &[String], target: &str) -> Result<Vec<Option<String>>, String> {
        let now = now_ms();
        let (paused_until, batch) = match engine {
            Engine::Telegram => (&self.telegram_paused_until, TELEGRAM_BATCH),
            Engine::Gemini => (&self.gemini_paused_until, GEMINI_BATCH),
        };
        let key = match engine {
            Engine::Telegram => None,
            Engine::Gemini => match self.gemini_key.lock().unwrap_or_else(|e| e.into_inner()).clone() {
                Some(key) => Some(key),
                None => return Err("no Gemini key is set".to_owned()),
            },
        };
        let until = *paused_until.lock().unwrap_or_else(|e| e.into_inner());
        if now < until {
            let minutes = ((until - now) as f64 / 60_000.0).ceil() as i64;
            return Err(format!("{} is paused for {minutes} min", engine.name()));
        }
        let language_name = language_name(target).unwrap_or(target).to_owned();
        let mut out = Vec::with_capacity(texts.len());
        for chunk in texts.chunks(batch) {
            let answer = match engine {
                Engine::Telegram => self.engines.telegram(chunk, target).await,
                Engine::Gemini => self.engines.gemini(key.as_deref().unwrap_or_default(), chunk, target, &language_name).await,
            };
            match answer {
                // An answer of the wrong length can't be matched to the texts: they go to the next engine.
                Ok(answer) if answer.len() == chunk.len() => out.extend(answer),
                Ok(_) => out.extend(chunk.iter().map(|_| None)),
                Err(e) => {
                    let (pause, why) = match (engine, e) {
                        (_, EngineError::Paused(pause)) => (pause, "asked to wait".to_owned()),
                        (Engine::Telegram, EngineError::Failed(why)) => (TELEGRAM_RETRY, why),
                        (Engine::Gemini, EngineError::Failed(why)) => (GEMINI_RETRY, why),
                    };
                    warn!("{} translation failed ({why}); not asked for {}s", engine.name(), pause.as_secs());
                    let mut paused = paused_until.lock().unwrap_or_else(|e| e.into_inner());
                    *paused = (*paused).max(now_ms() + pause.as_millis() as i64);
                    return Err(format!("{}: {why}", engine.name()));
                }
            }
        }
        Ok(out)
    }
}

/// Worth showing: not of a text already in the target language.
fn is_useful(translated: &Translated, original: &str, target: &str) -> bool {
    !translated.source_language.as_deref().is_some_and(|s| same_language(s, target)) && translated.text != original
}

fn same_language(a: &str, b: &str) -> bool {
    let base = |l: &str| l.split(['-', '_']).next().unwrap_or(l).to_ascii_lowercase();
    base(a) == base(b)
}

/// The phone's key: the target language and the text.
pub fn cache_key(text: &str, target: &str) -> String {
    format!("{target}\u{0}{text}")
}

/// `en-AU`, `en_AU.UTF-8` or `en` as `en`.
pub fn two_letters(locale: &str) -> Option<String> {
    let base = locale.split(['-', '_', '.']).next()?.trim().to_ascii_lowercase();
    (base.len() == 2 || base.len() == 3).then_some(base).filter(|b| b.chars().all(|c| c.is_ascii_alphabetic()))
}

/// The languages a chat's message is told among: langid's, without the ones a chat is very unlikely to be in (langid
/// otherwise calls "lol ok" Volapük and "ok see you" Nigerian Pidgin).
const LANGUAGES: &[&str] = &[
    "af", "am", "ar", "az", "be", "bg", "bn", "bs", "ca", "cs", "cy", "da", "de", "el", "en", "eo", "es", "et", "eu", "fa",
    "fi", "fr", "ga", "gl", "gu", "he", "hi", "hr", "ht", "hu", "hy", "id", "is", "it", "ja", "jv", "ka", "kk", "km", "kn",
    "ko", "ku", "ky", "la", "lo", "lt", "lv", "mk", "ml", "mn", "mr", "ms", "mt", "my", "ne", "nl", "no", "pa", "pl", "ps",
    "pt", "ro", "ru", "si", "sk", "sl", "so", "sq", "sr", "sv", "sw", "ta", "te", "th", "tl", "tr", "uk", "ur", "uz", "vi",
    "xh", "yo", "zh", "zu",
];

fn identifier() -> Option<&'static rust_py3langid::Identifier> {
    static IDENTIFIER: std::sync::OnceLock<Option<rust_py3langid::Identifier>> = std::sync::OnceLock::new();
    IDENTIFIER
        .get_or_init(|| {
            let options = rust_py3langid::Options { normalized: true, min_confidence: None };
            let identifier = rust_py3langid::Identifier::with_options(options).map_err(|e| warn!("No language detection: {e}")).ok()?;
            if let Err(e) = identifier.set_languages(LANGUAGES) {
                warn!("Couldn't narrow language detection: {e}");
            }
            Some(identifier)
        })
        .as_ref()
}

/// Loads the language model now (it's a few MB), so the first chat opened doesn't wait for it.
pub fn preload_language_detection() {
    identifier();
}

/// The language of one text (two letters), or `None` if it can't tell.
pub fn identify(text: &str) -> Option<String> {
    let score = identifier()?.identify(text);
    (score.score >= MIN_CONFIDENCE).then_some(score.language)
}

/// The language most of `texts` are in, or `None` if it can't tell (the chat's language, from its latest messages).
pub fn detect_language(texts: &[String]) -> Option<String> {
    let mut counts: IndexMap<String, usize> = IndexMap::new();
    for text in texts.iter().filter(|t| t.chars().count() >= MIN_DETECT_LENGTH) {
        if let Some(language) = identify(text) {
            *counts.entry(language).or_default() += 1;
        }
    }
    counts
        .into_iter()
        .rev()
        .max_by_key(|(_, n)| *n)
        .map(|(l, _)| l)
        // Short messages often can't be told apart one by one; together they usually can.
        .or_else(|| identify(&texts.join("\n")))
}

/// English names of the languages Gemini is asked to translate into (its instructions name the language).
const LANGUAGE_NAMES: &[(&str, &str)] = &[
    ("af", "Afrikaans"), ("am", "Amharic"), ("ar", "Arabic"), ("az", "Azerbaijani"), ("be", "Belarusian"), ("bg", "Bulgarian"),
    ("bn", "Bengali"), ("bs", "Bosnian"), ("ca", "Catalan"), ("cs", "Czech"), ("cy", "Welsh"), ("da", "Danish"), ("de", "German"),
    ("el", "Greek"), ("en", "English"), ("eo", "Esperanto"), ("es", "Spanish"), ("et", "Estonian"), ("eu", "Basque"),
    ("fa", "Persian"), ("fi", "Finnish"), ("fr", "French"), ("ga", "Irish"), ("gl", "Galician"), ("gu", "Gujarati"),
    ("he", "Hebrew"), ("hi", "Hindi"), ("hr", "Croatian"), ("ht", "Haitian Creole"), ("hu", "Hungarian"), ("hy", "Armenian"),
    ("id", "Indonesian"), ("is", "Icelandic"), ("it", "Italian"), ("ja", "Japanese"), ("jv", "Javanese"), ("ka", "Georgian"),
    ("kk", "Kazakh"), ("km", "Khmer"), ("kn", "Kannada"), ("ko", "Korean"), ("ku", "Kurdish"), ("ky", "Kyrgyz"), ("la", "Latin"),
    ("lo", "Lao"), ("lt", "Lithuanian"), ("lv", "Latvian"), ("mk", "Macedonian"), ("ml", "Malayalam"), ("mn", "Mongolian"),
    ("mr", "Marathi"), ("ms", "Malay"), ("mt", "Maltese"), ("my", "Burmese"), ("nb", "Norwegian"), ("ne", "Nepali"),
    ("nl", "Dutch"), ("no", "Norwegian"), ("pa", "Punjabi"), ("pl", "Polish"), ("ps", "Pashto"), ("pt", "Portuguese"),
    ("ro", "Romanian"), ("ru", "Russian"), ("si", "Sinhala"), ("sk", "Slovak"), ("sl", "Slovenian"), ("so", "Somali"),
    ("sq", "Albanian"), ("sr", "Serbian"), ("sv", "Swedish"), ("sw", "Swahili"), ("ta", "Tamil"), ("te", "Telugu"),
    ("th", "Thai"), ("tl", "Tagalog"), ("tr", "Turkish"), ("uk", "Ukrainian"), ("ur", "Urdu"), ("uz", "Uzbek"),
    ("vi", "Vietnamese"), ("xh", "Xhosa"), ("yo", "Yoruba"), ("zh", "Chinese"), ("zu", "Zulu"),
];

/// A language code's English name (for Gemini's instructions), if it's a known one.
pub fn language_name(code: &str) -> Option<&'static str> {
    let code = two_letters(code)?;
    LANGUAGE_NAMES.iter().find(|(c, _)| *c == code).map(|(_, name)| *name)
}

/// Translations kept between launches: one JSON object per line, keyed by a hash of the target language and the
/// original (`{"k": <sha-256 hex>, "t": <translation>, "s": <source language>, "e": "Telegram"}`, the phone's format),
/// so the originals aren't stored. Keeps the newest `max_entries`; the file is rewritten when it grows past twice
/// that. Also the in-memory cache.
pub struct DiskCache {
    file: Option<PathBuf>,
    max_entries: usize,
    entries: Option<IndexMap<String, Translated>>,
    lines_in_file: usize,
}

impl DiskCache {
    pub fn new(file: Option<PathBuf>, max_entries: usize) -> Self {
        DiskCache { file, max_entries, entries: None, lines_in_file: 0 }
    }

    pub fn get(&mut self, key: &str) -> Option<Translated> {
        let hash = hash(key);
        self.loaded().get(&hash).cloned()
    }

    pub fn put(&mut self, key: &str, value: Translated) {
        let hash = hash(key);
        let max = self.max_entries;
        let entries = self.loaded();
        entries.shift_remove(&hash);
        entries.insert(hash.clone(), value.clone());
        trim(entries, max);
        let Some(file) = self.file.clone() else { return };
        let result = if self.lines_in_file >= max * 2 {
            self.rewrite(&file)
        } else {
            use std::io::Write;
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
                .and_then(|mut f| writeln!(f, "{}", encode(&hash, &value)))
                .map(|()| self.lines_in_file += 1)
        };
        if let Err(e) = result {
            warn!("Couldn't save a translation: {e}");
        }
    }

    fn loaded(&mut self) -> &mut IndexMap<String, Translated> {
        if self.entries.is_none() {
            let mut read = IndexMap::new();
            if let Some(text) = self.file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()) {
                for line in text.lines() {
                    self.lines_in_file += 1;
                    if let Some((hash, value)) = decode(line) {
                        read.shift_remove(&hash);
                        read.insert(hash, value);
                    }
                }
            }
            trim(&mut read, self.max_entries);
            self.entries = Some(read);
        }
        self.entries.as_mut().unwrap()
    }

    fn rewrite(&mut self, file: &std::path::Path) -> std::io::Result<()> {
        let entries = self.entries.as_ref().unwrap();
        let text: String = entries.iter().map(|(hash, value)| encode(hash, value) + "\n").collect();
        let temp = file.with_extension("jsonl.tmp");
        std::fs::write(&temp, text)?;
        std::fs::rename(&temp, file)?;
        self.lines_in_file = entries.len();
        Ok(())
    }
}

fn trim(entries: &mut IndexMap<String, Translated>, max: usize) {
    while entries.len() > max {
        entries.shift_remove_index(0);
    }
}

fn hash(key: &str) -> String {
    Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn encode(hash: &str, value: &Translated) -> String {
    let mut line = json!({"k": hash, "t": value.text});
    if let Some(s) = &value.source_language {
        line["s"] = json!(s);
    }
    if let Some(e) = value.engine {
        line["e"] = json!(e.name());
    }
    line.to_string()
}

fn decode(line: &str) -> Option<(String, Translated)> {
    let json: Value = serde_json::from_str(line).ok()?;
    let hash = json.get("k")?.as_str()?.to_owned();
    let text = json.get("t")?.as_str()?.to_owned();
    let source_language = json.get("s").and_then(Value::as_str).map(str::to_owned);
    let engine = json.get("e").and_then(Value::as_str).and_then(Engine::from_name);
    Some((hash, Translated { text, source_language, engine }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    // omnia-android's OmniaGeminiKeyCheckTest.
    fn problem(check: GeminiKeyCheck) -> (GeminiKeyProblem, Option<String>) {
        match check {
            GeminiKeyCheck::Failed { problem, detail } => (problem, detail),
            other => panic!("expected a failure, got {other:?}"),
        }
    }

    #[test]
    fn an_invalid_key_is_recognised_from_googles_reason() {
        let body = r#"{"error": {"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT",
            "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID", "domain": "googleapis.com"}]}}"#;
        let (kind, detail) = problem(gemini_key_problem(400, Some(body)));
        assert_eq!(kind, GeminiKeyProblem::Invalid);
        assert_eq!(detail.as_deref(), Some("API key not valid. Please pass a valid API key."));
    }

    #[test]
    fn a_project_without_the_api_is_told_apart_from_other_refusals() {
        let disabled = r#"{"error": {"code": 403, "message": "Generative Language API has not been used in project 1 before or it is disabled.",
            "details": [{"reason": "SERVICE_DISABLED"}]}}"#;
        assert_eq!(problem(gemini_key_problem(403, Some(disabled))).0, GeminiKeyProblem::ApiNotEnabled);
        assert_eq!(problem(gemini_key_problem(403, Some(r#"{"error": {"code": 403, "message": "Requests are blocked."}}"#))).0, GeminiKeyProblem::NotAllowed);
    }

    #[test]
    fn limits_a_missing_model_and_odd_answers() {
        assert_eq!(problem(gemini_key_problem(429, Some("{}"))).0, GeminiKeyProblem::LimitReached);
        assert_eq!(problem(gemini_key_problem(404, None)).0, GeminiKeyProblem::ModelNotFound);
        let (kind, detail) = problem(gemini_key_problem(500, Some("<html>oops</html>")));
        assert_eq!(kind, GeminiKeyProblem::Other);
        assert_eq!(detail.as_deref(), Some("HTTP 500"));
        assert_eq!(problem(gemini_key_problem(400, Some(r#"{"error": {"details": "not a list"}}"#))).0, GeminiKeyProblem::Other);
    }

    #[test]
    fn pasting_cant_add_spaces_line_breaks_or_quotes_to_a_key() {
        assert_eq!(clean_gemini_key(" \"AIzaSyA-bc\nDEF_123\" \n"), "AIzaSyA-bcDEF_123");
        assert_eq!(clean_gemini_key("   "), "");
    }

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("omnia-translation-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn translations_last_between_launches_without_storing_the_original() {
        let file = temp_dir().join("cache.jsonl");
        let hello = Translated { text: "Hello \"there\"\nfriend".into(), source_language: Some("fr".into()), engine: Some(Engine::Telegram) };
        DiskCache::new(Some(file.clone()), 4000).put("en\u{0}Bonjour", hello.clone());
        assert_eq!(DiskCache::new(Some(file.clone()), 4000).get("en\u{0}Bonjour"), Some(hello));
        assert_eq!(DiskCache::new(Some(file.clone()), 4000).get("en\u{0}Salut"), None);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("Bonjour"));
    }

    #[test]
    fn keeps_the_newest_entries_and_compacts_the_file() {
        let file = temp_dir().join("cache.jsonl");
        let mut cache = DiskCache::new(Some(file.clone()), 3);
        for i in 1..=10 {
            cache.put(&format!("key{i}"), Translated { text: format!("text{i}"), source_language: None, engine: None });
        }
        let mut reloaded = DiskCache::new(Some(file.clone()), 3);
        assert_eq!(reloaded.get("key1"), None);
        assert_eq!(reloaded.get("key10").map(|t| t.text), Some("text10".into()));
        assert_eq!(reloaded.get("key8").map(|t| t.text), Some("text8".into()));
        assert!(std::fs::read_to_string(&file).unwrap().lines().count() <= 6);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let file = temp_dir().join("cache.jsonl");
        std::fs::write(&file, "not json\n{\"k\":\"x\"}\n").unwrap();
        assert_eq!(DiskCache::new(Some(file), 4000).get("anything"), None);
    }

    #[test]
    fn reads_the_phones_lines() {
        let line = format!(r#"{{"k":"{}","t":"Hello","s":"fr","e":"Telegram"}}"#, hash("en\u{0}Bonjour"));
        let file = temp_dir().join("cache.jsonl");
        std::fs::write(&file, line + "\n").unwrap();
        let got = DiskCache::new(Some(file), 4000).get("en\u{0}Bonjour").unwrap();
        assert_eq!((got.text.as_str(), got.engine), ("Hello", Some(Engine::Telegram)));
    }

    #[test]
    fn tells_languages() {
        assert_eq!(identify("¿Dónde está la biblioteca? Necesito un libro para mañana.").as_deref(), Some("es"));
        assert_eq!(identify("Я сегодня не могу, давай завтра вечером встретимся у метро").as_deref(), Some("ru"));
        assert_eq!(identify("Що ти робиш сьогодні ввечері?").as_deref(), Some("uk"));
        assert_eq!(identify("lol ok"), None);
        let texts: Vec<String> = ["Hola", "¿Qué tal estás hoy, amigo mío?", "Muy bien, gracias por preguntar", "ok"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(detect_language(&texts).as_deref(), Some("es"));
        assert_eq!(two_letters("en_AU.UTF-8").as_deref(), Some("en"));
        assert_eq!(two_letters("pt-BR").as_deref(), Some("pt"));
        assert_eq!(language_name("es"), Some("Spanish"));
    }

    type Answers = Mutex<Vec<Result<Vec<Option<String>>, EngineError>>>;

    #[derive(Default)]
    struct Fake {
        telegram: Answers,
        gemini: Answers,
        telegram_calls: AtomicUsize,
        gemini_calls: AtomicUsize,
    }

    #[async_trait]
    impl Engines for Arc<Fake> {
        async fn telegram(&self, texts: &[String], _target: &str) -> Result<Vec<Option<String>>, EngineError> {
            self.telegram_calls.fetch_add(1, Ordering::Relaxed);
            let mut answers = self.telegram.lock().unwrap_or_else(|e| e.into_inner());
            if answers.is_empty() { Ok(texts.iter().map(|t| Some(format!("tg:{t}"))).collect()) } else { answers.remove(0) }
        }
        async fn gemini(&self, _key: &str, texts: &[String], _target: &str, _name: &str) -> Result<Vec<Option<String>>, EngineError> {
            self.gemini_calls.fetch_add(1, Ordering::Relaxed);
            let mut answers = self.gemini.lock().unwrap_or_else(|e| e.into_inner());
            if answers.is_empty() { Ok(texts.iter().map(|t| Some(format!("gm:{t}"))).collect()) } else { answers.remove(0) }
        }
    }

    fn texts(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    const ES: &str = "¿Dónde está la biblioteca? Necesito un libro para mañana.";
    const EN: &str = "Where is the library? I need a book for tomorrow morning.";
    const FR: &str = "Je voudrais un café au lait, s'il vous plaît, merci beaucoup.";
    const DE: &str = "Ich habe heute keine Zeit, vielleicht morgen Abend.";

    #[tokio::test]
    async fn telegram_first_and_texts_in_the_target_language_go_nowhere() {
        let fake = Arc::new(Fake::default());
        let translator = Translator::new(fake.clone(), None, None, None, "en-AU");
        let answer = translator.translate(&texts(&[ES, EN]), None).await;
        let first = answer.results[0].as_ref().unwrap();
        assert_eq!((first.text.clone(), first.engine), (format!("tg:{ES}"), Some(Engine::Telegram)));
        assert_eq!(answer.results[1], None);
        assert_eq!(answer.problem, None);
        // Both are cached: asking again sends nothing.
        translator.translate(&texts(&[ES, EN]), None).await;
        assert_eq!(fake.telegram_calls.load(Ordering::Relaxed), 1);
        assert_eq!(translator.cached_translation(ES), Some(format!("tg:{ES}")));
        assert_eq!(translator.cached_translation(EN), None);
    }

    #[tokio::test]
    async fn gemini_takes_what_telegram_left_and_telegram_pauses_as_asked() {
        let fake = Arc::new(Fake::default());
        fake.telegram.lock().unwrap_or_else(|e| e.into_inner()).push(Err(EngineError::Paused(Duration::from_secs(120))));
        let translator = Translator::new(fake.clone(), None, None, Some("key".into()), "en");
        let answer = translator.translate(&texts(&[ES]), None).await;
        assert_eq!(answer.results[0].as_ref().unwrap().engine, Some(Engine::Gemini));
        // Telegram isn't asked while paused.
        translator.translate(&texts(&[FR]), None).await;
        assert_eq!(fake.telegram_calls.load(Ordering::Relaxed), 1);
        assert_eq!(fake.gemini_calls.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn a_text_telegram_gave_nothing_for_goes_to_gemini() {
        let fake = Arc::new(Fake::default());
        fake.telegram.lock().unwrap_or_else(|e| e.into_inner()).push(Ok(vec![Some("one".into()), None]));
        let translator = Translator::new(fake.clone(), None, None, Some("key".into()), "en");
        let answer = translator.translate(&texts(&[ES, DE]), None).await;
        assert_eq!(answer.results[0].as_ref().unwrap().text, "one");
        assert_eq!(answer.results[1].as_ref().unwrap().text, format!("gm:{DE}"));
        // Telegram wasn't paused for it.
        translator.translate(&texts(&[FR]), None).await;
        assert_eq!(fake.telegram_calls.load(Ordering::Relaxed), 2);
    }

    #[tokio::test]
    async fn with_no_engine_left_it_says_why_and_caches_nothing() {
        let fake = Arc::new(Fake::default());
        fake.telegram.lock().unwrap_or_else(|e| e.into_inner()).push(Err(EngineError::Failed("the server answered 503".into())));
        let translator = Translator::new(fake.clone(), None, None, None, "en");
        let answer = translator.translate(&texts(&[ES]), None).await;
        assert_eq!(answer.results, vec![None]);
        let problem = answer.problem.unwrap();
        assert!(problem.contains("503") && problem.contains("no Gemini key"), "{problem}");
        // Tried again once Telegram is back (its pause over, here by hand).
        *translator.telegram_paused_until.lock().unwrap_or_else(|e| e.into_inner()) = 0;
        assert!(translator.translate(&texts(&[ES]), None).await.results[0].is_some());
    }

    #[tokio::test]
    async fn an_answer_of_the_wrong_length_is_not_used() {
        let fake = Arc::new(Fake::default());
        fake.telegram.lock().unwrap_or_else(|e| e.into_inner()).push(Ok(vec![Some("only one".into())]));
        let translator = Translator::new(fake.clone(), None, None, Some("k".into()), "en");
        let answer = translator.translate(&texts(&[ES, DE]), None).await;
        assert_eq!(answer.results[0].as_ref().unwrap().engine, Some(Engine::Gemini));
    }

    #[tokio::test]
    async fn settings_are_kept_on_this_computer() {
        let file = temp_dir().join("translation.json");
        let translator = Translator::new(Arc::new(Fake::default()), None, Some(file.clone()), None, "en");
        translator.set_room_translated("!a", true);
        translator.set_outgoing_language("!a", Some("es"));
        let again = Translator::new(Arc::new(Fake::default()), None, Some(file.clone()), None, "en");
        assert!(again.is_room_translated("!a"));
        assert_eq!(again.outgoing_language("!a").as_deref(), Some("es"));
        again.dismiss_offer("!a");
        let s = again.settings();
        assert!(s.rooms.is_empty() && s.outgoing.is_empty() && s.offer_dismissed == vec!["!a".to_owned()]);
    }
}
