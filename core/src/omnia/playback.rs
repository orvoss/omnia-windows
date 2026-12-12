//! How loud videos and audio play: account data `playback` as `{"volume": 0.8, "muted": false}`, so every omnia
//! client starts at the level last picked on any of them (omnia-server's `docs/ACCOUNT_DATA.md`).

use serde::Serialize;
use serde_json::{Value, json};

use super::account_data::{AccountDataType, boolean, object, overlay};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Playback {
    /// 0 to 1.
    pub volume: f64,
    pub muted: bool,
}

impl Default for Playback {
    fn default() -> Self {
        Playback { volume: 1.0, muted: false }
    }
}

impl Playback {
    /// Sets the level (kept within 0 to 1; anything not a number leaves it as it was) and whether it's muted.
    pub fn set(&mut self, volume: f64, muted: bool) {
        if volume.is_finite() {
            self.volume = volume.clamp(0.0, 1.0);
        }
        self.muted = muted;
    }
}

impl AccountDataType for Playback {
    const EVENT_SUFFIX: &'static str = "playback";

    fn parse(content: &Value) -> Self {
        let mut playback = Playback::default();
        let volume = content.get("volume").and_then(Value::as_f64).unwrap_or(playback.volume);
        playback.set(volume, boolean(content.get("muted")).unwrap_or(false));
        playback
    }

    fn write(&self, previous: &Value) -> Value {
        // Two decimals are plenty for a slider, and keep the event readable.
        let volume = (self.volume * 100.0).round() / 100.0;
        overlay(object(previous), [("volume", Some(json!(volume))), ("muted", Some(json!(self.muted)))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_malformed_reads_as_full_and_unmuted() {
        for content in [json!(null), json!(3), json!({}), json!({"volume": "loud", "muted": 1})] {
            assert_eq!(Playback::parse(&content), Playback::default(), "{content}");
        }
    }

    #[test]
    fn the_level_stays_within_zero_and_one() {
        assert_eq!(Playback::parse(&json!({"volume": 1.7})).volume, 1.0);
        assert_eq!(Playback::parse(&json!({"volume": -2})).volume, 0.0);
        assert_eq!(Playback::parse(&json!({"volume": 0.35, "muted": "true"})), Playback { volume: 0.35, muted: true });
    }

    #[test]
    fn writing_keeps_unknown_keys_and_rounds() {
        let mut playback = Playback::parse(&json!({"volume": 0.5, "future": [1]}));
        playback.set(0.333333, true);
        assert_eq!(playback.write(&json!({"volume": 0.5, "future": [1]})), json!({"volume": 0.33, "muted": true, "future": [1]}));
    }
}
