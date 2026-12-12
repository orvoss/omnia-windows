//! Port of omnia-android's `OmniaAppearanceSync`: the colours and chat style, synced between the account's devices.
//!
//! Stored in account data `appearance` as `{"accent": "#AARRGGBB", "my_bubble", "other_bubble", "dark_background",
//! "light_background", "show_message_times": false, "theme": {...}, "mode": "dark", "changed_at": <ms>}`. A missing or invalid colour
//! is omnia's default. `theme` is the selected VS Code colour theme in ACCOUNT_DATA.md's reduced form, made by the UI
//! (ui/src/lib/vscode-theme.ts); the core only keeps its shape ([`read_theme`]). This is the one type with a conflict
//! rule: the newest `changed_at` wins ([`decide`]).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Value, json};

use super::account_data::{AccountDataType, boolean, long, object, overlay, text};

/// omnia's purple, the colour of its icon (a chat bubble of your own and the accent start as this family).
pub const ICON_PURPLE: Color = Color(0xFF7B_5CF5);
/// The default accent in a light theme (Compound's purple 900).
pub const DEFAULT_LIGHT_ACCENT: Color = Color(0xFF7A_47F1);
/// The default accent in a dark theme (Compound's purple 900).
pub const DEFAULT_DARK_ACCENT: Color = Color(0xFF91_71F9);
/// The default background in dark mode: a near-black with a slight violet tint (omnia-android's `OmniaDark.canvas`).
pub const DEFAULT_DARK_BACKGROUND: Color = Color(0xFF0B_0B10);
/// The default background in light mode.
pub const DEFAULT_LIGHT_BACKGROUND: Color = Color(0xFFFF_FFFF);

/// An ARGB colour, as `0xAARRGGBB`. Reaches the UI as `"#AARRGGBB"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    /// `#AARRGGBB`, uppercase.
    pub fn to_hex(self) -> String {
        format!("#{:08X}", self.0)
    }

    /// Reads `#AARRGGBB` (the `#` is optional, either case); anything else is `None`.
    pub fn from_hex(text: &str) -> Option<Color> {
        let digits = text.strip_prefix('#').unwrap_or(text);
        if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(digits, 16).ok().map(Color)
    }
}

impl Serialize for Color {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Color::from_hex(&text).ok_or_else(|| serde::de::Error::custom(format!("not an #AARRGGBB colour: {text}")))
    }
}

/// The owner's colours (`None` is omnia's default) and chat style, and when they last changed (ms).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Appearance {
    pub accent: Option<Color>,
    pub my_bubble: Option<Color>,
    pub other_bubble: Option<Color>,
    pub dark_background: Option<Color>,
    pub light_background: Option<Color>,
    pub show_message_times: bool,
    /// The selected VS Code colour theme (`{"name", "type", "colors", "tokens"}`), `None` for omnia's own colours.
    pub theme: Option<Value>,
    /// Light or dark, the same on every device: `"system"`, `"light"` or `"dark"`; `None` while no device has picked
    /// one (each keeps its own).
    pub mode: Option<String>,
    pub changed_at: i64,
}

/// A synced `mode` if it's one clients know.
pub fn read_mode(value: Option<&Value>) -> Option<String> {
    let mode = value?.as_str()?;
    ["system", "light", "dark"].contains(&mode).then(|| mode.to_string())
}

/// A synced theme as clients read it: an object with a name, its `type` if a string, its `colors` and `tokens` (string
/// values only), and its `dark` half (its own `colors` and `tokens`) if it has one. `None` if it has no name. Anything
/// else in it is dropped.
pub fn read_theme(value: Option<&Value>) -> Option<Value> {
    let theme = value?.as_object()?;
    let name = theme.get("name")?.as_str()?.trim();
    if name.is_empty() {
        return None;
    }
    let mut out = serde_json::Map::new();
    out.insert("name".into(), json!(name));
    if let Some(kind) = theme.get("type").and_then(Value::as_str) {
        out.insert("type".into(), json!(kind));
    }
    out.extend(read_half(theme));
    if let Some(dark) = theme.get("dark").and_then(Value::as_object) {
        out.insert("dark".into(), Value::Object(read_half(dark)));
    }
    Some(Value::Object(out))
}

/// One mode's `colors` (always there) and `tokens` (if any), string values only.
fn read_half(theme: &serde_json::Map<String, Value>) -> serde_json::Map<String, Value> {
    let strings = |key: &str| -> Option<Value> {
        let map: serde_json::Map<String, Value> = theme
            .get(key)?
            .as_object()?
            .iter()
            .filter(|(_, v)| v.is_string())
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        (!map.is_empty()).then_some(Value::Object(map))
    };
    let mut out = serde_json::Map::new();
    out.insert("colors".into(), strings("colors").unwrap_or_else(|| json!({})));
    if let Some(tokens) = strings("tokens") {
        out.insert("tokens".into(), tokens);
    }
    out
}

impl AccountDataType for Appearance {
    const EVENT_SUFFIX: &'static str = "appearance";

    fn parse(content: &Value) -> Self {
        let color = |key| text(content.get(key)).and_then(|t| Color::from_hex(&t));
        Appearance {
            accent: color("accent"),
            my_bubble: color("my_bubble"),
            other_bubble: color("other_bubble"),
            dark_background: color("dark_background"),
            light_background: color("light_background"),
            show_message_times: boolean(content.get("show_message_times")).unwrap_or(false),
            theme: read_theme(content.get("theme")),
            mode: read_mode(content.get("mode")),
            changed_at: long(content.get("changed_at")).unwrap_or(0),
        }
    }

    fn write(&self, previous: &Value) -> Value {
        let color = |c: Option<Color>| c.map(|c| json!(c.to_hex()));
        overlay(
            object(previous),
            [
                ("accent", color(self.accent)),
                ("my_bubble", color(self.my_bubble)),
                ("other_bubble", color(self.other_bubble)),
                ("dark_background", color(self.dark_background)),
                ("light_background", color(self.light_background)),
                ("show_message_times", Some(json!(self.show_message_times))),
                ("theme", read_theme(self.theme.as_ref())),
                ("mode", self.mode.as_deref().and_then(|m| read_mode(Some(&json!(m)))).map(|m| json!(m))),
                ("changed_at", Some(json!(self.changed_at))),
            ],
        )
    }
}

/// What a refresh does with this device's appearance and the account's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sync {
    /// The account's copy is newer: take it (with its `changed_at`).
    Adopt,
    /// This device's copy is newer: write it.
    Upload,
    /// They agree on when it changed.
    Nothing,
}

/// The newest `changed_at` wins. `remote` is the account's copy, `None` if there is none (which counts as `changed_at`
/// 0), and `local_changed_at` is when this device last changed its own.
pub fn decide(local_changed_at: i64, remote: Option<&Appearance>) -> Sync {
    let remote_changed_at = remote.map_or(0, |r| r.changed_at);
    if remote.is_some_and(|r| r.changed_at > local_changed_at) {
        Sync::Adopt
    } else if local_changed_at > remote_changed_at {
        Sync::Upload
    } else {
        Sync::Nothing
    }
}

/// This computer's own copy (the phone keeps one too, in its preferences), in the account data's format, so the
/// colours show before signing in and while the server can't be reached. `None` when there's none or it can't be read.
pub fn read_local(text: &str) -> Option<Appearance> {
    serde_json::from_str::<Value>(text).ok().filter(Value::is_object).map(|v| Appearance::parse(&v))
}

/// This computer's copy as written to its file.
pub fn write_local(appearance: &Appearance) -> String {
    appearance.write(&Value::Null).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_through_account_data() {
        let settings = Appearance {
            accent: Some(Color(0xFF7B5CF5)),
            my_bubble: Some(Color(0x80123456)),
            dark_background: Some(Color(0xFF000000)),
            show_message_times: true,
            changed_at: 42,
            ..Appearance::default()
        };
        let content = settings.write(&Value::Null);
        assert_eq!(content["accent"], json!("#FF7B5CF5"));
        assert_eq!(Appearance::parse(&content), settings);
    }

    #[test]
    fn bad_content_reads_as_defaults() {
        assert_eq!(Appearance::parse(&json!("not json")), Appearance::default());
        assert_eq!(Appearance::parse(&json!({"accent": "purple"})), Appearance::default());
    }

    #[test]
    fn colours_are_eight_hex_digits_written_in_uppercase() {
        assert_eq!(Color::from_hex("#ff7b5cf5"), Some(Color(0xFF7B5CF5)));
        assert_eq!(Color::from_hex("FF7B5CF5"), Some(Color(0xFF7B5CF5)));
        assert_eq!(Color::from_hex("#7B5CF5"), None);
        assert_eq!(Color::from_hex("#FF7B5CF5A"), None);
        assert_eq!(Color::from_hex("#FF7B5CG5"), None);
        assert_eq!(Color::from_hex("#+F7B5CF5"), None);
        let written = Appearance { accent: Some(Color(0xFF7B5CF5)), ..Appearance::default() }.write(&Value::Null);
        assert_eq!(written["accent"], json!("#FF7B5CF5"));
        assert_eq!(Color(0x0000000A).to_hex(), "#0000000A");
    }

    #[test]
    fn missing_keys_read_as_defaults_and_only_set_colours_are_written() {
        let parsed = Appearance::parse(&json!({}));
        assert!(!parsed.show_message_times);
        assert_eq!(parsed.changed_at, 0);
        assert_eq!(Appearance::default().write(&Value::Null), json!({"show_message_times": false, "changed_at": 0}));
    }

    #[test]
    fn a_malformed_value_reads_as_missing() {
        let parsed = Appearance::parse(&json!({"accent": 5, "my_bubble": null, "other_bubble": ["#FF000000"], "changed_at": "x",
            "show_message_times": 1, "dark_background": "#FF000000"}));
        assert_eq!(parsed, Appearance { dark_background: Some(Color(0xFF000000)), ..Appearance::default() });
    }

    #[test]
    fn writing_keeps_unknown_keys_and_removes_cleared_colours() {
        let previous = json!({"accent": "#FF000000", "future": 1, "my_bubble": "#FF111111"});
        let mut settings = Appearance::parse(&previous);
        settings.accent = None;
        assert_eq!(
            settings.write(&previous),
            json!({"my_bubble": "#FF111111", "future": 1, "show_message_times": false, "changed_at": 0})
        );
    }

    #[test]
    fn the_theme_syncs_in_its_reduced_form() {
        let theme = json!({"name": "Dracula", "type": "dark", "colors": {"editor.background": "#282A36", "bad": 5},
            "tokens": {"keyword": "#FF79C6"}, "tokenColors": [{"scope": "comment"}]});
        let settings = Appearance::parse(&json!({"theme": theme, "changed_at": 3}));
        let synced = json!({"name": "Dracula", "type": "dark", "colors": {"editor.background": "#282A36"},
            "tokens": {"keyword": "#FF79C6"}});
        assert_eq!(settings.theme, Some(synced.clone()));
        assert_eq!(settings.write(&Value::Null)["theme"], synced);
        // From the UI too, which may send a theme with its full rules.
        let from_ui: Appearance = serde_json::from_value(json!({"theme": theme})).unwrap();
        assert_eq!(from_ui.write(&Value::Null)["theme"], synced);
        // None removes it; one without a name is no theme.
        let cleared = Appearance::default().write(&json!({"theme": synced, "future": 1}));
        assert_eq!(cleared, json!({"future": 1, "show_message_times": false, "changed_at": 0}));
        assert_eq!(Appearance::parse(&json!({"theme": {"name": " "}})).theme, None);
        // A theme with a dark half keeps it.
        let theme = json!({"name": "Grove", "type": "light", "colors": {"editor.background": "#FFFFFF"},
            "dark": {"name": "x", "colors": {"editor.background": "#000000", "n": 1}, "tokens": {"keyword": "#FF0000"}}});
        assert_eq!(read_theme(Some(&theme)), Some(json!({"name": "Grove", "type": "light", "colors": {"editor.background": "#FFFFFF"},
            "dark": {"colors": {"editor.background": "#000000"}, "tokens": {"keyword": "#FF0000"}}})));
        assert_eq!(Appearance::parse(&json!({"theme": "Dracula"})).theme, None);
    }

    #[test]
    fn the_newest_change_wins() {
        let remote = |changed_at| Appearance { changed_at, ..Appearance::default() };
        assert_eq!(decide(5, Some(&remote(9))), Sync::Adopt);
        assert_eq!(decide(9, Some(&remote(5))), Sync::Upload);
        assert_eq!(decide(5, Some(&remote(5))), Sync::Nothing);
        // No copy on the account yet: upload whatever has been changed here, nothing if nothing has.
        assert_eq!(decide(5, None), Sync::Upload);
        assert_eq!(decide(0, None), Sync::Nothing);
        assert_eq!(decide(0, Some(&remote(0))), Sync::Nothing);
    }

    #[test]
    fn the_local_copy_round_trips_and_bad_files_read_as_none() {
        let settings = Appearance { other_bubble: Some(Color(0xFF262628)), changed_at: 7, ..Appearance::default() };
        assert_eq!(read_local(&write_local(&settings)), Some(settings));
        assert_eq!(read_local("not json"), None);
        assert_eq!(read_local("[1]"), None);
    }

    #[test]
    fn colours_reach_the_ui_as_hex_text() {
        let settings = Appearance { accent: Some(Color(0xFF7B5CF5)), ..Appearance::default() };
        let ui = serde_json::to_value(&settings).unwrap();
        assert_eq!(ui["accent"], json!("#FF7B5CF5"));
        assert_eq!(ui["showMessageTimes"], json!(false));
        let back: Appearance = serde_json::from_value(json!({"accent": "#FF7B5CF5", "myBubble": null})).unwrap();
        assert_eq!(back, settings);
    }

    #[test]
    fn light_or_dark_syncs_and_an_unknown_mode_reads_as_none() {
        let settings = Appearance::parse(&json!({"mode": "dark", "changed_at": 1}));
        assert_eq!(settings.mode.as_deref(), Some("dark"));
        assert_eq!(settings.write(&Value::Null)["mode"], json!("dark"));
        assert_eq!(Appearance::parse(&json!({"mode": "sepia"})).mode, None);
        assert!(Appearance::default().write(&json!({"mode": "light"})).get("mode").is_none());
    }
}
