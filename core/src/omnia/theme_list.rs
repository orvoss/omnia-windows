//! The VS Code colour themes the user imported, on any device (account data `themes`, see omnia-server's
//! `docs/ACCOUNT_DATA.md`): `{"themes": [<theme>, ...]}`, each in the form of `appearance`'s `theme`
//! ([`super::appearance::read_theme`]). The UI reads and makes them (ui/src/lib/themes.ts); the selected one is still
//! `appearance`'s. The full theme files imported on this computer are kept apart (`crate::matrix::themes`).

use std::collections::HashMap;

use anyhow::{Result, bail};
use serde::Serialize;
use serde_json::{Map, Value, json};

use super::account_data::{AccountDataType, object, overlay};
use super::appearance::read_theme;

/// The themes that come with the apps, never in the list (ui/src/lib/vscode-theme.ts `BUILT_IN_NAMES`, omnia-android's
/// `OmniaBuiltInThemes`).
pub const BUILT_IN: [&str; 8] = ["T3 Code", "Material You", "T3 Chat", "Grove", "Ocean", "Ember", "Iris", "Dracula PyCharm"];

/// The most themes the list holds.
pub const MAX_THEMES: usize = 100;

/// The imported themes, in the stored order (the UI sorts them by name).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ThemeList {
    pub themes: Vec<Value>,
}

fn name_of(theme: &Value) -> &str {
    theme.get("name").and_then(Value::as_str).unwrap_or_default()
}

/// `theme` in the synced form, unless it isn't a theme or is a built-in one.
fn listable(theme: &Value) -> Option<Value> {
    read_theme(Some(theme)).filter(|t| !BUILT_IN.contains(&name_of(t)))
}

impl ThemeList {
    /// Adds `themes`, each replacing the one of its name where it is, the new ones at the end. Built-in and malformed
    /// ones are skipped. Fails, changing nothing, if the list would hold more than [`MAX_THEMES`].
    pub fn add(&mut self, themes: &[Value]) -> Result<()> {
        let mut next = self.themes.clone();
        for theme in themes.iter().filter_map(listable) {
            match next.iter_mut().find(|t| name_of(t) == name_of(&theme)) {
                Some(existing) => *existing = theme,
                None => next.push(theme),
            }
        }
        if next.len() > MAX_THEMES {
            bail!("omnia keeps at most {MAX_THEMES} imported themes. Remove some first.");
        }
        self.themes = next;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) {
        self.themes.retain(|t| name_of(t) != name.trim());
    }
}

impl AccountDataType for ThemeList {
    const EVENT_SUFFIX: &'static str = "themes";

    fn parse(content: &Value) -> Self {
        let mut themes: Vec<Value> = Vec::new();
        for theme in content.get("themes").and_then(Value::as_array).into_iter().flatten().filter_map(listable) {
            // The first of a name wins.
            if !themes.iter().any(|t| name_of(t) == name_of(&theme)) {
                themes.push(theme);
            }
        }
        ThemeList { themes }
    }

    fn write(&self, previous: &Value) -> Value {
        // Unknown keys of a theme are kept from the stored theme of the same name.
        let before: HashMap<String, Map<String, Value>> = previous
            .get("themes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|t| Some((t.get("name")?.as_str()?.trim().to_owned(), t.as_object()?.clone())))
            .collect();
        let entries = self.themes.iter().map(|theme| {
            let base = before.get(name_of(theme)).cloned().unwrap_or_default();
            let field = |key: &str| theme.get(key).cloned();
            overlay(
                base,
                [
                    ("name", Some(json!(name_of(theme)))),
                    ("type", field("type")),
                    ("colors", field("colors")),
                    ("tokens", field("tokens")),
                    ("dark", field("dark")),
                ],
            )
        });
        overlay(object(previous), [("themes", Some(Value::Array(entries.collect())))])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(name: &str, background: &str) -> Value {
        json!({"name": name, "type": "dark", "colors": {"editor.background": background}})
    }

    fn names(list: &ThemeList) -> Vec<&str> {
        list.themes.iter().map(name_of).collect()
    }

    #[test]
    fn reading_skips_bad_and_built_in_entries_and_later_duplicates() {
        let list = ThemeList::parse(&json!({"themes": [
            theme("Zeta", "#000001"), "not a theme", {"name": " "}, theme("Grove", "#000002"),
            theme("Material You", "#000003"), theme("Alpha", "#000004"), theme("Zeta", "#000005"),
        ]}));
        assert_eq!(names(&list), ["Zeta", "Alpha"]);
        assert_eq!(list.themes[0]["colors"]["editor.background"], "#000001");
        assert!(ThemeList::parse(&json!({"themes": 3})).themes.is_empty());
        assert!(ThemeList::parse(&json!("nonsense")).themes.is_empty());
    }

    #[test]
    fn adding_replaces_in_place_and_appends_new_ones() {
        let mut list = ThemeList::parse(&json!({"themes": [theme("B", "#000001"), theme("A", "#000002")]}));
        list.add(&[theme("A", "#00000A"), theme("C", "#00000C"), theme("Iris", "#000000"), json!({"x": 1})]).unwrap();
        assert_eq!(names(&list), ["B", "A", "C"]);
        assert_eq!(list.themes[1]["colors"]["editor.background"], "#00000A");
        list.remove(" A ");
        assert_eq!(names(&list), ["B", "C"]);
    }

    #[test]
    fn the_list_holds_at_most_a_hundred() {
        let mut list = ThemeList::default();
        let many: Vec<Value> = (0..MAX_THEMES).map(|i| theme(&format!("T{i}"), "#000000")).collect();
        list.add(&many).unwrap();
        // Replacing one is fine; one more isn't, and changes nothing.
        list.add(&[theme("T5", "#FFFFFF")]).unwrap();
        assert!(list.add(&[theme("New", "#000000"), theme("T6", "#FFFFFF")]).is_err());
        assert_eq!(list.themes.len(), MAX_THEMES);
        assert_eq!(list.themes[6]["colors"]["editor.background"], "#000000");
    }

    #[test]
    fn writing_keeps_unknown_keys_and_the_dark_half() {
        let previous = json!({"version": 9, "themes": [
            {"name": "A", "type": "dark", "colors": {}, "tokens": {"keyword": "#FF0000"}, "source": "phone"},
            {"name": "Gone", "colors": {}},
        ]});
        let mut list = ThemeList::parse(&previous);
        list.remove("Gone");
        list.add(&[json!({"name": "A", "type": "light", "colors": {"editor.background": "#FFFFFF"},
            "dark": {"colors": {"editor.background": "#000000"}}, "tokenColors": []})])
            .unwrap();
        let written = list.write(&previous);
        assert_eq!(written, json!({"version": 9, "themes": [
            {"name": "A", "type": "light", "colors": {"editor.background": "#FFFFFF"},
             "dark": {"colors": {"editor.background": "#000000"}}, "source": "phone"},
        ]}));
        assert_eq!(ThemeList::parse(&written), list);
    }
}
