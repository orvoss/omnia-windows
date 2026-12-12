//! Where the session and the SDK's stores live.
//!
//! The session (access token and the store's passphrase) and the recovery key that last worked go to the system's
//! secret store: Windows Credential Manager, macOS Keychain, or the Secret Service on Linux. Where there's no secret
//! store (a Linux box without a keyring), they fall back to files readable only by the user. Everything else is under
//! the data directory: `%LOCALAPPDATA%\omnia` on Windows, `~/Library/Application Support/omnia` on macOS,
//! `~/.local/share/omnia` on Linux, or `$OMNIA_DATA_DIR`.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use tracing::warn;

const KEYRING_SERVICE: &str = "omnia";

#[derive(Clone, Serialize, Deserialize)]
pub struct StoredSession {
    pub user_id: String,
    pub device_id: String,
    pub access_token: String,
    /// Encrypts the SDK's SQLite stores.
    pub store_passphrase: String,
}

impl std::fmt::Debug for StoredSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoredSession").field("user_id", &self.user_id).field("device_id", &self.device_id).finish()
    }
}

pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OMNIA_DATA_DIR") {
        return PathBuf::from(dir);
    }
    dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("omnia")
}

/// The SDK's state, crypto and event cache stores.
pub fn sdk_store_dir() -> PathBuf {
    data_dir().join("store")
}

/// The OS secret store, unless `$OMNIA_DATA_DIR` is set (tests and second profiles keep to their directory).
fn use_keyring() -> bool {
    std::env::var_os("OMNIA_DATA_DIR").is_none()
}

/// A secret kept in the OS secret store under `account`, or in `file` (in the data directory) where there's none.
#[derive(Clone, Copy)]
struct Secret {
    account: &'static str,
    file: &'static str,
}

const SESSION: Secret = Secret { account: "session", file: "session.json" };
/// The recovery key that last worked, so a new sign-in on this computer verifies itself.
const RECOVERY_KEY: Secret = Secret { account: "recovery-key", file: "recovery-key" };
/// The Google AI Studio key for translating with Gemini (this computer's, like the phone's).
const GEMINI_KEY: Secret = Secret { account: "gemini-key", file: "gemini-key" };
/// A KLIPY app key for the GIF picker (used when the build didn't embed `OMNIA_KLIPY_KEY`, e.g. local macOS builds).
const KLIPY_KEY: Secret = Secret { account: "klipy-key", file: "klipy-key" };

impl Secret {
    fn fallback_file(self) -> PathBuf {
        data_dir().join(self.file)
    }

    fn entry(self) -> keyring::Result<keyring::Entry> {
        keyring::Entry::new(KEYRING_SERVICE, self.account)
    }

    async fn load(self) -> Result<Option<String>> {
        if use_keyring() {
            match tokio::task::spawn_blocking(move || self.entry()?.get_password()).await? {
                Ok(value) => return Ok(Some(value)),
                Err(keyring::Error::NoEntry) => {}
                Err(e) => warn!("Couldn't read the secret store ({e}); trying {}", self.file),
            }
        }
        match tokio::fs::read_to_string(self.fallback_file()).await {
            Ok(value) => Ok(Some(value)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("reading {}", self.file)),
        }
    }

    async fn save(self, value: String) -> Result<()> {
        if use_keyring() {
            let to_store = value.clone();
            match tokio::task::spawn_blocking(move || self.entry()?.set_password(&to_store)).await? {
                Ok(()) => {
                    // A stale fallback file from an earlier run would otherwise be read when the keyring is down.
                    let _ = tokio::fs::remove_file(self.fallback_file()).await;
                    return Ok(());
                }
                Err(e) => warn!("Couldn't use the secret store ({e}); saving {} as a private file", self.file),
            }
        }
        write_private(&self.fallback_file(), &value).await
    }

    async fn clear(self) {
        if use_keyring() {
            let _ = tokio::task::spawn_blocking(move || self.entry().and_then(|e| e.delete_credential())).await;
        }
        let _ = tokio::fs::remove_file(self.fallback_file()).await;
    }
}

pub async fn load() -> Result<Option<StoredSession>> {
    match SESSION.load().await? {
        Some(json) => Ok(Some(serde_json::from_str(&json).context("reading the saved session")?)),
        None => Ok(None),
    }
}

pub async fn save(session: &StoredSession) -> Result<()> {
    SESSION.save(serde_json::to_string(session)?).await
}

/// Forgets the session (not the recovery key, which a new sign-in on this computer uses).
pub async fn clear() {
    SESSION.clear().await;
}

pub async fn load_recovery_key() -> Option<String> {
    match RECOVERY_KEY.load().await {
        Ok(key) => key.map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()),
        Err(e) => {
            warn!("Couldn't read the saved recovery key: {e:#}");
            None
        }
    }
}

pub async fn save_recovery_key(key: &str) {
    if let Err(e) = RECOVERY_KEY.save(key.to_owned()).await {
        warn!("Couldn't remember the recovery key: {e:#}");
    }
}

pub async fn clear_recovery_key() {
    RECOVERY_KEY.clear().await;
}

pub async fn load_gemini_key() -> Option<String> {
    GEMINI_KEY.load().await.ok().flatten().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty())
}

pub async fn save_gemini_key(key: &str) {
    if let Err(e) = GEMINI_KEY.save(key.to_owned()).await {
        warn!("Couldn't save the Gemini key: {e:#}");
    }
}

pub async fn clear_gemini_key() {
    GEMINI_KEY.clear().await;
}

pub async fn load_klipy_key() -> Option<String> {
    KLIPY_KEY
        .load()
        .await
        .ok()
        .flatten()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .or_else(crate::config::configured_klipy_key)
}

pub async fn save_klipy_key(key: &str) -> Result<()> {
    KLIPY_KEY.save(key.to_owned()).await
}

pub async fn clear_klipy_key() {
    KLIPY_KEY.clear().await;
}

pub(crate) async fn write_private_file(path: &std::path::Path, contents: &str) -> Result<()> {
    write_private(path, contents).await
}

async fn write_private(path: &std::path::Path, contents: &str) -> Result<()> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (path, contents) = (path.to_owned(), contents.to_owned());
    tokio::task::spawn_blocking(move || write_private_sync(&path, contents.as_bytes()))
        .await?
        .with_context(|| format!("saving {name}"))
}

/// Writes a secret so no other user can ever read it: into a new file in the same folder, made readable only by the
/// user from the start (`0600` on Unix, never the umask's `0644` first), then renamed over `path` in one step, so a
/// reader sees the old file or the new one, never half of one. The temporary file is removed if anything fails. A
/// missing folder is made private too (`0700`).
fn write_private_sync(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;

    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir)?;

    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "secret".to_owned());
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&tmp)?;
    let written = (|| {
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// A random passphrase for a new session's stores.
pub fn new_passphrase() -> String {
    use rand::Rng;
    let bytes: [u8; 32] = rand::rng().random();
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::write_private_sync;

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("omnia-store-test-{}", uuid::Uuid::new_v4().simple()))
    }

    #[test]
    fn private_files_are_written_whole_and_leave_nothing_behind() {
        let dir = temp_dir();
        let path = dir.join("nested").join("session.json");
        write_private_sync(&path, b"first").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"first");
        // Overwritten in place.
        write_private_sync(&path, b"second, longer").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"second, longer");
        let names: Vec<String> =
            std::fs::read_dir(path.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["session.json".to_owned()], "no temporary files left");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
            assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_world_readable_file_is_replaced_by_a_private_one() {
        use std::os::unix::fs::PermissionsExt;

        let dir = temp_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("recovery-key");
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        write_private_sync(&path, b"new").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_failed_write_removes_its_temporary_file() {
        let dir = temp_dir();
        // The target is a folder, so the rename fails.
        let path = dir.join("session.json");
        std::fs::create_dir_all(path.join("inside")).unwrap();
        assert!(write_private_sync(&path, b"secret").is_err());
        let names: Vec<String> =
            std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, vec!["session.json".to_owned()]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
