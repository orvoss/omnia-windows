//! Port of omnia-android's `OmniaReportedAds` and `OmniaAdFilter`: omnia's ad blocking.
//!
//! What the user set about ads ([`AdSettings`], account data `reported_ads`, see omnia-server's
//! `docs/ACCOUNT_DATA.md`): the ads they reported ("Report as ad"), the messages they said aren't ads, and whether
//! Telegram posts marked as ads ([`super::telegram_ads`]) are hidden. Messages like a reported ad are hidden from then
//! on, in every chat: the same text (or nearly: [`SIMILARITY`] of its words), or a link to one of its links.
//!
//! What they hide is kept in a process-wide filter ([`AdFilter`]), as [`super::bridge_noise::is_bridge_noise`], which
//! hides them, has no session. omnia-server's status service also turns the settings into push rules.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, RwLock};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::account_data::{AccountDataType, boolean, long, object, overlay, strings, text};
use super::event_facts::MessageFacts;
use super::network::Network;
use super::telegram_ads;

/// The share of words two texts must have in common (of the words in either) to be the same ad.
pub const SIMILARITY: f64 = 0.6;
/// Texts with fewer different words than this must match exactly, as a few words in common mean little.
pub const MIN_SIMILAR_WORDS: usize = 6;
/// An ad's text keeps at most this many words.
pub const MAX_WORDS: usize = 300;
// Older ones are dropped past these, so the account data and the matching stay small.
const MAX_ADS: usize = 500;
const MAX_NOT_ADS: usize = 1000;
const MAX_RECENT: usize = 50;
const MAX_RECENT_TEXT: usize = 300;

/// A message the user reported as an ad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportedAd {
    /// The ad's words ([`words`]), lowercased, joined by single spaces; empty for a photo with no caption.
    pub text: String,
    /// What the ad linked to that the user chose to hide too ([`links_in`]).
    pub links: Vec<String>,
    /// The reported message, hidden even when it has no text.
    pub event_id: Option<String>,
    /// When it was reported, ms.
    pub at: i64,
}

/// The user's ad settings: account data `app.omnia.reported_ads`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdSettings {
    /// Oldest first.
    pub reported: Vec<ReportedAd>,
    /// Event IDs of messages the user said aren't ads ("Not an ad"): never hidden as ads. Oldest first.
    pub not_ads: Vec<String>,
    /// Whether Telegram posts marked as ads are hidden (on unless the user turned it off).
    pub hide_marked: bool,
}

impl Default for AdSettings {
    fn default() -> Self {
        Self { reported: Vec::new(), not_ads: Vec::new(), hide_marked: true }
    }
}

impl AdSettings {
    /// Reports a message as an ad: its `text` (caption for a photo), the `links` the user picked, and `event_id`.
    pub fn report(&mut self, text: Option<&str>, links: &[String], event_id: Option<&str>, now: i64) {
        let mut unique: Vec<String> = Vec::new();
        for link in links {
            if !unique.contains(link) {
                unique.push(link.clone());
            }
        }
        self.reported.push(ReportedAd {
            text: words(text.unwrap_or_default()).into_iter().take(MAX_WORDS).collect::<Vec<_>>().join(" "),
            links: unique,
            event_id: event_id.map(str::to_owned),
            at: now,
        });
        keep_last(&mut self.reported, MAX_ADS);
        if let Some(id) = event_id {
            self.not_ads.retain(|n| n != id);
        }
    }

    /// Takes a reported ad out (by when it was reported and its text, as the spec matches entries).
    pub fn remove(&mut self, at: i64, text: &str) {
        self.reported.retain(|ad| !(ad.at == at && ad.text == text));
    }

    /// "Not an ad": shows a message hidden as an ad, and never hides it again.
    pub fn mark_not_ad(&mut self, event_id: &str) {
        self.not_ads.retain(|n| n != event_id);
        self.not_ads.push(event_id.to_owned());
        keep_last(&mut self.not_ads, MAX_NOT_ADS);
    }

    pub fn set_hide_marked(&mut self, hide: bool) {
        self.hide_marked = hide;
    }
}

fn keep_last<T>(list: &mut Vec<T>, max: usize) {
    if list.len() > max {
        list.drain(..list.len() - max);
    }
}

/// How the spec matches a stored ad with the one written over it, to keep its unknown keys.
fn ad_key(at: Option<String>, text: Option<String>) -> String {
    format!("{} {}", at.unwrap_or_default(), text.unwrap_or_default())
}

impl AccountDataType for AdSettings {
    const EVENT_SUFFIX: &'static str = "reported_ads";

    fn parse(content: &Value) -> Self {
        if !content.is_object() {
            return Self::default();
        }
        let reported = content
            .get("ads")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|ad| ad.is_object())
            .map(|ad| ReportedAd {
                text: text(ad.get("text")).unwrap_or_default(),
                links: strings(ad.get("links")).into_iter().map(str::to_owned).collect(),
                event_id: text(ad.get("event_id")),
                at: long(ad.get("at")).unwrap_or(0),
            })
            .collect();
        AdSettings {
            reported,
            not_ads: strings(content.get("not_ads")).into_iter().map(str::to_owned).collect(),
            hide_marked: boolean(content.get("hide_marked")).unwrap_or(true),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        let before: HashMap<String, Map<String, Value>> = previous
            .get("ads")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|ad| Some((ad_key(text(ad.get("at")), text(ad.get("text"))), ad.as_object()?.clone())))
            .collect();
        let ads = self.reported.iter().map(|ad| {
            let base = before.get(&ad_key(Some(ad.at.to_string()), Some(ad.text.clone()))).cloned().unwrap_or_default();
            overlay(
                base,
                [
                    ("text", Some(json!(ad.text))),
                    ("links", Some(json!(ad.links))),
                    ("event_id", ad.event_id.as_ref().map(|id| json!(id))),
                    ("at", Some(json!(ad.at))),
                ],
            )
        });
        overlay(
            object(previous),
            [
                ("version", Some(json!(1))),
                ("ads", Some(Value::Array(ads.collect()))),
                ("not_ads", Some(json!(self.not_ads))),
                ("hide_marked", Some(json!(self.hide_marked))),
            ],
        )
    }
}

/// Why a message was hidden as an ad.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AdReason {
    /// Marked as an ad by its channel ([`telegram_ads::marker_in`]): "#реклам", "erid"...
    Marked { marker: String },
    /// The message the user reported.
    Reported,
    /// Like an ad the user reported.
    LikeReported,
    /// Links to `link`, from an ad the user reported.
    ReportedLink { link: String },
}

/// An ad hidden from a chat, for Settings' "Recently hidden" (the last [`MAX_RECENT`], kept on this computer across
/// restarts in `recently_hidden_ads.json` in the data folder).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HiddenAd {
    pub event_id: String,
    pub sender: String,
    pub text: String,
    pub reason: AdReason,
    pub hidden_at: i64,
}

/// What [`AdSettings`] hide, ready to check messages against.
pub struct Matcher {
    not_ads: HashSet<String>,
    hide_marked: bool,
    event_ids: HashSet<String>,
    exact_texts: HashSet<String>,
    similar_texts: Vec<HashSet<String>>,
    links: HashSet<String>,
}

impl Matcher {
    pub fn new(settings: &AdSettings) -> Self {
        let mut exact_texts = HashSet::new();
        let mut similar_texts = Vec::new();
        for ad in settings.reported.iter().filter(|ad| !ad.text.is_empty()) {
            let words: HashSet<String> = ad.text.split(' ').map(str::to_owned).collect();
            if words.len() >= MIN_SIMILAR_WORDS {
                similar_texts.push(words);
            } else {
                exact_texts.insert(ad.text.clone());
            }
        }
        Self {
            not_ads: settings.not_ads.iter().cloned().collect(),
            hide_marked: settings.hide_marked,
            event_ids: settings.reported.iter().filter_map(|ad| ad.event_id.clone()).collect(),
            exact_texts,
            similar_texts,
            links: settings.reported.iter().flat_map(|ad| ad.links.iter().cloned()).collect(),
        }
    }

    /// Whether nothing was reported.
    fn is_empty(&self) -> bool {
        self.event_ids.is_empty() && self.exact_texts.is_empty() && self.similar_texts.is_empty() && self.links.is_empty()
    }

    /// Why `message` (event `event_id` from `sender`) is an ad, or `None` if it isn't one.
    pub fn reason_for(&self, sender: &str, message: &MessageFacts, event_id: Option<&str>) -> Option<AdReason> {
        if event_id.is_some_and(|id| self.not_ads.contains(id)) {
            return None;
        }
        if self.hide_marked
            && let Some(marker) = telegram_ads::marker_in_message(sender, message)
        {
            return Some(AdReason::Marked { marker });
        }
        if self.is_empty() || !is_checked(sender) {
            return None;
        }
        self.reason_for_event(event_id).or_else(|| telegram_ads::texts(message).into_iter().find_map(|t| self.reason_for_text(t)))
    }

    /// For a notification or search result, which only has the message's `body`.
    pub fn reason_for_body(&self, sender: &str, body: Option<&str>, event_id: Option<&str>) -> Option<AdReason> {
        if event_id.is_some_and(|id| self.not_ads.contains(id)) {
            return None;
        }
        if self.hide_marked
            && let Some(marker) = telegram_ads::marker_in_notification(sender, body)
        {
            return Some(AdReason::Marked { marker });
        }
        if self.is_empty() || !is_checked(sender) {
            return None;
        }
        self.reason_for_event(event_id).or_else(|| body.and_then(|b| self.reason_for_text(b)))
    }

    fn reason_for_event(&self, event_id: Option<&str>) -> Option<AdReason> {
        event_id.filter(|id| self.event_ids.contains(*id)).map(|_| AdReason::Reported)
    }

    fn reason_for_text(&self, text: &str) -> Option<AdReason> {
        if text.trim().is_empty() {
            return None;
        }
        if !self.links.is_empty()
            && let Some(link) = links_in(text).into_iter().find(|l| self.links.contains(l))
        {
            return Some(AdReason::ReportedLink { link });
        }
        let words: Vec<String> = words(text).into_iter().take(MAX_WORDS).collect();
        if words.is_empty() {
            return None;
        }
        if self.exact_texts.contains(&words.join(" ")) {
            return Some(AdReason::LikeReported);
        }
        let set: HashSet<String> = words.into_iter().collect();
        if set.len() < MIN_SIMILAR_WORDS {
            return None;
        }
        self.similar_texts.iter().any(|ad| is_similar(&set, ad)).then_some(AdReason::LikeReported)
    }
}

fn is_similar(a: &HashSet<String>, b: &HashSet<String>) -> bool {
    let (small, large) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    // The share can't reach SIMILARITY when one has far more words.
    if (small.len() as f64) < large.len() as f64 * SIMILARITY {
        return false;
    }
    let common = small.iter().filter(|w| large.contains(*w)).count();
    common as f64 / (a.len() + b.len() - common) as f64 >= SIMILARITY
}

/// Only bridged people's messages are checked against reported ads: not bridge bots' (except the Telegram bridge
/// bot, which posts Telegram's sponsored messages), nor the user's own.
fn is_checked(sender: &str) -> bool {
    Network::of_user(sender).is_some() && Network::is_reportable_ad_sender(sender)
}

/// The process-wide ad filter: the current settings' [`Matcher`], the ads hidden lately, and a counter that changes
/// when the settings do, so open chats can arrange themselves again.
pub struct AdFilter;

static CURRENT: LazyLock<RwLock<Arc<Matcher>>> = LazyLock::new(|| RwLock::new(Arc::new(Matcher::new(&AdSettings::default()))));
/// The ads hidden lately, newest first; `None` until read from the data folder (at first use).
static RECENTLY_HIDDEN: Mutex<Option<Vec<HiddenAd>>> = Mutex::new(None);
static CHANGES: LazyLock<tokio::sync::watch::Sender<u64>> = LazyLock::new(|| tokio::sync::watch::channel(0).0);

#[cfg(test)]
thread_local! {
    // Tests run in parallel: each sets its own filter instead of the process's.
    static TEST_CURRENT: std::cell::RefCell<Option<Arc<Matcher>>> = const { std::cell::RefCell::new(None) };
}

impl AdFilter {
    /// The current settings' matcher.
    pub fn current() -> Arc<Matcher> {
        #[cfg(test)]
        if let Some(m) = TEST_CURRENT.with(|t| t.borrow().clone()) {
            return m;
        }
        CURRENT.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set(settings: &AdSettings) {
        #[cfg(test)]
        {
            TEST_CURRENT.with(|t| *t.borrow_mut() = Some(Arc::new(Matcher::new(settings))));
        }
        #[cfg(not(test))]
        {
            *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(Matcher::new(settings));
            CHANGES.send_modify(|n| *n += 1);
        }
    }

    /// Changes when the settings do.
    pub fn changes() -> tokio::sync::watch::Receiver<u64> {
        CHANGES.subscribe()
    }

    /// Remembers that a chat hid `event_id` as an ad, for "Recently hidden".
    pub fn note_hidden(event_id: &str, sender: &str, message: &MessageFacts, reason: AdReason, now: i64) {
        let text: String =
            telegram_ads::texts(message).into_iter().next().unwrap_or_default().chars().take(MAX_RECENT_TEXT).collect();
        let ad = HiddenAd { event_id: event_id.to_owned(), sender: sender.to_owned(), text, reason, hidden_at: now };
        let mut guard = RECENTLY_HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        let hidden = guard.get_or_insert_with(load_hidden);
        if add_hidden(hidden, ad) {
            save_hidden(hidden);
        }
    }

    /// The ads hidden from chats lately (also before this run), newest first.
    pub fn recently_hidden() -> Vec<HiddenAd> {
        RECENTLY_HIDDEN.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(load_hidden).clone()
    }

    pub fn forget_hidden(event_id: &str) {
        let mut guard = RECENTLY_HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        let hidden = guard.get_or_insert_with(load_hidden);
        if remove_hidden(hidden, event_id) {
            save_hidden(hidden);
        }
    }
}

/// Puts `ad` first, unless its message is in the list already; the list keeps the newest [`MAX_RECENT`]. Whether it
/// changed.
fn add_hidden(hidden: &mut Vec<HiddenAd>, ad: HiddenAd) -> bool {
    if hidden.iter().any(|h| h.event_id == ad.event_id) {
        return false;
    }
    hidden.insert(0, ad);
    hidden.truncate(MAX_RECENT);
    true
}

/// Takes a message out of the list. Whether it was there.
fn remove_hidden(hidden: &mut Vec<HiddenAd>, event_id: &str) -> bool {
    let before = hidden.len();
    hidden.retain(|h| h.event_id != event_id);
    hidden.len() != before
}

#[cfg(not(test))]
fn hidden_file() -> std::path::PathBuf {
    crate::matrix::store::data_dir().join("recently_hidden_ads.json")
}

/// The list as written to the file.
fn write_hidden(hidden: &[HiddenAd]) -> String {
    serde_json::to_string(hidden).unwrap_or_else(|_| "[]".to_owned())
}

/// The list in a file's `text`, newest first and at most [`MAX_RECENT`]; empty if it isn't a list of hidden ads.
fn read_hidden(text: &str) -> Vec<HiddenAd> {
    let mut hidden: Vec<HiddenAd> = serde_json::from_str(text).unwrap_or_default();
    hidden.truncate(MAX_RECENT);
    hidden
}

/// Writes `contents` to `path` through a temporary file next to it, so a crash leaves the old file or the new one.
fn write_atomically(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut temp = path.as_os_str().to_owned();
    temp.push(".tmp");
    let temp = std::path::PathBuf::from(temp);
    std::fs::write(&temp, contents)?;
    std::fs::rename(&temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&temp);
    })
}

// Tests run in parallel and share the process's list: they keep to memory and the real data folder alone.
#[cfg(test)]
fn load_hidden() -> Vec<HiddenAd> {
    Vec::new()
}

#[cfg(not(test))]
fn load_hidden() -> Vec<HiddenAd> {
    std::fs::read_to_string(hidden_file()).map(|text| read_hidden(&text)).unwrap_or_default()
}

#[cfg(test)]
fn save_hidden(_hidden: &[HiddenAd]) {}

/// Has the file written by a background thread (never the caller's, which may be an async executor's): the thread
/// waits for a list, skips to the newest if more came meanwhile, and writes it.
#[cfg(not(test))]
fn save_hidden(hidden: &[HiddenAd]) {
    static WRITER: LazyLock<Option<std::sync::mpsc::Sender<String>>> = LazyLock::new(|| {
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        std::thread::Builder::new()
            .name("recently-hidden-ads".into())
            .spawn(move || {
                while let Ok(mut contents) = rx.recv() {
                    while let Ok(newer) = rx.try_recv() {
                        contents = newer;
                    }
                    if let Err(e) = write_atomically(&hidden_file(), &contents) {
                        tracing::warn!("Couldn't save the recently hidden ads: {e}");
                    }
                }
            })
            .ok()
            .map(|_| tx)
    });
    if let Some(writer) = WRITER.as_ref() {
        let _ = writer.send(write_hidden(hidden));
    }
}

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\p{L}\p{N}]+").expect("valid regex"));
// Kotlin's have lookbehinds `(?<![\w.])` and `(?<![\w.@/])` (Java's `\w`: ASCII letters, digits, `_`), which Rust's
// regex lacks: `preceded_by` checks those by hand.
static TELEGRAM_LINK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:t\.me|telegram\.me|telegram\.dog)/(?:s/)?([a-z][a-z0-9_]{3,31})\b").expect("valid regex")
});
static TELEGRAM_INVITE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:t\.me|telegram\.me|telegram\.dog)/(?:\+|joinchat/)([a-z0-9_-]{8,})").expect("valid regex")
});
static MENTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"@([A-Za-z][A-Za-z0-9_]{4,31})\b").expect("valid regex"));
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b(?:https?://|www\.)([a-z0-9.-]+\.[a-z]{2,})(/[^\s"'<>)]*)?"#).expect("valid regex")
});
const TELEGRAM_HOSTS: [&str; 3] = ["t.me", "telegram.me", "telegram.dog"];
const TELEGRAM_RESERVED_PATHS: [&str; 10] =
    ["joinchat", "addstickers", "addemoji", "share", "proxy", "socks", "iv", "c", "s", "boost"];
const SHORT_LINK_HOSTS: [&str; 10] =
    ["bit.ly", "tinyurl.com", "clck.ru", "goo.gl", "t.co", "cutt.ly", "is.gd", "vk.cc", "u.to", "rb.gy"];
const COMMON_HOSTS: [&str; 29] = [
    "youtube.com", "youtu.be", "google.com", "instagram.com", "facebook.com", "fb.com", "x.com", "twitter.com",
    "tiktok.com", "vk.com", "wikipedia.org", "apple.com", "github.com", "reddit.com", "linkedin.com", "whatsapp.com",
    "wa.me", "discord.com", "discord.gg", "spotify.com", "telegra.ph", "yandex.ru", "ya.ru", "dzen.ru", "rutube.ru",
    "threads.net", "medium.com", "amazon.com", "maps.app.goo.gl",
];

/// `text`'s words, lowercased, in order (letters and digits; links' parts are words too).
pub fn words(text: &str) -> Vec<String> {
    WORD.find_iter(&text.to_lowercase()).map(|m| m.as_str().to_owned()).collect()
}

/// Whether the character before byte `start` of `text` is one of Java's `\w` or one of `extra`.
fn preceded_by(text: &str, start: usize, extra: &[char]) -> bool {
    text[..start].chars().next_back().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_' || extra.contains(&c))
}

/// What `text` links to that a reported ad's links can hold, in the order found: Telegram usernames (`t.me/name`,
/// `@name`), websites' hosts (not big sites like YouTube, which anyone links to) and short links.
pub fn links_in(text: &str) -> Vec<String> {
    let mut links: Vec<String> = Vec::new();
    let mut add = |link: String| {
        if !links.contains(&link) {
            links.push(link);
        }
    };
    for c in TELEGRAM_LINK.captures_iter(text) {
        let whole = c.get(0).unwrap();
        if preceded_by(text, whole.start(), &['.']) {
            continue;
        }
        let path = c[1].to_lowercase();
        if !TELEGRAM_RESERVED_PATHS.contains(&path.as_str()) {
            add(format!("t.me/{path}"));
        }
    }
    for c in TELEGRAM_INVITE.captures_iter(text) {
        if !preceded_by(text, c.get(0).unwrap().start(), &['.']) {
            add(format!("t.me/+{}", &c[1]));
        }
    }
    for c in MENTION.captures_iter(text) {
        if !preceded_by(text, c.get(0).unwrap().start(), &['.', '@', '/']) {
            add(format!("t.me/{}", c[1].to_lowercase()));
        }
    }
    for c in URL.captures_iter(text) {
        let host = c[1].to_lowercase();
        let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
        let path = c.get(2).map_or("", |m| m.as_str()).trim_matches('/');
        let path = path.split('/').next().unwrap_or_default();
        if TELEGRAM_HOSTS.contains(&host.as_str()) {
            continue;
        } else if SHORT_LINK_HOSTS.contains(&host.as_str()) {
            if !path.is_empty() {
                add(format!("{host}/{path}"));
            }
        } else if COMMON_HOSTS.iter().any(|h| host == *h || host.ends_with(&format!(".{h}"))) {
            continue;
        } else if host.contains('.') {
            add(host);
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::bridge_noise::{is_bridge_noise, is_bridge_noise_notification};
    use crate::omnia::event_facts::EventContent;

    const TELEGRAM_CHANNEL: &str = "@telegram_-1001234567:example.com";
    const WHATSAPP_PERSON: &str = "@whatsapp_61400000000:example.com";
    const MATRIX_PERSON: &str = "@alice:example.com";
    const BRIDGE_BOT: &str = "@whatsappbot:example.com";
    const TELEGRAM_BOT: &str = "@telegrambot:example.com";
    const AD: &str = "🔥 Best VPN in Russia! Fast, no logs, works with YouTube. 50% off today only: t.me/CoolVpnBot";

    fn report(text: Option<&str>, links: &[&str], event_id: Option<&str>) {
        AdFilter::set(&AdSettings {
            reported: vec![ReportedAd {
                text: words(text.unwrap_or_default()).join(" "),
                links: links.iter().map(|l| l.to_string()).collect(),
                event_id: event_id.map(str::to_owned),
                at: 1,
            }],
            ..Default::default()
        });
    }

    fn noise(sender: &str, body: &str) -> bool {
        is_bridge_noise(sender, &EventContent::Message(MessageFacts::text(body)), None)
    }

    fn noise_with_id(sender: &str, body: &str, event_id: &str) -> bool {
        is_bridge_noise(sender, &EventContent::Message(MessageFacts::text(body)), Some(event_id))
    }

    fn reason(body: &str, event_id: Option<&str>) -> Option<AdReason> {
        AdFilter::current().reason_for(TELEGRAM_CHANNEL, &MessageFacts::text(body), event_id)
    }

    #[test]
    fn the_same_ad_is_hidden_again_even_slightly_changed() {
        report(Some(AD), &[], None);
        assert!(noise(TELEGRAM_CHANNEL, AD));
        assert!(noise(TELEGRAM_CHANNEL, &AD.replace("50%", "60%").replace("today", "this week")));
        assert!(!noise(TELEGRAM_CHANNEL, "Big news: the VPN law passed today in Russia"));
    }

    #[test]
    fn only_bridged_people_s_messages_are_hidden() {
        report(Some(AD), &[], None);
        assert!(noise(WHATSAPP_PERSON, AD));
        assert!(!noise(MATRIX_PERSON, AD));
        assert!(!noise(BRIDGE_BOT, AD));
        // The Telegram bridge bot posts Telegram's sponsored messages, so those can be reported.
        assert!(noise(TELEGRAM_BOT, AD));
    }

    #[test]
    fn short_ads_must_match_exactly() {
        report(Some("Buy now!"), &[], None);
        assert!(noise(TELEGRAM_CHANNEL, "buy NOW"));
        assert!(!noise(TELEGRAM_CHANNEL, "Buy now? I'll wait"));
    }

    #[test]
    fn messages_with_a_reported_link_are_hidden() {
        report(Some(AD), &["t.me/coolvpnbot"], None);
        assert!(noise(TELEGRAM_CHANNEL, "Totally different words, try @CoolVpnBot"));
        assert!(is_bridge_noise_notification(TELEGRAM_CHANNEL, Some("Join https://t.me/coolvpnbot?start=ad"), None));
        assert!(!noise(TELEGRAM_CHANNEL, "Try t.me/othervpnbot"));
    }

    #[test]
    fn the_reported_message_itself_is_hidden_by_its_id() {
        report(None, &[], Some("$photo"));
        assert!(noise_with_id(TELEGRAM_CHANNEL, "", "$photo"));
        assert!(is_bridge_noise_notification(TELEGRAM_CHANNEL, Some("Photo"), Some("$photo")));
        assert!(!noise_with_id(TELEGRAM_CHANNEL, "", "$other"));
    }

    #[test]
    fn links_in_a_message() {
        assert_eq!(links_in(AD), vec!["t.me/coolvpnbot"]);
        assert_eq!(
            links_in("Shop at https://www.CoolShop.example/sale?x=1, see youtube.com https://youtu.be/abc and https://bit.ly/3xYz"),
            vec!["coolshop.example", "bit.ly/3xYz"]
        );
        assert_eq!(links_in("Join t.me/+AbCdEf123456 or t.me/joinchat/AbCdEf123456"), vec!["t.me/+AbCdEf123456"]);
        assert!(links_in("mail me at bob@example.com").is_empty());
    }

    #[test]
    fn writes_and_reads_back() {
        let settings = AdSettings {
            reported: vec![
                ReportedAd { text: "best vpn".into(), links: vec!["t.me/coolvpnbot".into()], event_id: Some("$e".into()), at: 5 },
                ReportedAd { text: String::new(), links: vec![], event_id: None, at: 6 },
            ],
            not_ads: vec!["$x".into()],
            hide_marked: false,
        };
        assert_eq!(AdSettings::parse(&settings.write(&Value::Null)), settings);
        assert_eq!(AdSettings::parse(&json!("not json")), AdSettings::default());
        assert!(AdSettings::parse(&json!({"ads": []})).hide_marked);
    }

    #[test]
    fn writing_keeps_unknown_keys_of_the_event_and_of_each_ad() {
        let previous = json!({
            "version": 1,
            "future": true,
            "ads": [{"text": "buy now", "links": [], "at": 1, "score": 3}, {"text": "gone", "links": [], "at": 2, "x": 1}],
            "not_ads": [],
        });
        let mut settings = AdSettings::parse(&previous);
        settings.remove(2, "gone");
        settings.report(Some("New one"), &[], Some("$n"), 9);
        let written = settings.write(&previous);
        assert_eq!(written["future"], json!(true));
        assert_eq!(written["ads"][0], json!({"text": "buy now", "links": [], "at": 1, "score": 3}));
        assert_eq!(written["ads"][1], json!({"text": "new one", "links": [], "event_id": "$n", "at": 9}));
        assert_eq!(written["ads"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn reporting_takes_a_message_out_of_not_ads_and_lists_are_capped() {
        let mut settings = AdSettings::default();
        settings.mark_not_ad("$a");
        settings.mark_not_ad("$b");
        settings.mark_not_ad("$a");
        assert_eq!(settings.not_ads, vec!["$b", "$a"]);
        settings.report(Some("x"), &["t.me/a".into(), "t.me/a".into()], Some("$a"), 1);
        assert_eq!(settings.not_ads, vec!["$b"]);
        assert_eq!(settings.reported[0].links, vec!["t.me/a"]);
        for n in 0..600 {
            settings.report(Some(&format!("ad {n}")), &[], None, n);
        }
        assert_eq!(settings.reported.len(), MAX_ADS);
        assert_eq!(settings.reported[0].text, "ad 100");
    }

    #[test]
    fn reasons_say_why_a_message_is_an_ad() {
        report(Some(AD), &["t.me/coolvpnbot"], Some("$reported"));
        assert_eq!(reason("Sale #реклама", None), Some(AdReason::Marked { marker: "#реклам".into() }));
        assert_eq!(reason("x", Some("$reported")), Some(AdReason::Reported));
        assert_eq!(reason("see @coolvpnbot", None), Some(AdReason::ReportedLink { link: "t.me/coolvpnbot".into() }));
        assert_eq!(reason(&AD.replace("t.me/CoolVpnBot", ""), None), Some(AdReason::LikeReported));
    }

    #[test]
    fn a_message_the_user_said_isn_t_an_ad_is_never_hidden() {
        AdFilter::set(&AdSettings { not_ads: vec!["$fine".into()], ..Default::default() });
        assert!(!noise_with_id(TELEGRAM_CHANNEL, "Sale #ad", "$fine"));
        assert!(!is_bridge_noise_notification(TELEGRAM_CHANNEL, Some("Sale #ad"), Some("$fine")));
        assert!(noise_with_id(TELEGRAM_CHANNEL, "Sale #ad", "$other"));
    }

    #[test]
    fn marked_posts_show_when_the_user_turns_that_off_reported_ones_stay_hidden() {
        AdFilter::set(&AdSettings {
            reported: vec![ReportedAd { text: "buy now".into(), links: vec![], event_id: None, at: 1 }],
            hide_marked: false,
            ..Default::default()
        });
        assert!(!noise(TELEGRAM_CHANNEL, "Sale #ad"));
        assert!(!is_bridge_noise_notification(TELEGRAM_CHANNEL, Some("Sale #ad"), None));
        assert!(noise(TELEGRAM_CHANNEL, "Buy now"));
    }

    #[test]
    fn recently_hidden_keeps_each_message_once_newest_first() {
        let photo = MessageFacts::text("Sale #ad");
        AdFilter::note_hidden("$r1", "Shop", &photo, AdReason::Reported, 1);
        AdFilter::note_hidden("$r2", "Shop", &photo, AdReason::LikeReported, 2);
        AdFilter::note_hidden("$r1", "Shop", &photo, AdReason::Reported, 3);
        let ids: Vec<String> =
            AdFilter::recently_hidden().into_iter().map(|h| h.event_id).filter(|id| id.starts_with("$r")).collect();
        assert_eq!(ids, vec!["$r2", "$r1"]);
        AdFilter::forget_hidden("$r1");
        assert!(AdFilter::recently_hidden().iter().all(|h| h.event_id != "$r1"));
    }

    fn hidden_ad(n: i64) -> HiddenAd {
        HiddenAd { event_id: format!("$h{n}"), sender: "Shop".into(), text: format!("ad {n}"), reason: AdReason::LikeReported, hidden_at: n }
    }

    #[test]
    fn hidden_ads_are_written_and_read_back_with_every_reason() {
        let list = vec![
            HiddenAd { reason: AdReason::Marked { marker: "#реклам".into() }, ..hidden_ad(1) },
            HiddenAd { reason: AdReason::Reported, ..hidden_ad(2) },
            HiddenAd { reason: AdReason::LikeReported, ..hidden_ad(3) },
            HiddenAd { reason: AdReason::ReportedLink { link: "t.me/x".into() }, ..hidden_ad(4) },
        ];
        assert_eq!(read_hidden(&write_hidden(&list)), list);
        assert!(read_hidden("not json").is_empty());
        assert!(read_hidden("{}").is_empty());
    }

    #[test]
    fn hidden_ads_keep_the_newest_fifty() {
        let mut list = Vec::new();
        for n in 0..60 {
            assert!(add_hidden(&mut list, hidden_ad(n)));
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0].event_id, "$h59");
        assert_eq!(list[MAX_RECENT - 1].event_id, "$h10");
        // A message already in the list isn't added again.
        assert!(!add_hidden(&mut list, hidden_ad(59)));
        assert_eq!(list.len(), MAX_RECENT);
        // A file with more than that (written by a newer omnia) is cut when read.
        let many: Vec<HiddenAd> = (0..80).map(hidden_ad).collect();
        let read = read_hidden(&write_hidden(&many));
        assert_eq!(read.len(), MAX_RECENT);
        assert_eq!(read[0].event_id, "$h0");
    }

    #[test]
    fn forgetting_a_hidden_ad_takes_it_out() {
        let mut list: Vec<HiddenAd> = (0..3).map(hidden_ad).collect();
        assert!(remove_hidden(&mut list, "$h1"));
        assert!(!remove_hidden(&mut list, "$h1"));
        assert_eq!(list.iter().map(|h| h.event_id.as_str()).collect::<Vec<_>>(), vec!["$h0", "$h2"]);
    }

    #[test]
    fn hidden_ads_survive_a_restart_through_the_file() {
        let dir = std::env::temp_dir().join(format!("omnia-hidden-ads-{}", std::process::id()));
        let path = dir.join("recently_hidden_ads.json");
        let list: Vec<HiddenAd> = (0..3).map(hidden_ad).collect();
        write_atomically(&path, &write_hidden(&list)).unwrap();
        assert_eq!(read_hidden(&std::fs::read_to_string(&path).unwrap()), list);
        let shorter = &list[..1];
        write_atomically(&path, &write_hidden(shorter)).unwrap();
        assert_eq!(read_hidden(&std::fs::read_to_string(&path).unwrap()), shorter);
        assert!(!dir.join("recently_hidden_ads.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
