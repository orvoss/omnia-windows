//! The VS Code colour themes imported on this computer, like omnia-android's `OmniaThemeLibrary`: one JSON file each
//! in `themes/` in the data folder, named after a hash of the theme's name (importing one with the same name replaces
//! it). The UI reads and makes them (ui/src/lib/vscode-theme.ts: `{"name", "type", "colors", "tokens", "tokenColors"}`).
//! The list of imported themes syncs in account data `themes` (`crate::omnia::theme_list`) without the full
//! `tokenColors`; these files keep them for the code highlighter. Themes imported here before that are added to the
//! account's list once ([`move_to_account`]).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use matrix_sdk::Client;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::omnia_data::{OmniaData, SettingsChange};
use crate::events::Sink;

fn dir() -> PathBuf {
    super::store::data_dir().join("themes")
}

fn file_name(name: &str) -> String {
    let digest = Sha256::digest(name.as_bytes());
    digest.iter().take(12).map(|b| format!("{b:02x}")).collect::<String>() + ".json"
}

fn name_of(theme: &Value) -> Option<&str> {
    theme.get("name")?.as_str().map(str::trim).filter(|n| !n.is_empty())
}

/// Every theme in `dir`, by name (case aside); unreadable files are skipped.
pub fn list_in(dir: &Path) -> Vec<Value> {
    let mut themes: Vec<Value> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| serde_json::from_slice::<Value>(&std::fs::read(e.path()).ok()?).ok())
        .filter(|t| name_of(t).is_some())
        .collect();
    themes.sort_by_key(|t| name_of(t).unwrap_or_default().to_lowercase());
    themes
}

/// Saves `theme` in `dir`, replacing one with the same name.
pub fn add_in(dir: &Path, theme: &Value) -> Result<()> {
    let Some(name) = name_of(theme) else { bail!("A theme needs a name") };
    std::fs::create_dir_all(dir).context("Couldn't make the themes folder")?;
    std::fs::write(dir.join(file_name(name)), theme.to_string()).context("Couldn't save the theme")
}

/// Removes the theme named `name` from `dir` (nothing if there's none).
pub fn remove_in(dir: &Path, name: &str) -> Result<()> {
    match std::fs::remove_file(dir.join(file_name(name.trim()))) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e).context("Couldn't remove the theme"),
        _ => Ok(()),
    }
}

/// The themes imported on this computer.
pub fn list() -> Vec<Value> {
    list_in(&dir())
}

pub fn add(themes: &[Value]) -> Result<()> {
    themes.iter().try_for_each(|t| add_in(&dir(), t))
}

pub fn remove(name: &str) -> Result<()> {
    remove_in(&dir(), name)
}

/// Marks that this computer's themes were added to the account's list, so it happens once (a later removal on
/// another device isn't undone).
fn moved_marker(dir: &Path) -> PathBuf {
    dir.join("synced")
}

/// Adds the themes imported on this computer to the account's list, once the list has been read from the server.
/// Returns whether there's nothing left to do.
pub async fn move_to_account(client: &Client, sink: &Sink, data: &OmniaData) -> Result<bool> {
    let dir = dir();
    if moved_marker(&dir).exists() {
        return Ok(true);
    }
    if !data.themes.is_loaded() {
        return Ok(false);
    }
    let themes = list_in(&dir);
    if !themes.is_empty() {
        data.apply(client, sink, SettingsChange::AddThemes { themes }).await?;
    }
    std::fs::create_dir_all(&dir).context("Couldn't make the themes folder")?;
    std::fs::write(moved_marker(&dir), "").context("Couldn't mark the themes as synced")?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn themes_are_kept_by_name() {
        let dir = std::env::temp_dir().join(format!("omnia-themes-{}", uuid::Uuid::new_v4()));
        assert!(list_in(&dir).is_empty());
        add_in(&dir, &json!({"name": "zeta", "type": "dark", "colors": {}})).unwrap();
        add_in(&dir, &json!({"name": "Alpha", "type": "light", "colors": {}})).unwrap();
        // The same name again replaces it.
        add_in(&dir, &json!({"name": "zeta", "type": "light", "colors": {}, "tokenColors": []})).unwrap();
        assert!(add_in(&dir, &json!({"name": " "})).is_err());
        std::fs::write(dir.join("broken.json"), "not json").unwrap();
        let themes = list_in(&dir);
        assert_eq!(themes.iter().map(|t| name_of(t).unwrap()).collect::<Vec<_>>(), ["Alpha", "zeta"]);
        assert_eq!(themes[1]["type"], "light");
        remove_in(&dir, "zeta").unwrap();
        remove_in(&dir, "never there").unwrap();
        assert_eq!(list_in(&dir).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
