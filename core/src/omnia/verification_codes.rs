//! Finds the one-time code in a verification message ("Your Google verification code is 123456", Telegram's
//! "Login code: 12345"), so such chats can go to the Codes view instead of the inbox, their rows can offer the code
//! and their toasts "Copy 123456". Port of omnia-android's `OmniaVerificationCodes.codeIn`.
//!
//! A message counts when it says it's a code (one of the keywords) and has a 4-8 digit number (or two groups of 3 or
//! 4, "123 456", "123-456"); promotions ("promo code", "% off") and postcodes don't.
//!
//! The phone's patterns use look-behind and look-ahead, which the `regex` crate doesn't have, so the word edges and the
//! number's surroundings are checked by hand here, with the same results.

use std::sync::LazyLock;

use regex::Regex;

/// The longest message looked at.
const MAX_LENGTH: usize = 600;

/// The keywords, as a start; [`keyword_in`] checks that each is a whole word (the phone's `(?<![\p{L}\p{N}])...(?![\p{L}\p{N}])`).
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:codes?|otp|passcode|one[- ]?time|verif\p{L}*|2fa|two[- ]factor|pin|authenticat\p{L}*|c[oó]digo|kode|kod|код\p{L}*|mã)",
    )
    .unwrap()
});

/// Keywords in scripts without word edges, matched anywhere.
static KEYWORD_CJK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"验证码|認証|인증").unwrap());

static NOT_A_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?-u:\b)(?:promo|promotion|discount|coupon|voucher|post ?code|zip ?code|area code|postal)(?-u:\b)|[0-9](?-u:\s)?%(?-u:\s)?off(?-u:\b)")
        .unwrap()
});

/// The code in `text` (digits only: "123456" for "123-456" or "G-123456"), or `None` when it isn't a verification
/// message.
pub fn code_in(text: &str) -> Option<String> {
    if text.len() > MAX_LENGTH && text.chars().count() > MAX_LENGTH {
        return None;
    }
    // Most messages have no run of three digits: skip the rest for them, as the chat list asks for every chat.
    if !has_digit_run(text.as_bytes()) {
        return None;
    }
    let keyword_end = keyword_in(text)?;
    if NOT_A_CODE.is_match(text) {
        return None;
    }
    let candidates = candidates(text);
    // The number after the keyword ("code: 1234"), else the nearest one before it ("1234 is your code").
    let chosen = candidates.iter().find(|c| c.start >= keyword_end).or(candidates.last())?;
    Some(chosen.digits.clone())
}

/// A sender that is an SMS short code.
static SHORT_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9]{3,6}$").unwrap());

/// Someone writing about a code themselves.
static PERSONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\bmy\s+(?:\w+\s+){0,3}(?:code|pin|otp|password|passcode)\b|\b(?:can|could) you (?:send|give|tell)\b|\bdid you get\b|\bsend me\b",
    )
    .unwrap()
});

/// Wording people don't use for a door's or a parcel locker's code. omnia-android has the same patterns.
static ONE_TIME_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"(?i)\b(?:verification|account security|log[- ]?in|sign[- ]?in|authentication|one[- ]?time|single[- ]use|2fa|two[- ]factor)",
        r"\s+(?:code|pin|password|passcode)\b|\botp\b|",
        r"\b(?:not|don['’]?t|never)\s+(?:share|give|disclose|forward)\b|\b(?:expires?|valid)\s+(?:in|for|until)\b|",
        r"\bto verify (?:your|this|it)\b|\bverify your\b|\bG-[0-9]{4,8}\b|[0-9]\s+is your\b|",
        r"c[oó]digo de (?:verificaci|seguridad|acceso)|код подтверждения|验证码|認証|인증",
    ))
    .unwrap()
});

/// Whether `text`, a verification message ([`code_in`]) in the one-to-one chat named `chat_name`, comes from a business
/// or a service and not from a person: the sender is a short code ("22395"), the message names the sender ("Your Uber
/// code" from Uber), or it's worded like a one-time code. A best guess: a person's "the door code is 4821" isn't one.
pub fn is_automated(chat_name: &str, text: &str) -> bool {
    let name = chat_name.trim();
    if SHORT_CODE.is_match(name) {
        return true;
    }
    if PERSONAL.is_match(text) {
        return false;
    }
    let names_sender = name.chars().any(char::is_alphabetic) && text.to_lowercase().contains(&format!("your {} ", name.to_lowercase()));
    names_sender || ONE_TIME_CODE.is_match(text)
}

fn has_digit_run(bytes: &[u8]) -> bool {
    bytes.windows(3).any(|w| w.iter().all(u8::is_ascii_digit))
}

/// Where the first keyword ends (the earliest start wins, as in one combined pattern), if there is one.
fn keyword_in(text: &str) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    let mut at = 0;
    while let Some(found) = KEYWORD.find_at(text, at) {
        let before = text[..found.start()].chars().next_back();
        let after = text[found.end()..].chars().next();
        if !before.is_some_and(is_letter_or_number) && !after.is_some_and(is_letter_or_number) {
            best = Some((found.start(), found.end()));
            break;
        }
        // Tried again from the next character (a failed match must not hide one that starts inside it).
        at = found.start() + text[found.start()..].chars().next().map_or(1, char::len_utf8);
    }
    if let Some(found) = KEYWORD_CJK.find(text)
        && best.is_none_or(|(start, _)| found.start() < start)
    {
        best = Some((found.start(), found.end()));
    }
    best.map(|(_, end)| end)
}

fn is_letter_or_number(c: char) -> bool {
    c.is_alphanumeric()
}

struct Candidate {
    start: usize,
    digits: String,
}

/// The numbers in `text` that could be a code, in order: not part of a longer number, a phone number, an amount, a
/// time, a date or a link's path. The phone's pattern is
/// `(?<![\w$€£¥+#/.,:-])(?<!\d[- ])(?:[A-Z]-)?(\d{3,4}[- ]\d{3,4}|\d{4,8})(?![\w%/@]|[.,:-]\d|[- ]\d)`.
fn candidates(text: &str) -> Vec<Candidate> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        if !text.is_char_boundary(at) {
            at += 1;
            continue;
        }
        match candidate_at(text, at) {
            Some((end, digits)) => {
                out.push(Candidate { start: at, digits });
                at = end;
            }
            None => at += 1,
        }
    }
    out
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// The match starting at `start`: where it ends and its digits.
fn candidate_at(text: &str, start: usize) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    // Look-behinds, from the start of the whole match.
    if let Some(prev) = text[..start].chars().next_back() {
        if (prev.is_ascii() && is_word_byte(prev as u8)) || "$€£¥+#/.,:-".contains(prev) {
            return None;
        }
        let mut back = text[..start].chars().rev();
        let (last, before_last) = (back.next(), back.next());
        if matches!(last, Some('-' | ' ')) && before_last.is_some_and(|c| c.is_ascii_digit()) {
            return None;
        }
    }
    // With the optional "G-" first, then without it.
    let with_letter = bytes.get(start).is_some_and(u8::is_ascii_uppercase) && bytes.get(start + 1) == Some(&b'-');
    if with_letter
        && let Some(found) = number_at(text, start + 2)
    {
        return Some(found);
    }
    number_at(text, start)
}

/// `(\d{3,4}[- ]\d{3,4}|\d{4,8})` at `at` and the look-ahead after it, longest first like a greedy match.
fn number_at(text: &str, at: usize) -> Option<(usize, String)> {
    let bytes = text.as_bytes();
    let digits_from = |from: usize| bytes[from.min(bytes.len())..].iter().take_while(|b| b.is_ascii_digit()).count();
    let first = digits_from(at);
    // Two groups.
    for a in (3..=4usize.min(first)).rev() {
        let sep = at + a;
        if !matches!(bytes.get(sep), Some(b'-' | b' ')) {
            continue;
        }
        let second = digits_from(sep + 1);
        for b in (3..=4usize.min(second)).rev() {
            let end = sep + 1 + b;
            if may_end_at(text, end) {
                let digits = format!("{}{}", &text[at..at + a], &text[sep + 1..end]);
                return Some((end, digits));
            }
        }
    }
    // One group.
    for n in (4..=8usize.min(first)).rev() {
        let end = at + n;
        if may_end_at(text, end) {
            return Some((end, text[at..end].to_owned()));
        }
    }
    None
}

/// The look-ahead `(?![\w%/@]|[.,:-]\d|[- ]\d)`: the number doesn't run into more of a word, an amount, a path, an
/// address, a decimal, a time or a date, or another group of digits.
fn may_end_at(text: &str, end: usize) -> bool {
    let bytes = text.as_bytes();
    match bytes.get(end) {
        None => true,
        Some(&next) => {
            if is_word_byte(next) || matches!(next, b'%' | b'/' | b'@') {
                return false;
            }
            let followed_by_digit = bytes.get(end + 1).is_some_and(u8::is_ascii_digit);
            !(matches!(next, b'.' | b',' | b':' | b'-' | b' ') && followed_by_digit)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_in_verification_messages() {
        assert_eq!(code_in("G-482913 is your Google verification code.").as_deref(), Some("482913"));
        assert_eq!(code_in("Your WhatsApp code: 123-456\n\nDon't share this code with others").as_deref(), Some("123456"));
        assert_eq!(
            code_in("Login code: 52814. Do not give this code to anyone, even if they say they are from Telegram!").as_deref(),
            Some("52814")
        );
        assert_eq!(code_in("Your Microsoft account security code is 1234").as_deref(), Some("1234"));
        assert_eq!(code_in("Use 739 201 to verify your account").as_deref(), Some("739201"));
        assert_eq!(code_in("CommBank: Your NetBank code is 48291736. Never share it.").as_deref(), Some("48291736"));
        assert_eq!(code_in("Your OTP for login is 9921, valid for 10 minutes").as_deref(), Some("9921"));
        assert_eq!(code_in("Ваш код подтверждения: 4821").as_deref(), Some("4821"));
        assert_eq!(code_in("Tu código de verificación es 553201").as_deref(), Some("553201"));
        assert_eq!(code_in("Google: Andy: 4821 is your one-time passcode").as_deref(), Some("4821"));
    }

    #[test]
    fn ignores_messages_that_arent_verification_codes() {
        assert_eq!(code_in("See you at 1430 tomorrow"), None);
        assert_eq!(code_in("Your order 123456 has shipped"), None);
        assert_eq!(code_in("Use promo code SAVE20 for 20% off orders over 1000"), None);
        assert_eq!(code_in("My postcode is 3000"), None);
        assert_eq!(code_in("Call me on 0412 345 678, the code is on the door"), None);
        assert_eq!(code_in("The code costs $1500 to fix"), None);
        assert_eq!(code_in("Your code will run at 10:30 on 12.11.2026"), None);
        assert_eq!(code_in("I wrote some code today"), None);
        assert_eq!(code_in(""), None);
    }

    #[test]
    fn tells_a_business_from_a_person() {
        assert!(is_automated("22395", "Your code is 4821"));
        assert!(is_automated("Uber", "Your Uber code is 4821"));
        assert!(is_automated("Google", "G-482913 is your Google verification code."));
        assert!(is_automated("Telegram", "Login code: 52814. Do not give this code to anyone"));
        assert!(is_automated("CommBank", "Your NetBank code is 48291736. Never share it."));
        assert!(is_automated("+61 400 000 000", "Use 739 201 to verify your account"));
        assert!(is_automated("Банк", "Ваш код подтверждения: 4821"));
        assert!(!is_automated("Alice", "The door code is 4821"));
        assert!(!is_automated("Alice", "Your locker pin is 4821"));
        assert!(!is_automated("Alice", "my verification code is 482913"));
        assert!(!is_automated("Alice", "Can you send me the login code? It ends in 4821"));
        assert!(!is_automated("+61 400 000 000", "Gate code 4821"));
    }

    #[test]
    fn keywords_are_whole_words() {
        assert_eq!(code_in("The codex says 4821"), None);
        assert_eq!(code_in("He was pinned at 4821"), None);
        assert_eq!(code_in("Your CODE is 4821").as_deref(), Some("4821"));
        assert_eq!(code_in("验证码4821").as_deref(), Some("4821"));
    }

    #[test]
    fn very_long_messages_are_left_alone() {
        let long = format!("Your code is 123456 {}", "x ".repeat(400));
        assert_eq!(code_in(&long), None);
    }
}
