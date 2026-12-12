//! Port of omnia-android's `OmniaTelegramAds`.
//!
//! Ads posted in Telegram groups and channels, which omnia hides from chats, chat previews and notifications.
//!
//! A post is an ad when it carries a marking channels put on ads ([`marker_in`]):
//! - one of the hashtags Telegram channels mark ads with, the list of VChet's "Telegram Ad Filter"
//!   (<https://github.com/VChet/telegram-ad-filter>, MIT), plus a few more;
//! - the "erid" token Russian law puts on ads, or the word "реклама" with the advertiser's tax id (ИНН, ОГРН), which the
//!   law also asks for; a channel's own "Реклама: @manager" footer has neither, so its other posts stay;
//! - a phrase that says so: "на правах рекламы", "партнёрский пост", "sponsored post"...
//!
//! Only Telegram people's messages are checked, so nobody else's "#ad" is hidden. omnia-server's status service turns
//! the same lists into push rules (`TELEGRAM_AD_TAGS`, `TELEGRAM_AD_PHRASES`, `TELEGRAM_AD_LEGAL`): change both
//! together. [`super::reported_ads::AdFilter`] applies them, with the user's reported ads and exceptions.

use std::sync::LazyLock;

use regex::Regex;

use super::event_facts::{MessageFacts, MessageKind};
use super::network::Network;

// Matched whole, except the longer ones, which are stems ("#реклам" for "#реклама"; "#promo" for "#promotion"). Short
// ones like "#ad" must match exactly, or "#adidas" would be an ad.
const AD_TAGS: [&str; 24] = [
    "#ad", "#ads", "#advert", "#affiliate", "#collab", "#paid", "#partnership", "#promo", "#sponsor", "#sponsored",
    "#акция", "#взаимопиар", "#интеграция", "#партнерский", "#продвижение", "#промо", "#реклам", "#спонсор",
    "#免费红包", "#商务合作", "#好卡推荐", "#广告", "#推广", "#赞助",
];
const MIN_STEM_LENGTH: usize = 6;

// Said only of ads; matched as whole words, any spacing.
const AD_PHRASES: [&str; 13] = [
    "на правах рекламы",
    "рекламный пост",
    "партнерский пост",
    "партнёрский пост",
    "партнерский материал",
    "партнёрский материал",
    "спонсор поста",
    "спонсорский пост",
    "sponsored post",
    "paid partnership",
    "paid promotion",
    "this post is sponsored",
    "promoted post",
];

// Russia's ad law: "Реклама." with the advertiser and their tax id.
const LEGAL_AD_WORD: &str = "реклама";
const LEGAL_IDS: [&str; 3] = ["инн", "огрн", "огрнип"];

static HASHTAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#[\p{L}\p{N}_]+").expect("valid regex"));
// "erid: 2VtzqvWgxEU" or "erid=..." (Russian ad registry id). Kotlin also has a lookbehind so it isn't inside a word;
// Rust's regex has none, so `contains_erid` checks that by hand.
static ERID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"erid(?:\s*[:=]?\s*)[\p{L}\p{N}]{6,}").expect("valid regex"));
// Each phrase with any spacing between its words. Kotlin wraps them in `(?<![\p{L}\p{N}_])...(?![\p{L}\p{N}_])`;
// `has_phrase` checks those ends by hand.
static PHRASES: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    AD_PHRASES
        .iter()
        .map(|phrase| {
            let words: Vec<String> = phrase.split(' ').map(regex::escape).collect();
            (*phrase, Regex::new(&words.join(r"\s+")).expect("valid regex"))
        })
        .collect()
});

/// Whether `message`, sent by `sender`, is an ad.
pub fn is_ad(sender: &str, message: &MessageFacts) -> bool {
    marker_in_message(sender, message).is_some()
}

/// The marking that makes `message` (sent by `sender`) an ad ("#реклама", "erid", a phrase), or `None`. The Telegram
/// bridge bot's copies of Telegram's own sponsored messages are ads too ([`sponsored_in`]).
pub fn marker_in_message(sender: &str, message: &MessageFacts) -> Option<String> {
    marker_in_texts(sender, texts(message))
}

/// [`marker_in_message`] for a notification or search result, which only has the message's `body`.
pub fn marker_in_notification(sender: &str, body: Option<&str>) -> Option<String> {
    marker_in_texts(sender, body.into_iter().collect())
}

fn marker_in_texts(sender: &str, texts: Vec<&str>) -> Option<String> {
    if Network::of_user(sender) != Some(Network::Telegram) {
        return None;
    }
    if Network::is_bridge_bot(sender) {
        // The bot's own notices ("Successfully logged in") aren't ads; only its copies of sponsored messages are.
        return texts.into_iter().find_map(sponsored_in);
    }
    texts.into_iter().find_map(marker_in)
}

/// For a notification, which only has the message's `body`.
pub fn is_ad_notification(sender: &str, body: Option<&str>) -> bool {
    marker_in_notification(sender, body).is_some()
}

const SPONSORED_MARK: &str = "sponsored message";

// The bridge's sponsored message ends "Sponsored message - VIEW CHANNEL" (or another button), under "Ad: <title>".
static SPONSORED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?im)^\W*sponsored\s+message\b").expect("valid regex"));

/// "sponsored message" when `text` is the Telegram bridge's copy of a Telegram sponsored message, or `None`.
pub fn sponsored_in(text: &str) -> Option<String> {
    SPONSORED.is_match(text).then(|| SPONSORED_MARK.to_owned())
}

/// Whether `text` carries an ad marking.
pub fn is_ad_text(text: &str) -> bool {
    marker_in(text).is_some()
}

/// The ad marking in `text`, as written in the lists above, or `None`.
pub fn marker_in(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    if contains_erid(&lower) {
        return Some("erid".to_owned());
    }
    for m in HASHTAG.find_iter(&lower) {
        let tag = m.as_str();
        if let Some(ad) =
            AD_TAGS.iter().find(|ad| tag == **ad || (ad.chars().count() >= MIN_STEM_LENGTH && tag.starts_with(**ad)))
        {
            return Some((*ad).to_owned());
        }
    }
    if let Some((phrase, _)) = PHRASES.iter().find(|(_, regex)| has_whole(&lower, regex, true)) {
        return Some((*phrase).to_owned());
    }
    if has_word(&lower, LEGAL_AD_WORD)
        && let Some(id) = LEGAL_IDS.iter().find(|id| has_word(&lower, id))
    {
        return Some(format!("{LEGAL_AD_WORD} + {id}"));
    }
    None
}

/// Whether `regex` matches in `lower` with no letter, digit (or, with `underscore`, `_`) right before or after.
fn has_whole(lower: &str, regex: &Regex, underscore: bool) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || (underscore && c == '_');
    let mut from = 0;
    while let Some(m) = regex.find_at(lower, from) {
        let before = lower[..m.start()].chars().next_back();
        let after = lower[m.end()..].chars().next();
        if !before.is_some_and(is_word) && !after.is_some_and(is_word) {
            return true;
        }
        from = m.start() + lower[m.start()..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// Whether `word` is in `lower` on its own (no letter or digit right before or after).
fn has_word(lower: &str, word: &str) -> bool {
    let mut from = 0;
    while let Some(index) = lower[from..].find(word).map(|i| i + from) {
        let before = lower[..index].chars().next_back();
        let after = lower[index + word.len()..].chars().next();
        if !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric) {
            return true;
        }
        from = index + word.chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The "erid" pattern with the lookbehind `(?<![\p{L}\p{N}])`: not preceded by a letter or digit.
fn contains_erid(lower: &str) -> bool {
    let mut from = 0;
    while let Some(m) = ERID.find_at(lower, from) {
        let preceded = lower[..m.start()].chars().next_back().is_some_and(char::is_alphanumeric);
        if !preceded {
            return true;
        }
        // "erid" starts with a one-byte character, so this stays on a char boundary.
        from = m.start() + 1;
    }
    false
}

/// The texts of a message that are checked for ads.
pub fn texts(message: &MessageFacts) -> Vec<&str> {
    let (first, second) = match message.kind {
        MessageKind::Text | MessageKind::Notice | MessageKind::Emote | MessageKind::Gallery => {
            (Some(message.body.as_str()), message.formatted_body.as_deref())
        }
        MessageKind::Attachment => (message.caption.as_deref(), message.formatted_caption.as_deref()),
        MessageKind::Other => (None, None),
    };
    first.into_iter().chain(second).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::omnia::bridge_noise::{is_bridge_noise, is_bridge_noise_notification};
    use crate::omnia::event_facts::EventContent;

    const TELEGRAM_PERSON: &str = "@telegram_123456:example.com";
    const WHATSAPP_PERSON: &str = "@whatsapp_61400000000:example.com";

    #[test]
    fn posts_with_an_ad_hashtag_are_ads() {
        assert!(is_ad_text("Best VPN, 50% off! #ad"));
        assert!(is_ad_text("#Реклама\nКупите наш курс"));
        assert!(is_ad_text("New cards in stock #promotion"));
        assert!(is_ad_text("限时优惠 #广告"));
    }

    #[test]
    fn posts_with_an_erid_are_ads() {
        assert!(is_ad_text("Реклама. ООО «Ромашка», ИНН 7700000000. erid: 2VtzqvWgxEU"));
        assert!(is_ad_text("Erid=LjN8KbX2y"));
    }

    #[test]
    fn other_posts_are_not_ads() {
        assert!(!is_ad_text("Got new #adidas shoes"));
        assert!(!is_ad_text("Let's add this to the plan"));
        assert!(!is_ad_text("The ad was annoying"));
        assert!(!is_ad_text("Sherida: see you soon"));
    }

    #[test]
    fn phrases_and_the_law_s_markings_are_ads() {
        assert_eq!(marker_in("Отличный курс!\nНа правах  рекламы"), Some("на правах рекламы".to_owned()));
        assert_eq!(marker_in("This post is sponsored by Acme"), Some("this post is sponsored".to_owned()));
        assert_eq!(
            marker_in("Курс со скидкой. Реклама. ООО «Ромашка», ИНН 7700000000"),
            Some("реклама + инн".to_owned())
        );
        assert_eq!(marker_in("Реклама: ОГРНИП 304500116000157"), Some("реклама + огрнип".to_owned()));
        assert_eq!(marker_in("Selling #Advert space"), Some("#advert".to_owned()));
    }

    #[test]
    fn a_channel_s_own_footer_and_words_inside_others_are_not_ads() {
        // The channel's "Реклама: @manager" footer: no tax id.
        assert!(!is_ad_text("Новости дня\n\nРеклама: @manager"));
        // "рекламах" isn't the word "реклама"; "иннокентий" isn't "инн".
        assert!(!is_ad_text("О рекламах и иннокентий"));
        assert!(!is_ad_text("unsponsored post"));
        assert!(!is_ad_text("sponsored posts"));
    }

    #[test]
    fn an_erid_inside_a_word_is_not_an_ad_but_a_later_one_is() {
        assert!(!is_ad_text("xerid: 2VtzqvWgxEU"));
        assert!(is_ad_text("xerid erid123456"));
    }

    #[test]
    fn only_telegram_messages_are_checked() {
        let sale = MessageFacts::text("Sale today #ad");
        assert!(is_ad(TELEGRAM_PERSON, &sale));
        assert!(!is_ad(WHATSAPP_PERSON, &sale));
        let content = EventContent::Message(sale);
        assert!(is_bridge_noise(TELEGRAM_PERSON, &content, None));
        assert!(is_bridge_noise_notification(TELEGRAM_PERSON, Some("Sale today #ad"), None));
        assert!(!is_bridge_noise_notification(WHATSAPP_PERSON, Some("Sale today #ad"), None));
    }

    #[test]
    fn the_bridge_bot_s_copies_of_telegram_s_sponsored_messages_are_ads() {
        let bot = "@telegrambot:example.com";
        let sponsored = "Ad: 安易加密娱乐官方频道\n\n> 宋100U，U存U提\n\nSponsored message - VIEW CHANNEL";
        assert_eq!(marker_in_message(bot, &MessageFacts::text(sponsored)), Some("sponsored message".to_owned()));
        assert!(is_ad_notification(bot, Some(sponsored)));
        // The bot's own notices, and a person merely saying it, aren't.
        assert!(!is_ad(bot, &MessageFacts::text("Successfully logged in as @me")));
        assert!(!is_ad(bot, &MessageFacts::text("That was a sponsored message, wasn't it?")));
        assert!(!is_ad("@whatsappbot:example.com", &MessageFacts::text(sponsored)));
        // Nor is a ghost's own post saying so: those go by the usual markings.
        assert!(!is_ad(TELEGRAM_PERSON, &MessageFacts::text(sponsored)));
    }

    #[test]
    fn an_attachments_caption_is_checked_not_its_body() {
        let mut photo = MessageFacts::text("photo.jpg");
        photo.kind = MessageKind::Attachment;
        assert!(!is_ad(TELEGRAM_PERSON, &photo));
        photo.caption = Some("Big sale #sponsored".to_owned());
        assert!(is_ad(TELEGRAM_PERSON, &photo));
    }
}
