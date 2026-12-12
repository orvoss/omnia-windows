//! Media the core serves to the UI (through the `omnia-media` protocol) or uploads.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use matrix_sdk::ruma::events::room::MediaSource;
use serde::Serialize;

/// A message's file, as the UI asks for it: `key` is the `mxc://` URL's `<server>/<media id>`, which the protocol
/// serves (decrypting it when `encrypted`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaRef {
    pub key: String,
    pub encrypted: bool,
    pub mime: Option<String>,
    pub size: Option<u64>,
}

/// The most encrypted files' sources kept at once: far more than a long session's open chats show, few enough that
/// the registry stays small (each entry is a key, a URL and the file's keys: well under 1 KB).
pub const MAX_MEDIA_SOURCES: usize = 8_192;

/// The sources of the encrypted files the open chats have shown, so the protocol can find a file's keys from its
/// `mxc://` URL alone. At most [`MAX_MEDIA_SOURCES`]: the one used longest ago goes first (registering or looking one
/// up counts as using it, so the chats on screen keep theirs; a chat shown again registers its files again).
pub struct MediaRegistry {
    max: usize,
    sources: Mutex<Lru>,
}

impl Default for MediaRegistry {
    fn default() -> Self {
        Self::with_capacity(MAX_MEDIA_SOURCES)
    }
}

/// Entries by key, each with when it was last used, and the keys by that (oldest first).
#[derive(Default)]
struct Lru {
    entries: HashMap<String, (MediaSource, Option<String>, u64)>,
    by_use: BTreeMap<u64, String>,
    clock: u64,
}

impl Lru {
    /// Marks `key` (present) used now.
    fn touch(&mut self, key: &str) {
        self.clock += 1;
        let now = self.clock;
        if let Some(entry) = self.entries.get_mut(key) {
            self.by_use.remove(&entry.2);
            entry.2 = now;
            self.by_use.insert(now, key.to_owned());
        }
    }
}

impl MediaRegistry {
    fn with_capacity(max: usize) -> Self {
        Self { max: max.max(1), sources: Mutex::new(Lru::default()) }
    }

    pub fn register(&self, source: &MediaSource, mime: Option<String>, size: Option<u64>) -> MediaRef {
        let (mxc, encrypted) = match source {
            MediaSource::Plain(uri) => (uri.as_str(), false),
            MediaSource::Encrypted(file) => (file.url.as_str(), true),
        };
        let key = mxc.strip_prefix("mxc://").unwrap_or(mxc).to_owned();
        if encrypted {
            let mut lru = self.sources.lock().unwrap_or_else(|e| e.into_inner());
            if lru.entries.contains_key(&key) {
                lru.touch(&key);
            } else {
                while lru.entries.len() >= self.max {
                    let Some((_, oldest)) = lru.by_use.pop_first() else { break };
                    lru.entries.remove(&oldest);
                }
                lru.clock += 1;
                let now = lru.clock;
                lru.entries.insert(key.clone(), (source.clone(), mime.clone(), now));
                lru.by_use.insert(now, key.clone());
            }
        }
        MediaRef { key, encrypted, mime, size }
    }

    /// The source for a key: the registered one (encrypted files), else the plain `mxc://` URL.
    pub fn source(&self, key: &str) -> (MediaSource, Option<String>) {
        let mut lru = self.sources.lock().unwrap_or_else(|e| e.into_inner());
        match lru.entries.get(key).map(|(source, mime, _)| (source.clone(), mime.clone())) {
            Some(found) => {
                lru.touch(key);
                found
            }
            None => (MediaSource::Plain(format!("mxc://{key}").into()), None),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        let lru = self.sources.lock().unwrap_or_else(|e| e.into_inner());
        assert_eq!(lru.entries.len(), lru.by_use.len());
        lru.entries.len()
    }
}

/// Whether `s` is a `<server>/<media id>` key the protocol accepts (nothing that could leave the path).
pub fn is_media_key(s: &str) -> bool {
    let Some((server, id)) = s.split_once('/') else { return false };
    let server_ok = !server.is_empty()
        && !server.starts_with('.')
        && server.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:[]".contains(&b));
    // Media ids are `[A-Za-z0-9_-]` (the spec's rule).
    server_ok && !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

/// A byte range from a `Range: bytes=a-b` header over a body of `len` bytes, as `start..end` (end exclusive).
pub fn byte_range(header: &str, len: usize) -> Option<(usize, usize)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') || len == 0 {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", suffix) => {
            let n: usize = suffix.parse().ok()?;
            (len.saturating_sub(n), len)
        }
        (start, "") => (start.parse().ok()?, len),
        (start, end) => (start.parse().ok()?, end.parse::<usize>().ok()?.saturating_add(1).min(len)),
    };
    (start < end && start < len).then_some((start, end))
}

/// The largest chat photo omnia uploads.
pub const MAX_PHOTO_BYTES: usize = 10 * 1024 * 1024;

/// What [`sniff_image`] returns for anything it doesn't know.
pub const UNKNOWN: &str = "application/octet-stream";

/// The MIME type of a video, from its first bytes, for a file nothing says the type of: `<video>` won't play
/// `application/octet-stream` (WebKitGTK refuses it). MP4 (and QuickTime, which plays as MP4) unless it's clearly
/// WebM/Matroska or Ogg.
pub fn sniff_video(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x1A, 0x45, 0xDF, 0xA3, ..] => "video/webm",
        [b'O', b'g', b'g', b'S', ..] => "video/ogg",
        _ => "video/mp4",
    }
}

/// Whether `mime` is one of the formats omnia accepts when uploading a chat or profile picture.
pub fn is_uploadable_image(mime: &str) -> bool {
    matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
}

/// The MIME type of a picture, from its first bytes (the server's `Content-Type` isn't kept by the SDK's cache).
pub fn sniff_image(bytes: &[u8]) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xFF, 0xD8, 0xFF, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [b'B', b'M', ..] if bytes.len() >= 14 => "image/bmp",
        [0x00, 0x00, 0x01, 0x00, ..] if bytes.len() >= 6 => "image/x-icon",
        _ if is_avif(bytes) => "image/avif",
        _ => UNKNOWN,
    }
}

/// Whether `bytes` begins with an ISO BMFF `ftyp` box declaring an AVIF brand (`avif` or `avis`).
fn is_avif(bytes: &[u8]) -> bool {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return false;
    }
    let end = (u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize).min(bytes.len()).min(64);
    if matches!(&bytes[8..12], b"avif" | b"avis") {
        return true;
    }
    end >= 16 && bytes[16..end].as_chunks::<4>().0.iter().any(|b| matches!(b, b"avif" | b"avis"))
}

/// Thumbnail sizes the server is asked for; a request is rounded up to one so the cache sees few sizes.
const THUMBNAIL_SIZES: [u32; 3] = [96, 192, 384];

/// The `omnia-media` protocol's thumbnail path, `/thumbnail/<server>/<media id>` with `size=<px>` in the query, as
/// the `mxc://` URL and the size to ask the server for.
pub fn thumbnail_request(path: &str, query: Option<&str>) -> Option<(String, u32)> {
    let rest = path.strip_prefix("/thumbnail/")?;
    let (server, id) = rest.split_once('/')?;
    let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.:[]".contains(&b));
    if !ok(server) || !ok(id) {
        return None;
    }
    let wanted: u32 = query
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("size=")))
        .and_then(|v| v.parse().ok())
        .unwrap_or(THUMBNAIL_SIZES[0]);
    let size = THUMBNAIL_SIZES.into_iter().find(|s| *s >= wanted).unwrap_or(THUMBNAIL_SIZES[THUMBNAIL_SIZES.len() - 1]);
    Some((format!("mxc://{server}/{id}"), size))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encrypted(id: &str) -> MediaSource {
        let file = serde_json::json!({
            "url": format!("mxc://example.org/{id}"),
            "key": {"kty": "oct", "key_ops": ["encrypt", "decrypt"], "alg": "A256CTR", "k": "A".repeat(43), "ext": true},
            "iv": "A".repeat(22),
            "hashes": {"sha256": "A".repeat(43)},
            "v": "v2",
        });
        MediaSource::Encrypted(Box::new(serde_json::from_value(file).unwrap()))
    }

    fn is_known(registry: &MediaRegistry, id: &str) -> bool {
        matches!(registry.source(&format!("example.org/{id}")).0, MediaSource::Encrypted(_))
    }

    #[test]
    fn encrypted_sources_are_found_by_key_and_plain_ones_need_no_entry() {
        let registry = MediaRegistry::default();
        let media = registry.register(&encrypted("a"), Some("image/png".into()), Some(3));
        assert_eq!(media.key, "example.org/a");
        assert!(media.encrypted);
        assert_eq!(registry.source("example.org/a").1.as_deref(), Some("image/png"));
        let plain = registry.register(&MediaSource::Plain("mxc://example.org/p".into()), None, None);
        assert!(!plain.encrypted);
        assert_eq!(registry.len(), 1);
        assert!(matches!(registry.source("example.org/p").0, MediaSource::Plain(uri) if uri.as_str() == "mxc://example.org/p"));
    }

    #[test]
    fn the_registry_keeps_at_most_its_cap_dropping_the_least_recently_used() {
        let registry = MediaRegistry::with_capacity(3);
        for id in ["a", "b", "c"] {
            registry.register(&encrypted(id), None, None);
        }
        // Looking "a" up and registering "b" again make "c" the one used longest ago.
        assert!(is_known(&registry, "a"));
        registry.register(&encrypted("b"), None, None);
        registry.register(&encrypted("d"), None, None);
        assert_eq!(registry.len(), 3);
        assert!(!is_known(&registry, "c"));
        assert!(is_known(&registry, "a") && is_known(&registry, "b") && is_known(&registry, "d"));
        // A long session: never more than the cap.
        for i in 0..100 {
            registry.register(&encrypted(&format!("x{i}")), None, None);
        }
        assert_eq!(registry.len(), 3);
        assert!(is_known(&registry, "x99") && !is_known(&registry, "a"));
    }

    #[test]
    fn pictures_are_known_by_their_first_bytes() {
        assert_eq!(sniff_image(b"\x89PNG\r\n\x1a\n...."), "image/png");
        assert_eq!(sniff_image(b"\xFF\xD8\xFF\xE0...."), "image/jpeg");
        assert_eq!(sniff_image(b"GIF89a"), "image/gif");
        assert_eq!(sniff_image(b"RIFF\x10\0\0\0WEBPVP8 "), "image/webp");
        assert_eq!(sniff_image(b"\0\0\0\x1cftypavif\0\0\0\0mif1avif"), "image/avif");
        assert_eq!(sniff_image(b"\0\0\0\x20ftypmif1\0\0\0\0miafavis"), "image/avif");
        assert_eq!(sniff_image(b"BM\x36\0\0\0\0\0\0\0\x36\0\0\0"), "image/bmp");
        assert_eq!(sniff_image(b"\0\0\x01\0\x01\0"), "image/x-icon");
        assert_eq!(sniff_image(b"<svg"), UNKNOWN);
        assert_eq!(sniff_image(b""), UNKNOWN);
        assert!(is_uploadable_image("image/png"));
        assert!(is_uploadable_image("image/webp"));
        assert!(!is_uploadable_image("image/avif"));
        assert!(!is_uploadable_image(UNKNOWN));
    }

    #[test]
    fn sniffs_videos() {
        assert_eq!(sniff_video(b"\0\0\0\x20ftypisom"), "video/mp4");
        assert_eq!(sniff_video(&[0x1A, 0x45, 0xDF, 0xA3, 1]), "video/webm");
        assert_eq!(sniff_video(b"OggS\0"), "video/ogg");
        assert_eq!(sniff_video(b""), "video/mp4");
    }

    #[test]
    fn thumbnail_paths_become_mxc_urls_and_sizes_round_up() {
        let request = thumbnail_request;
        assert_eq!(request("/thumbnail/example.org/AbC-1_2", Some("size=100")), Some(("mxc://example.org/AbC-1_2".into(), 192)));
        assert_eq!(request("/thumbnail/example.org:8448/x", None), Some(("mxc://example.org:8448/x".into(), 96)));
        assert_eq!(request("/thumbnail/a/b", Some("size=9999")).unwrap().1, 384);
        assert_eq!(request("/thumbnail/a/b/c", None), None);
        assert_eq!(request("/thumbnail/a/..%2f", None), None);
        assert_eq!(request("/file/a/b", None), None);
    }

    #[test]
    fn media_keys_stay_in_the_path() {
        assert!(is_media_key("example.org/AbC-1_2"));
        assert!(is_media_key("example.org:8448/x"));
        assert!(!is_media_key("a/b/c"));
        assert!(!is_media_key("a/"));
        assert!(!is_media_key("../x"));
    }

    #[test]
    fn byte_ranges() {
        assert_eq!(byte_range("bytes=0-", 10), Some((0, 10)));
        assert_eq!(byte_range("bytes=2-4", 10), Some((2, 5)));
        assert_eq!(byte_range("bytes=5-100", 10), Some((5, 10)));
        assert_eq!(byte_range("bytes=-3", 10), Some((7, 10)));
        assert_eq!(byte_range("bytes=10-", 10), None);
        assert_eq!(byte_range("bytes=0-1,4-5", 10), None);
        assert_eq!(byte_range("items=0-1", 10), None);
    }

    #[test]
    fn plain_media_needs_no_registration() {
        let registry = MediaRegistry::default();
        let r = registry.register(&MediaSource::Plain("mxc://a.b/c".into()), Some("image/png".into()), Some(3));
        assert_eq!(r, MediaRef { key: "a.b/c".into(), encrypted: false, mime: Some("image/png".into()), size: Some(3) });
        assert!(matches!(registry.source("a.b/c").0, MediaSource::Plain(u) if u.as_str() == "mxc://a.b/c"));
    }
}
