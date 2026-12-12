//! Port of omnia-android's `OmniaKeptMedia` (the file cache): photos, video thumbnails and short videos of recent kept
//! messages, downloaded as soon as the message is kept, so a deleted message's media still shows if its bridge also
//! deletes the file from the server.
//!
//! Files are kept as the server stores them (still encrypted, so the cache folder holds nothing readable; [`read`]
//! decrypts with the message's key) for [`KEPT_MEDIA_FOR_MS`] and at most `max_bytes` in all (oldest dropped first).
//! One download serves both: the chat shows a kept file instead of downloading it, and saves what it downloads first
//! when a kept message wants it (a message's media is [`want`]ed as it's kept and only fetched a little later, if the
//! chat hasn't loaded it by then).
//!
//! [`read`]: KeptMedia::read
//! [`want`]: KeptMedia::want

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use aes::Aes256;
use aes::cipher::{KeyIvInit, StreamCipher};
use ctr::Ctr128BE;
use matrix_sdk::ruma::events::room::message::MessageType;
use matrix_sdk::ruma::events::room::{EncryptedFile, EncryptedFileInfo, MediaSource};
use tracing::warn;

/// Kept media is dropped once it's this old (counted from when it was downloaded).
pub const KEPT_MEDIA_FOR_MS: i64 = 7 * 24 * 60 * 60 * 1000;
/// The most all kept media may take.
pub const KEPT_MEDIA_MAX_BYTES: u64 = 500 * 1024 * 1024;

const PHOTO_LIMIT: u64 = 30 * 1024 * 1024;
const THUMBNAIL_LIMIT: u64 = 2 * 1024 * 1024;
/// The biggest video that's kept.
pub const VIDEO_LIMIT: u64 = 10 * 1024 * 1024;
/// More than this many wanted files and the oldest wishes are forgotten.
const WANTED_MAX: usize = 2000;

/// What's kept of a message, with the most each file may be: photos, and videos' thumbnails, and short videos.
pub fn sources_of(message: &MessageType) -> Vec<(MediaSource, u64)> {
    match message {
        MessageType::Image(i) => {
            let mut out = vec![(i.source.clone(), PHOTO_LIMIT)];
            out.extend(i.info.as_ref().and_then(|i| i.thumbnail_source.clone()).map(|s| (s, THUMBNAIL_LIMIT)));
            out
        }
        MessageType::Video(v) => {
            let mut out: Vec<_> = v.info.as_ref().and_then(|i| i.thumbnail_source.clone()).map(|s| (s, THUMBNAIL_LIMIT)).into_iter().collect();
            let size = v.info.as_ref().and_then(|i| i.size).map_or(0, u64::from);
            if size <= VIDEO_LIMIT {
                out.push((v.source.clone(), VIDEO_LIMIT));
            }
            out
        }
        _ => Vec::new(),
    }
}

/// The `<server>/<media id>` of a source, as the UI's media keys are.
pub fn key_of(source: &MediaSource) -> String {
    let mxc = match source {
        MediaSource::Plain(uri) => uri.as_str(),
        MediaSource::Encrypted(file) => file.url.as_str(),
    };
    mxc.strip_prefix("mxc://").unwrap_or(mxc).to_owned()
}

/// A file name for a media key: letters, digits, `-`, `_` and `.` stay; anything else (`/`, `:`) becomes `%XX`, so
/// different keys never share a file and nothing leaves the folder.
fn file_name(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    for b in key.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    // A name made only of dots would be a path.
    if out.chars().all(|c| c == '.') { format!("%2E{out}") } else { out }
}

/// AES-256-CTR over `data` with the file's key: it encrypts and decrypts alike. `None` for a kind of key this
/// version doesn't know.
fn apply_ctr(file: &EncryptedFile, data: &mut [u8]) -> Option<()> {
    let EncryptedFileInfo::V2(info) = &file.info else { return None };
    let mut cipher = Ctr128BE::<Aes256>::new_from_slices(info.k.as_bytes(), info.iv.as_bytes()).ok()?;
    cipher.apply_keystream(data);
    Some(())
}

pub struct KeptMedia {
    dir: PathBuf,
    max_bytes: u64,
    keep_for: Duration,
    /// The media of recently kept messages not kept yet, with the most each file may be.
    wanted: Mutex<HashMap<String, u64>>,
}

impl KeptMedia {
    pub fn new(dir: PathBuf) -> Self {
        Self::with_limits(dir, KEPT_MEDIA_MAX_BYTES, Duration::from_millis(KEPT_MEDIA_FOR_MS as u64))
    }

    pub fn with_limits(dir: PathBuf, max_bytes: u64, keep_for: Duration) -> Self {
        KeptMedia { dir, max_bytes, keep_for, wanted: Mutex::default() }
    }

    /// Where `source` is (or would be) kept.
    pub fn file_of(&self, source: &MediaSource) -> PathBuf {
        self.dir.join(file_name(&key_of(source)))
    }

    /// Whether `source` is kept.
    pub fn has(&self, source: &MediaSource) -> bool {
        self.file_of(source).is_file()
    }

    /// Marks what's worth keeping of `message`, so a download of it by the chat is [`save`](Self::save)d. Returns
    /// what's still to fetch (nothing if it's all kept already).
    pub fn want(&self, message: &MessageType) -> Vec<(MediaSource, u64)> {
        let todo: Vec<_> = sources_of(message).into_iter().filter(|(s, _)| !self.has(s)).collect();
        let mut wanted = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        if wanted.len() + todo.len() > WANTED_MAX {
            wanted.clear();
        }
        for (source, limit) in &todo {
            wanted.insert(key_of(source), *limit);
        }
        todo
    }

    /// The most `source` may be, if a kept message wants it.
    pub fn limit_of(&self, source: &MediaSource) -> Option<u64> {
        self.wanted.lock().unwrap_or_else(|e| e.into_inner()).get(&key_of(source)).copied()
    }

    /// Keeps `plain`, the decrypted file of `source` the app just downloaded, if a kept message wants `source`. It is
    /// encrypted again with the message's key, so the file is exactly what the server has.
    pub fn save(&self, source: &MediaSource, plain: &[u8]) {
        let Some(limit) = self.limit_of(source) else { return };
        let target = self.file_of(source);
        if plain.len() as u64 > limit || target.exists() {
            return;
        }
        let mut stored = plain.to_vec();
        if let MediaSource::Encrypted(file) = source
            && apply_ctr(file, &mut stored).is_none()
        {
            return;
        }
        let part = self.part_of(&target);
        let written = fs::create_dir_all(&self.dir).and_then(|()| fs::write(&part, &stored));
        match written.and_then(|()| self.finish(&part, source)) {
            Ok(()) => {}
            Err(e) => {
                warn!("Could not keep media: {e}");
                let _ = fs::remove_file(&part);
            }
        }
    }

    /// A file to download `source` into; [`finish`](Self::finish) moves it into place.
    pub fn part_of(&self, target: &Path) -> PathBuf {
        let nanos = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.dir.join(format!("{name}.{nanos}.part"))
    }

    /// Moves a finished download into place, stops wanting `source`, and makes room.
    pub fn finish(&self, part: &Path, source: &MediaSource) -> std::io::Result<()> {
        fs::rename(part, self.file_of(source))?;
        self.wanted.lock().unwrap_or_else(|e| e.into_inner()).remove(&key_of(source));
        self.prune(now_ms());
        Ok(())
    }

    /// The decrypted file of `source`, if kept.
    pub fn read(&self, source: &MediaSource) -> Option<Vec<u8>> {
        let mut bytes = fs::read(self.file_of(source)).ok()?;
        if let MediaSource::Encrypted(file) = source {
            apply_ctr(file, &mut bytes)?;
        }
        Some(bytes)
    }

    /// Drops files older than the keeping time, then the oldest until the rest fit.
    pub fn prune(&self, now: i64) {
        let Ok(entries) = fs::read_dir(&self.dir) else { return };
        let mtime = |m: &fs::Metadata| m.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as i64);
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|e| e.metadata().ok().filter(fs::Metadata::is_file).map(|m| (e.path(), m.len(), mtime(&m))))
            .collect();
        files.sort_by_key(|(_, _, t)| std::cmp::Reverse(*t));
        let mut total = 0;
        for (path, len, modified) in files {
            if path.extension().is_some_and(|e| e == "part") {
                // Another download's, unless it was left behind.
                if modified < now - 60 * 60 * 1000 {
                    let _ = fs::remove_file(&path);
                }
                continue;
            }
            if modified < now - self.keep_for.as_millis() as i64 || total + len > self.max_bytes {
                let _ = fs::remove_file(&path);
            } else {
                total += len;
            }
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const KEY: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8";
    const IV: &str = "BwAAAAAAAAAAAAAAAAAAAA";

    /// A folder of its own, removed when the test ends.
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("omnia-kept-media-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn encrypted() -> MediaSource {
        let file = json!({"url": "mxc://example.com/photo", "v": "v2", "key": {"kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "k": KEY, "ext": true},
            "iv": IV, "hashes": {"sha256": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}});
        MediaSource::Encrypted(Box::new(serde_json::from_value(file).unwrap()))
    }

    fn plain(name: &str) -> MediaSource {
        MediaSource::Plain(format!("mxc://s/{name}").into())
    }

    fn photo(source: &MediaSource) -> MessageType {
        let (field, value) = match source {
            MediaSource::Plain(u) => ("url", json!(u.as_str())),
            MediaSource::Encrypted(f) => ("file", serde_json::to_value(f).unwrap()),
        };
        serde_json::from_value(json!({"msgtype": "m.image", "body": "p.jpg", field: value})).unwrap()
    }

    fn ciphertext(plain: &[u8]) -> Vec<u8> {
        let MediaSource::Encrypted(file) = encrypted() else { unreachable!() };
        let mut out = plain.to_vec();
        apply_ctr(&file, &mut out).unwrap();
        out
    }

    #[test]
    fn a_kept_file_is_decrypted_with_the_messages_key() {
        let dir = Folder::new();
        let media = KeptMedia::new(dir.0.clone());
        let photo = b"a photo, long enough to span more than one AES block".to_vec();
        // Kept as the server stores it: encrypted (CTR encrypts and decrypts alike).
        fs::write(media.file_of(&encrypted()), ciphertext(&photo)).unwrap();
        assert_eq!(media.read(&encrypted()), Some(photo));
        assert_eq!(media.read(&plain("other")), None);
    }

    #[test]
    fn the_chats_download_is_kept_only_for_a_wanted_message_as_the_server_stores_it() {
        let dir = Folder::new();
        let media = KeptMedia::new(dir.0.clone());
        let bytes = b"the decrypted photo".to_vec();
        media.save(&encrypted(), &bytes);
        assert_eq!(media.read(&encrypted()), None);
        assert_eq!(media.want(&photo(&encrypted())).len(), 1);
        media.save(&encrypted(), &bytes);
        assert_eq!(media.read(&encrypted()), Some(bytes.clone()));
        assert_eq!(fs::read(media.file_of(&encrypted())).unwrap(), ciphertext(&bytes));
        // Kept already: nothing more to fetch.
        assert!(media.want(&photo(&encrypted())).is_empty());
    }

    #[test]
    fn a_download_over_the_limit_is_not_kept() {
        let dir = Folder::new();
        let media = KeptMedia::new(dir.0.clone());
        let video: MessageType = serde_json::from_value(json!({"msgtype": "m.video", "body": "v.mp4", "url": "mxc://s/v", "info": {"size": 5000}})).unwrap();
        assert_eq!(media.want(&video).len(), 1);
        media.save(&plain("v"), &vec![0; VIDEO_LIMIT as usize + 1]);
        assert!(!media.has(&plain("v")));
    }

    #[test]
    fn old_files_go_then_the_oldest_until_the_rest_fit() {
        let dir = Folder::new();
        let media = KeptMedia::with_limits(dir.0.clone(), 25, Duration::from_millis(KEPT_MEDIA_FOR_MS as u64));
        let now = now_ms();
        let day = 24 * 60 * 60 * 1000;
        let file = |name: &str, size: usize, age_ms: i64| {
            let path = media.file_of(&plain(name));
            fs::write(&path, vec![0; size]).unwrap();
            let when = SystemTime::UNIX_EPOCH + Duration::from_millis((now - age_ms) as u64);
            fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
            path
        };
        let too_old = file("old", 1, 8 * day);
        let oldest = file("a", 10, 3000);
        let middle = file("b", 10, 2000);
        let newest = file("c", 10, 1000);
        media.prune(now);
        assert!(!too_old.exists());
        assert!(!oldest.exists());
        assert!(middle.exists());
        assert!(newest.exists());
    }

    #[test]
    fn photos_video_thumbnails_and_short_videos_are_kept() {
        let keys = |m: &MessageType| sources_of(m).iter().map(|(s, _)| key_of(s)).collect::<Vec<_>>();
        assert_eq!(keys(&photo(&encrypted())), ["example.com/photo"]);
        let video = |size: u64| -> MessageType {
            serde_json::from_value(json!({"msgtype": "m.video", "body": "v.mp4", "url": "mxc://s/video", "info": {"size": size, "thumbnail_url": "mxc://s/thumb"}})).unwrap()
        };
        assert_eq!(keys(&video(5_000_000)), ["s/thumb", "s/video"]);
        assert_eq!(keys(&video(50_000_000)), ["s/thumb"]);
        let text: MessageType = serde_json::from_value(json!({"msgtype": "m.text", "body": "hi"})).unwrap();
        assert!(sources_of(&text).is_empty());
    }

    #[test]
    fn file_names_stay_in_the_folder() {
        assert_eq!(file_name("example.org:8448/AbC-1_2"), "example.org%3A8448%2FAbC-1_2");
        assert_eq!(file_name(".."), "%2E..");
        assert_ne!(file_name("a/b"), file_name("a%2Fb"));
    }
}
