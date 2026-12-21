//! The device relay (port of omnia-android's `OmniaRelay`, `OmniaClipboardRelay` and the receiving half of
//! `OmniaCallRelay`; spec: omnia-server's `docs/ACCOUNT_DATA.md`, "Device relay (not account data)").
//!
//! The user's devices pass small items to each other through omnia-server's `provision` service: the sender posts one,
//! the server keeps it five minutes and tells every device of the user (a to-device event with only the item's ID),
//! and a device fetches it with its own token. This computer sends copied text (when Clipboard sync is on) and
//! receives copied text and the SIM phone's calls (a toast that says who is calling, then missed). It never answers a
//! call or sends one.

use std::collections::{HashSet, VecDeque};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use flate2::Compression;
use flate2::Crc;
use flate2::write::DeflateEncoder;
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::arrange::ChatRow;
use super::chat_overrides::ChatOverrides;
use super::merge_suggestions::{merge_keys, name_key, phone_key};
use super::merged_chats::MergedChats;

pub const KIND_CALL: &str = "call";
pub const KIND_CLIPBOARD: &str = "clipboard";
pub const CLIPBOARD_TYPE_TEXT: &str = "text";
pub const CLIPBOARD_TYPE_IMAGE: &str = "image";
pub const CLIPBOARD_TYPE_FILE: &str = "file";
/// The longest text the phone relays (and shows), in characters.
pub const MAX_CLIPBOARD_CHARS: usize = 100_000;
/// Largest image or file blob relayed (20 MiB, matching `omnia-provision.py` and Android).
pub const MAX_CLIPBOARD_BLOB_BYTES: usize = 20 * 1024 * 1024;
/// Minimum configurable per-device blob size limit (1 MiB).
pub const MIN_CLIPBOARD_BLOB_MB: u32 = 1;
/// Maximum configurable per-device blob size limit (20 MiB).
pub const MAX_CLIPBOARD_BLOB_MB: u32 = 20;
/// Maximum number of files packed into a multi-file/folder clipboard zip bundle.
pub const MAX_BUNDLE_FILES: usize = 2_000;

/// Clamps a user-configured size limit in MiB to `[MIN_CLIPBOARD_BLOB_MB, MAX_CLIPBOARD_BLOB_MB]` and converts to bytes.
pub fn clamp_blob_limit_bytes(mb: u32) -> usize {
    (mb.clamp(MIN_CLIPBOARD_BLOB_MB, MAX_CLIPBOARD_BLOB_MB) as usize) * 1024 * 1024
}

/// Why copied files can't be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackError {
    /// There's nothing in them, or they can't be read.
    Nothing,
    TooLarge,
    /// More than [`MAX_BUNDLE_FILES`].
    TooManyFiles,
}

/// Packs one or more files and/or directories into an in-memory standard ZIP archive (DEFLATE), enforcing `max_bytes`
/// on the output archive. Symlinks and special files are skipped; entry paths are sanitized. Returns
/// `(zip_bytes, archive_name, file_count)`.
pub fn pack_paths_as_zip(paths: &[PathBuf], max_bytes: usize) -> Result<(Vec<u8>, String, usize), PackError> {
    let limit = max_bytes.min(MAX_CLIPBOARD_BLOB_BYTES);
    if paths.is_empty() || limit == 0 {
        return Err(PackError::Nothing);
    }

    let mut entries: Vec<(String, PathBuf)> = Vec::new();
    let mut used_names: HashSet<String> = HashSet::new();

    for path in paths {
        let Ok(meta) = std::fs::symlink_metadata(path) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let top_name = sanitize_zip_component(path.file_name().and_then(|n| n.to_str()).unwrap_or("item"));
        if meta.is_file() {
            let unique = unique_zip_entry_name(&top_name, &mut used_names);
            entries.push((unique, path.clone()));
            if entries.len() > MAX_BUNDLE_FILES {
                return Err(PackError::TooManyFiles);
            }
        } else if meta.is_dir() {
            let root = unique_zip_entry_name(&top_name, &mut used_names);
            if !collect_dir_entries(path, &root, &mut entries, &mut used_names) {
                return Err(PackError::TooManyFiles);
            }
        }
    }

    if entries.is_empty() {
        return Err(PackError::Nothing);
    }

    let file_count = entries.len();
    let archive_name = if paths.len() == 1 && paths[0].is_dir() {
        let dir_name = sanitize_file_name(paths[0].file_name().and_then(|n| n.to_str()), "application/zip");
        let stem = dir_name.strip_suffix(".zip").unwrap_or(&dir_name);
        format!("{stem}.zip")
    } else {
        format!("clipboard_{file_count}_files.zip")
    };

    let bytes = write_zip_entries(&entries, limit)?;
    Ok((bytes, archive_name, file_count))
}

fn collect_dir_entries(
    dir: &Path,
    prefix: &str,
    entries: &mut Vec<(String, PathBuf)>,
    used_names: &mut HashSet<String>,
) -> bool {
    let Ok(read_dir) = std::fs::read_dir(dir) else { return true };
    let mut children: Vec<PathBuf> = read_dir.filter_map(|e| e.ok().map(|e| e.path())).collect();
    children.sort();
    for child in children {
        let Ok(meta) = std::fs::symlink_metadata(&child) else { continue };
        if meta.file_type().is_symlink() {
            continue;
        }
        let seg = sanitize_zip_component(child.file_name().and_then(|n| n.to_str()).unwrap_or("file"));
        let rel = format!("{prefix}/{seg}");
        if meta.is_file() {
            let unique = unique_zip_entry_name(&rel, used_names);
            entries.push((unique, child));
            if entries.len() > MAX_BUNDLE_FILES {
                return false;
            }
        } else if meta.is_dir() && !collect_dir_entries(&child, &rel, entries, used_names) {
            return false;
        }
    }
    true
}

fn sanitize_zip_component(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c == '/' || c == '\\' || c == '\0' || c.is_control() { '_' } else { c })
        .take(120)
        .collect();
    // Windows drops trailing dots and spaces, and opens a device for `CON`, `nul.txt` and the like.
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "file".to_owned()
    } else {
        crate::file_names::avoid_windows_reserved(trimmed)
    }
}

fn unique_zip_entry_name(name: &str, used: &mut HashSet<String>) -> String {
    if used.insert(name.to_owned()) {
        return name.to_owned();
    }
    let (dir, base) = match name.rsplit_once('/') {
        Some((d, b)) => (Some(d), b),
        None => (None, name),
    };
    let (stem, ext) = match base.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (base, String::new()),
    };
    for idx in 1..10_000 {
        let candidate = match dir {
            Some(d) => format!("{d}/{stem} ({idx}){ext}"),
            None => format!("{stem} ({idx}){ext}"),
        };
        if used.insert(candidate.clone()) {
            return candidate;
        }
    }
    name.to_owned()
}

struct CentralDirEntry {
    name: Vec<u8>,
    method: u16,
    crc: u32,
    comp_size: u32,
    uncomp_size: u32,
    local_offset: u32,
}

/// Writes a minimal, standards-compliant ZIP archive (UTF-8 filenames, DEFLATE or STORED) capped at `max_bytes`.
fn write_zip_entries(entries: &[(String, PathBuf)], max_bytes: usize) -> Result<Vec<u8>, PackError> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<CentralDirEntry> = Vec::with_capacity(entries.len());
    // Cap total uncompressed bytes read (4x compressed limit) so zip bombs or huge files abort quickly.
    let max_uncompressed = max_bytes.saturating_mul(4);
    let mut total_uncompressed = 0usize;

    for (name, path) in entries {
        let meta = std::fs::metadata(path).map_err(|_| PackError::Nothing)?;
        let file_len = usize::try_from(meta.len()).map_err(|_| PackError::TooLarge)?;
        total_uncompressed = total_uncompressed.saturating_add(file_len);
        if total_uncompressed > max_uncompressed || file_len > max_uncompressed {
            return Err(PackError::TooLarge);
        }
        let raw = std::fs::read(path).map_err(|_| PackError::Nothing)?;
        let mut crc = Crc::new();
        crc.update(&raw);
        let crc32 = crc.sum();

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&raw).map_err(|_| PackError::TooLarge)?;
        let deflated = encoder.finish().map_err(|_| PackError::TooLarge)?;

        let (method, payload): (u16, &[u8]) = if deflated.len() < raw.len() {
            (8, &deflated)
        } else {
            (0, &raw)
        };

        let name_bytes = name.as_bytes();
        let local_offset = u32::try_from(out.len()).map_err(|_| PackError::TooLarge)?;
        let comp_size = u32::try_from(payload.len()).map_err(|_| PackError::TooLarge)?;
        let uncomp_size = u32::try_from(raw.len()).map_err(|_| PackError::TooLarge)?;
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| PackError::TooLarge)?;

        // Local file header (30 bytes + name + payload)
        if out.len().saturating_add(30).saturating_add(name_bytes.len()).saturating_add(payload.len()) > max_bytes {
            return Err(PackError::TooLarge);
        }
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes()); // signature
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 filename flag
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date (1980-01-01)
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&comp_size.to_le_bytes());
        out.extend_from_slice(&uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        central.push(CentralDirEntry {
            name: name_bytes.to_vec(),
            method,
            crc: crc32,
            comp_size,
            uncomp_size,
            local_offset,
        });
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| PackError::TooLarge)?;
    for entry in &central {
        let name_len = u16::try_from(entry.name.len()).map_err(|_| PackError::TooLarge)?;
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes()); // central header signature
        out.extend_from_slice(&20u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 flag
        out.extend_from_slice(&entry.method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x0021u16.to_le_bytes()); // mod date (1980-01-01)
        out.extend_from_slice(&entry.crc.to_le_bytes());
        out.extend_from_slice(&entry.comp_size.to_le_bytes());
        out.extend_from_slice(&entry.uncomp_size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(&0u16.to_le_bytes()); // comment len
        out.extend_from_slice(&0u16.to_le_bytes()); // disk start
        out.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&entry.local_offset.to_le_bytes());
        out.extend_from_slice(&entry.name);
        if out.len() > max_bytes {
            return Err(PackError::TooLarge);
        }
    }
    let cd_size = u32::try_from(out.len() - cd_offset as usize).map_err(|_| PackError::TooLarge)?;
    let count = u16::try_from(central.len()).map_err(|_| PackError::TooLarge)?;

    // End of central directory record (22 bytes)
    if out.len().saturating_add(22) > max_bytes {
        return Err(PackError::TooLarge);
    }
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len

    Ok(out)
}
/// Set in each item's `data` by the sender: its own name, which receivers show instead of the server's.
pub const KEY_DEVICE_NAME: &str = "device_name";
/// The type of the to-device event that announces an item.
pub fn event_type() -> String {
    crate::omnia::account_data::event_type("relay")
}

/// The Matrix device name Element X sends on every phone, which can't tell them apart.
const UPSTREAM_DEVICE_NAME: &str = "Element X Android";
/// Calls remembered as over, so a ringing item fetched late doesn't show a call that has ended.
const MAX_FINISHED_CALLS: usize = 200;
/// How long a clipboard toast shows a copied text.
const PREVIEW_CHARS: usize = 160;

/// What a to-device announcement says: which item, what kind, which device sent it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub id: String,
    pub kind: String,
    pub device: String,
}

/// The announcement a to-device event carries, if it is one from `own_user` (anyone else's is ignored).
pub fn announcement_in(event: &Value, own_user: &str) -> Option<Announcement> {
    if event.get("type")?.as_str()? != event_type() || event.get("sender")?.as_str()? != own_user {
        return None;
    }
    let content = event.get("content")?;
    Some(Announcement {
        id: content.get("id")?.as_str()?.to_owned(),
        kind: content.get("kind")?.as_str()?.to_owned(),
        device: content.get("device").and_then(Value::as_str).unwrap_or_default().to_owned(),
    })
}

/// A fetched item (`GET relay/<id>`).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub kind: String,
    pub data: Value,
    pub device: String,
    pub device_name: Option<String>,
}

impl Item {
    pub fn parse(id: &str, body: &Value) -> Option<Item> {
        Some(Item {
            id: id.to_owned(),
            kind: body.get("kind")?.as_str()?.to_owned(),
            data: body.get("data")?.as_object().map(|_| body["data"].clone())?,
            device: body.get("device")?.as_str()?.to_owned(),
            device_name: body.get("device_name").and_then(Value::as_str).map(str::to_owned),
        })
    }

    /// The name to show for the device that sent this: its own, else the server's unless that's upstream's default.
    pub fn device_label(&self) -> Option<String> {
        self.data
            .get(KEY_DEVICE_NAME)
            .and_then(Value::as_str)
            .filter(|n| !n.trim().is_empty())
            .map(str::to_owned)
            .or_else(|| self.device_name.clone().filter(|n| !n.trim().is_empty() && n != UPSTREAM_DEVICE_NAME))
    }

    fn text(&self, key: &str) -> Option<String> {
        self.data.get(key).and_then(Value::as_str).map(str::to_owned)
    }
}

/// What the shell does about a call's toast.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CallAction {
    /// Show it (ringing: replaced by the call's missed toast; missed).
    Show,
    /// Take it down (answered or ended).
    Remove,
}

/// A call toast, from the SIM phone (or an app on it) through the relay.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallToast {
    /// The call's id, the same for each update of one call.
    pub call_id: String,
    pub action: CallAction,
    pub ringing: bool,
    pub title: String,
    pub detail: String,
    /// Matched omnia chat room (main room when merged) to open from the toast's "Open chat" action, if any.
    pub room_id: Option<String>,
}

/// Resolves a relayed phone call's caller number and/or contact name against known omnia chats.
///
/// Reuses [`merge_keys`] normalization (last 9 digits for phone numbers, accent/case/suffix-insensitive names) and
/// resolves matched rooms in merged chats to their main room. Prefers phone number matches over name matches, DMs
/// (`is_dm || is_person`) over group chats, joined chats over invites, and newer activity as a tie-breaker.
pub fn resolve_call_room(
    number: Option<&str>,
    name: Option<&str>,
    rows: &[ChatRow],
    merged: &MergedChats,
    overrides: &ChatOverrides,
) -> Option<String> {
    let caller_phone = number.and_then(phone_key).or_else(|| name.and_then(phone_key));
    let caller_name = name.filter(|n| phone_key(n).is_none()).and_then(name_key);
    if caller_phone.is_none() && caller_name.is_none() {
        return None;
    }

    let mut best: Option<((u8, u8, u8, i64), String)> = None;
    for row in rows {
        let main_room = merged
            .rooms_merged_with(&row.room_id)
            .into_iter()
            .next()
            .unwrap_or_else(|| row.room_id.clone());
        let heroes: Vec<&str> = row.heroes.iter().map(String::as_str).collect();
        let mut keys = merge_keys(Some(&row.name), &heroes);
        if let Some(over) = overrides.name_for(&row.room_id) {
            keys.extend(merge_keys(Some(over), &[]));
        }
        if main_room != row.room_id
            && let Some(over) = overrides.name_for(&main_room)
        {
            keys.extend(merge_keys(Some(over), &[]));
        }

        let match_tier = if caller_phone.as_ref().is_some_and(|k| keys.contains(k)) {
            2u8
        } else if caller_name.as_ref().is_some_and(|k| keys.contains(k)) {
            1u8
        } else {
            continue;
        };

        let dm_rank = u8::from(row.is_dm || row.is_person);
        let joined_rank = u8::from(!row.invited);
        let recency = row.latest_message.unwrap_or(i64::MIN);
        let score = (match_tier, dm_rank, joined_rank, recency);
        if best.as_ref().is_none_or(|(best_score, _)| score > *best_score) {
            best = Some((score, main_room));
        }
    }

    best.map(|(_, room_id)| room_id)
}

/// Lowercase hex SHA-256 digest used for clipboard echo suppression across text, images, and files.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Safe single-component filename for a received clipboard image or file.
pub fn sanitize_file_name(name: Option<&str>, mime: &str) -> String {
    if let Some(raw) = name {
        let base = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
        let cleaned: String = base
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ') { c } else { '_' })
            .take(80)
            .collect();
        // Windows drops trailing dots and spaces, and opens a device for `CON`, `nul.txt` and the like.
        let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
        if !trimmed.is_empty() {
            return crate::file_names::avoid_windows_reserved(trimmed);
        }
    }
    let ext = match mime {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/bmp" => "bmp",
        "application/pdf" => "pdf",
        "text/plain" => "txt",
        _ => "bin",
    };
    format!("clipboard.{ext}")
}

/// Human-readable file size ("512 B", "12.4 KB", "3.2 MB").
pub fn format_size(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

/// Content carried by a relayed clipboard item.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ClipboardContent {
    Text { text: String },
    Image { bytes: Vec<u8>, mime: String, name: String, sha256: String },
    File { bytes: Vec<u8>, mime: String, name: String, sha256: String },
}

/// A copied text, image, or file from another device.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardOffer {
    pub text: String,
    pub title: String,
    pub preview: String,
    pub device_name: Option<String>,
    pub content: ClipboardContent,
}

/// Metadata parsed from a binary (`image` or `file`) clipboard relay item before its blob is downloaded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardBlobMeta {
    pub is_image: bool,
    pub blob_id: String,
    pub mime: String,
    pub name: String,
    pub size: usize,
    pub sha256: String,
    pub device_name: Option<String>,
}

/// Parses an `image` or `file` clipboard relay item's metadata (returns `None` for plain text or malformed items).
pub fn clipboard_blob_meta(item: &Item) -> Option<ClipboardBlobMeta> {
    clipboard_blob_meta_within(item, MAX_CLIPBOARD_BLOB_BYTES)
}

/// Parses an `image` or `file` clipboard relay item's metadata, rejecting items whose declared size exceeds `max_bytes`.
pub fn clipboard_blob_meta_within(item: &Item, max_bytes: usize) -> Option<ClipboardBlobMeta> {
    let limit = max_bytes.min(MAX_CLIPBOARD_BLOB_BYTES);
    let content_type = item.text("content_type")?;
    let is_image = match content_type.as_str() {
        CLIPBOARD_TYPE_IMAGE => true,
        CLIPBOARD_TYPE_FILE => false,
        _ => return None,
    };
    let blob_id = item.text("blob_id").filter(|id| !id.trim().is_empty())?;
    let mime = item
        .text("mime")
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| if is_image { "image/png".to_owned() } else { "application/octet-stream".to_owned() });
    let name = sanitize_file_name(item.text("name").as_deref(), &mime);
    let size = item.data.get("size").and_then(Value::as_u64).unwrap_or(0) as usize;
    if size > limit {
        return None;
    }
    let sha256 = item.text("sha256").unwrap_or_default();
    Some(ClipboardBlobMeta { is_image, blob_id, mime, name, size, sha256, device_name: item.device_label() })
}

/// Builds a [`ClipboardOffer`] for downloaded image or file bytes.
pub fn clipboard_media_offer(meta: &ClipboardBlobMeta, bytes: Vec<u8>) -> Option<ClipboardOffer> {
    clipboard_media_offer_within(meta, bytes, MAX_CLIPBOARD_BLOB_BYTES)
}

/// Builds a [`ClipboardOffer`] for downloaded image or file bytes within `max_bytes`.
pub fn clipboard_media_offer_within(meta: &ClipboardBlobMeta, bytes: Vec<u8>, max_bytes: usize) -> Option<ClipboardOffer> {
    let limit = max_bytes.min(MAX_CLIPBOARD_BLOB_BYTES);
    if bytes.is_empty() || bytes.len() > limit {
        return None;
    }
    let sha256 = if meta.sha256.is_empty() { sha256_hex(&bytes) } else { meta.sha256.clone() };
    let preview = format!("{} \u{b7} {}", meta.name, format_size(bytes.len()));
    let title = match (&meta.device_name, meta.is_image) {
        (Some(name), true) => format!("Image from {name}"),
        (None, true) => "Image from another device".to_owned(),
        (Some(name), false) => format!("File from {name}"),
        (None, false) => "File from another device".to_owned(),
    };
    let content = if meta.is_image {
        ClipboardContent::Image { bytes, mime: meta.mime.clone(), name: meta.name.clone(), sha256 }
    } else {
        ClipboardContent::File { bytes, mime: meta.mime.clone(), name: meta.name.clone(), sha256 }
    };
    Some(ClipboardOffer { text: String::new(), title, preview, device_name: meta.device_name.clone(), content })
}

/// The phone's `DefaultOmniaRelayPushes.showClipboard`: the offer for a text, or `None` for one that is blank or too
/// long. `already_synced` is whether it's the text this computer last sent or copied from an offer.
pub fn clipboard_offer(item: &Item, already_synced: impl Fn(&str) -> bool) -> Option<ClipboardOffer> {
    let text = item.text("text").filter(|t| !t.trim().is_empty() && t.chars().count() <= MAX_CLIPBOARD_CHARS)?;
    if already_synced(&text) {
        return None;
    }
    let device_name = item.device_label();
    let title = match &device_name {
        Some(name) => format!("Clipboard from {name}"),
        None => "Clipboard from another device".to_owned(),
    };
    let preview: String = text.trim().replace('\n', " ").chars().take(PREVIEW_CHARS).collect();
    Some(ClipboardOffer {
        content: ClipboardContent::Text { text: text.clone() },
        text,
        title,
        preview,
        device_name,
    })
}

/// Remembers calls that are over, so updates come out in order whatever order they were fetched in.
#[derive(Default)]
pub struct CallTracker {
    finished: Mutex<VecDeque<String>>,
}

impl CallTracker {
    /// The toast for `item` (a call update), or `None` for one to leave alone: malformed, or for a call already over.
    /// Anything but ringing ends the call: answered and ended take the toast down, missed shows (once).
    pub fn toast(&self, item: &Item) -> Option<CallToast> {
        let call_id = item.text("call")?;
        let state = item.text("state")?;
        {
            let mut finished = self.finished.lock().unwrap_or_else(|e| e.into_inner());
            if finished.contains(&call_id) {
                return None;
            }
            if state != "ringing" {
                finished.push_back(call_id.clone());
                if finished.len() > MAX_FINISHED_CALLS {
                    finished.pop_front();
                }
            }
        }
        let ringing = state == "ringing";
        if !ringing && state != "missed" {
            return Some(CallToast {
                call_id,
                action: CallAction::Remove,
                ringing: false,
                title: String::new(),
                detail: String::new(),
                room_id: None,
            });
        }
        let number = item.text("number");
        let caller = item.text("name").or_else(|| number.clone());
        let title = call_title(item.text("app").as_deref(), caller.as_deref(), ringing);
        let from = match item.device_label() {
            Some(name) => format!("On {name}"),
            None => "On your other phone".to_owned(),
        };
        let detail = match &number {
            Some(number) if Some(number) != caller.as_ref() => format!("{number} \u{b7} {from}"),
            _ => from,
        };
        Some(CallToast { call_id, action: CallAction::Show, ringing, title, detail, room_id: None })
    }
}

/// The phone's titles: "Jane is calling", "Missed call from Jane", "Missed Teams call from Jane", "Incoming call", ...
pub fn call_title(app: Option<&str>, caller: Option<&str>, ringing: bool) -> String {
    match (app, caller, ringing) {
        (Some(app), Some(caller), true) => format!("{app} call from {caller}"),
        (Some(app), None, true) => format!("Incoming {app} call"),
        (Some(app), Some(caller), false) => format!("Missed {app} call from {caller}"),
        (Some(app), None, false) => format!("Missed {app} call"),
        (None, Some(caller), true) => format!("{caller} is calling"),
        (None, None, true) => "Incoming call".to_owned(),
        (None, Some(caller), false) => format!("Missed call from {caller}"),
        (None, None, false) => "Missed call".to_owned(),
    }
}

/// Which text or binary item this computer last sent or received, so its own clipboard watcher doesn't send it back
/// (the phone's `OmniaClipboardRelay`'s `lastSyncedText` / `lastSyncedHash`).
#[derive(Default)]
pub struct ClipboardEcho {
    last_text: Mutex<Option<String>>,
    last_hash: Mutex<Option<String>>,
}

impl ClipboardEcho {
    /// Text received from another device, about to be put on the clipboard.
    pub fn mark_received(&self, text: &str) {
        *self.last_text.lock().unwrap_or_else(|e| e.into_inner()) = Some(text.to_owned());
        *self.last_hash.lock().unwrap_or_else(|e| e.into_inner()) = Some(sha256_hex(text.as_bytes()));
    }

    /// SHA-256 hash of an image or file received from another device, about to be put on the clipboard.
    pub fn mark_received_hash(&self, sha256: &str) {
        if !sha256.is_empty() {
            *self.last_hash.lock().unwrap_or_else(|e| e.into_inner()) = Some(sha256.to_owned());
        }
    }

    pub fn is_already_synced(&self, text: &str) -> bool {
        self.last_text.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(text)
            || self.last_hash.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(sha256_hex(text.as_bytes()).as_str())
    }

    pub fn is_already_synced_hash(&self, sha256: &str) -> bool {
        !sha256.is_empty() && self.last_hash.lock().unwrap_or_else(|e| e.into_inner()).as_deref() == Some(sha256)
    }

    /// Whether `text` should be relayed: not blank, not over the limit, not the text last synced.
    pub fn should_send(&self, text: &str) -> bool {
        !text.trim().is_empty() && text.chars().count() <= MAX_CLIPBOARD_CHARS && !self.is_already_synced(text)
    }

    /// Whether binary content with `len` and `sha256` should be relayed.
    pub fn should_send_hash(&self, len: usize, sha256: &str) -> bool {
        self.should_send_hash_within(len, sha256, MAX_CLIPBOARD_BLOB_BYTES)
    }

    /// Whether binary content with `len` and `sha256` should be relayed under `max_bytes`.
    pub fn should_send_hash_within(&self, len: usize, sha256: &str, max_bytes: usize) -> bool {
        let limit = max_bytes.min(MAX_CLIPBOARD_BLOB_BYTES);
        len > 0 && len <= limit && !self.is_already_synced_hash(sha256)
    }

    pub fn mark_sent(&self, text: &str) {
        self.mark_received(text);
    }

    pub fn mark_sent_hash(&self, sha256: &str) {
        self.mark_received_hash(sha256);
    }
}

/// Which copy is the newest one, so a copy that couldn't be sent isn't tried again once there's a newer one (copied here or
/// received from another device).
#[derive(Default)]
pub struct CopyOrder(AtomicU64);

impl CopyOrder {
    pub const fn new() -> Self {
        Self(AtomicU64::new(0))
    }

    /// A new copy: its number. Every earlier copy is out of date from now on.
    pub fn start(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn is_newest(&self, copy: u64) -> bool {
        self.0.load(Ordering::SeqCst) == copy
    }
}

/// How long after each failed try a copy is sent again.
const CLIPBOARD_RETRY_DELAYS_SECS: [u64; 5] = [5, 15, 60, 180, 300];
/// A copy older than this isn't sent any more (the computer slept in between).
const CLIPBOARD_RETRY_MAX_AGE: Duration = Duration::from_secs(20 * 60);

/// How long to wait before sending a copy again after `failures` failed tries, `age` after it was copied; `None`: give up.
pub fn clipboard_retry_delay(failures: usize, age: Duration) -> Option<Duration> {
    let delay = Duration::from_secs(*CLIPBOARD_RETRY_DELAYS_SECS.get(failures.checked_sub(1)?)?);
    (age + delay <= CLIPBOARD_RETRY_MAX_AGE).then_some(delay)
}

/// Default capacity of the recent received clipboard ring buffer.
pub const MAX_RECENT_CLIPBOARD: usize = 8;

/// Kind of a received clipboard item stored in [`ClipboardHistory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RecentClipboardKind {
    Text,
    Image,
    File,
}

/// One received clipboard item kept in the bounded ring buffer so back-to-back copies aren't lost before pasting or saving.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentClipboardItem {
    pub id: u64,
    pub kind: RecentClipboardKind,
    pub preview: String,
    pub device_name: Option<String>,
    pub received_at: u64,
    pub mime: Option<String>,
    pub file_name: Option<String>,
    pub size: Option<usize>,
    pub sha256: Option<String>,
    #[serde(skip_serializing)]
    pub auto_copied: bool,
    #[serde(skip_serializing)]
    pub text: Option<String>,
    #[serde(skip_serializing)]
    pub cache_path: Option<PathBuf>,
}

/// Bounded FIFO ring buffer (newest first) of recent received clipboard items.
#[derive(Clone, Debug)]
pub struct ClipboardHistory {
    capacity: usize,
    next_id: u64,
    items: VecDeque<RecentClipboardItem>,
}

impl Default for ClipboardHistory {
    fn default() -> Self {
        Self::new(MAX_RECENT_CLIPBOARD)
    }
}

impl ClipboardHistory {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self { capacity: cap, next_id: 1, items: VecDeque::with_capacity(cap) }
    }

    /// Inserts a newly received item at the front, evicting the oldest item if full. Returns the assigned item ID.
    pub fn push(&mut self, mut item: RecentClipboardItem) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        item.id = id;
        self.items.push_front(item);
        while self.items.len() > self.capacity {
            self.items.pop_back();
        }
        id
    }

    /// Snapshot of all items in newest-first order.
    pub fn items(&self) -> Vec<RecentClipboardItem> {
        self.items.iter().cloned().collect()
    }

    /// Looks up one item by ID.
    pub fn get(&self, id: u64) -> Option<RecentClipboardItem> {
        self.items.iter().find(|item| item.id == id).cloned()
    }

    /// Most recently received item, if any.
    pub fn latest(&self) -> Option<RecentClipboardItem> {
        self.items.front().cloned()
    }

    /// Most recently received image or file that still has a cached file path, if any.
    pub fn latest_savable(&self) -> Option<RecentClipboardItem> {
        self.items
            .iter()
            .find(|item| matches!(item.kind, RecentClipboardKind::Image | RecentClipboardKind::File) && item.cache_path.is_some())
            .cloned()
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn received_file_names_are_safe_on_windows() {
        assert_eq!(sanitize_file_name(Some("CON"), "text/plain"), "_CON");
        assert_eq!(sanitize_file_name(Some("nul.txt"), "text/plain"), "_nul.txt");
        assert_eq!(sanitize_file_name(Some("LPT1.tar.gz"), "application/gzip"), "_LPT1.tar.gz");
        assert_eq!(sanitize_file_name(Some("foo... "), "text/plain"), "foo");
        assert_eq!(sanitize_file_name(Some("../evil"), "text/plain"), "evil");
        assert_eq!(sanitize_file_name(Some(".."), "image/png"), "clipboard.png");
        assert_eq!(sanitize_file_name(Some("photo.png"), "image/png"), "photo.png");
        assert_eq!(sanitize_zip_component("aux"), "_aux");
        assert_eq!(sanitize_zip_component("notes. "), "notes");
        assert_eq!(sanitize_zip_component(".."), "file");
    }

    fn item(kind: &str, data: Value) -> Item {
        Item { id: "i".into(), kind: kind.into(), data, device: "PHONE".into(), device_name: Some("Element X Android".into()) }
    }

    fn call(state: &str, extra: Value) -> Item {
        let mut data = json!({"call": "c1", "state": state});
        data.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        item(KIND_CALL, data)
    }

    #[test]
    fn an_announcement_is_the_users_own_relay_event() {
        let et = event_type();
        let event = json!({"type": et, "sender": "@me:x", "content": {"id": "abc", "kind": "call", "device": "D1"}});
        assert_eq!(announcement_in(&event, "@me:x"), Some(Announcement { id: "abc".into(), kind: "call".into(), device: "D1".into() }));
        assert_eq!(announcement_in(&event, "@other:x"), None);
        let other = json!({"type": "m.room_key", "sender": "@me:x", "content": {"id": "abc", "kind": "call"}});
        assert_eq!(announcement_in(&other, "@me:x"), None);
        let no_id = json!({"type": et, "sender": "@me:x", "content": {"kind": "call"}});
        assert_eq!(announcement_in(&no_id, "@me:x"), None);
    }

    #[test]
    fn an_item_is_read_from_the_servers_answer() {
        let body = json!({"id": "abc", "kind": "clipboard", "data": {"text": "hi"}, "device": "D1", "device_name": "Pixel", "ts": 5});
        let parsed = Item::parse("abc", &body).unwrap();
        assert_eq!((parsed.kind.as_str(), parsed.device.as_str()), ("clipboard", "D1"));
        assert_eq!(Item::parse("abc", &json!({"kind": "call", "data": "x", "device": "D"})), None);
        assert_eq!(Item::parse("abc", &json!({"kind": "call", "device": "D"})), None);
    }

    #[test]
    fn the_senders_own_name_wins_and_upstreams_default_is_dropped() {
        assert_eq!(item(KIND_CALL, json!({})).device_label(), None);
        let mut named = item(KIND_CALL, json!({"device_name": "My Phone"}));
        assert_eq!(named.device_label().as_deref(), Some("My Phone"));
        named.data = json!({"device_name": "  "});
        named.device_name = Some("Pixel 8".into());
        assert_eq!(named.device_label().as_deref(), Some("Pixel 8"));
    }

    #[test]
    fn titles_name_the_app_and_the_caller_as_the_phones_do() {
        assert_eq!(call_title(None, Some("Jane"), true), "Jane is calling");
        assert_eq!(call_title(None, None, true), "Incoming call");
        assert_eq!(call_title(None, Some("Jane"), false), "Missed call from Jane");
        assert_eq!(call_title(None, None, false), "Missed call");
        assert_eq!(call_title(Some("Teams"), Some("Jane"), true), "Teams call from Jane");
        assert_eq!(call_title(Some("Teams"), None, true), "Incoming Teams call");
        assert_eq!(call_title(Some("Teams"), Some("Jane"), false), "Missed Teams call from Jane");
        assert_eq!(call_title(Some("Teams"), None, false), "Missed Teams call");
    }

    #[test]
    fn a_ringing_call_shows_with_the_number_and_the_phone() {
        let tracker = CallTracker::default();
        let toast = tracker.toast(&call("ringing", json!({"number": "+61400111222", "name": "Jane", "device_name": "My Phone"}))).unwrap();
        assert_eq!(toast.action, CallAction::Show);
        assert!(toast.ringing);
        assert_eq!(toast.title, "Jane is calling");
        assert_eq!(toast.detail, "+61400111222 \u{b7} On My Phone");
        // No name: the number is the caller and isn't repeated; no device name: "your other phone".
        let other = CallTracker::default();
        let toast = other.toast(&call("ringing", json!({"number": "+61400111222"}))).unwrap();
        assert_eq!((toast.title.as_str(), toast.detail.as_str()), ("+61400111222 is calling", "On your other phone"));
    }

    #[test]
    fn answered_and_ended_take_the_toast_down_and_missed_shows_once() {
        let tracker = CallTracker::default();
        assert_eq!(tracker.toast(&call("answered", json!({}))).unwrap().action, CallAction::Remove);
        // A ringing item fetched after the call was answered is left alone.
        assert_eq!(tracker.toast(&call("ringing", json!({}))), None);
        let missed = CallTracker::default();
        assert!(missed.toast(&call("ringing", json!({"app": "Teams"}))).is_some());
        let shown = missed.toast(&call("missed", json!({"app": "Teams", "name": "Jane"}))).unwrap();
        assert_eq!((shown.action, shown.title.as_str()), (CallAction::Show, "Missed Teams call from Jane"));
        assert_eq!(missed.toast(&call("missed", json!({}))), None);
    }

    #[test]
    fn a_call_item_without_its_id_or_state_is_ignored() {
        let tracker = CallTracker::default();
        assert_eq!(tracker.toast(&item(KIND_CALL, json!({"state": "ringing"}))), None);
        assert_eq!(tracker.toast(&item(KIND_CALL, json!({"call": "c"}))), None);
    }

    #[test]
    fn only_the_newest_finished_calls_are_remembered() {
        let tracker = CallTracker::default();
        for n in 0..=MAX_FINISHED_CALLS {
            tracker.toast(&item(KIND_CALL, json!({"call": format!("c{n}"), "state": "ended"})));
        }
        // The first one was forgotten, the newest hasn't been.
        assert!(tracker.toast(&item(KIND_CALL, json!({"call": "c0", "state": "ringing"}))).is_some());
        assert_eq!(tracker.toast(&item(KIND_CALL, json!({"call": format!("c{MAX_FINISHED_CALLS}"), "state": "ringing"}))), None);
    }

    #[test]
    fn a_copied_text_is_offered_with_its_senders_name_and_a_one_line_preview() {
        let text = format!("  line one\nline two {}", "x".repeat(200));
        let offer = clipboard_offer(&item(KIND_CLIPBOARD, json!({"text": text, "device_name": "My Phone"})), |_| false).unwrap();
        assert_eq!(offer.title, "Clipboard from My Phone");
        assert!(offer.preview.starts_with("line one line two x"));
        assert_eq!(offer.preview.chars().count(), 160);
        assert_eq!(offer.text, text);
        let anonymous = clipboard_offer(&item(KIND_CLIPBOARD, json!({"text": "hi"})), |_| false).unwrap();
        assert_eq!(anonymous.title, "Clipboard from another device");
    }

    #[test]
    fn a_blank_too_long_or_echoed_text_is_not_offered() {
        let offered = |text: &str, synced: bool| clipboard_offer(&item(KIND_CLIPBOARD, json!({"text": text})), |_| synced).is_some();
        assert!(offered("hi", false));
        assert!(!offered("  \n", false));
        assert!(!offered("hi", true));
        assert!(offered(&"a".repeat(MAX_CLIPBOARD_CHARS), false));
        assert!(!offered(&"a".repeat(MAX_CLIPBOARD_CHARS + 1), false));
    }

    #[test]
    fn text_just_sent_or_copied_from_an_offer_is_not_sent_again() {
        let echo = ClipboardEcho::default();
        assert!(echo.should_send("hello"));
        echo.mark_sent("hello");
        assert!(!echo.should_send("hello"));
        assert!(echo.should_send("hello again"));
        echo.mark_received("from the phone");
        assert!(echo.is_already_synced("from the phone"));
        assert!(!echo.should_send("from the phone"));
        assert!(!echo.should_send("   "));
        assert!(!echo.should_send(&"a".repeat(MAX_CLIPBOARD_CHARS + 1)));

        let hash = sha256_hex(b"png-bytes");
        assert!(echo.should_send_hash(9, &hash));
        echo.mark_received_hash(&hash);
        assert!(echo.is_already_synced_hash(&hash));
        assert!(!echo.should_send_hash(9, &hash));
        assert!(!echo.should_send_hash(0, "abc"));
        assert!(!echo.should_send_hash(MAX_CLIPBOARD_BLOB_BYTES + 1, "abc"));
    }

    #[test]
    fn binary_clipboard_items_parse_and_build_offers() {
        let img = item(
            KIND_CLIPBOARD,
            json!({
                "content_type": "image",
                "blob_id": "omniablob0123456789abcdef01234567",
                "mime": "image/png",
                "name": "../weird/shot?.png",
                "size": 12,
                "sha256": "deadbeef",
                "device_name": "My Phone"
            }),
        );
        let meta = clipboard_blob_meta(&img).unwrap();
        assert!(meta.is_image);
        assert_eq!(meta.name, "shot_.png");
        let offer = clipboard_media_offer(&meta, vec![1, 2, 3, 4]).unwrap();
        assert_eq!(offer.title, "Image from My Phone");
        assert!(offer.preview.contains("shot_.png"));
        assert!(matches!(offer.content, ClipboardContent::Image { .. }));

        let file = item(
            KIND_CLIPBOARD,
            json!({
                "content_type": "file",
                "blob_id": "omniablob0123456789abcdef01234567",
                "mime": "application/pdf",
                "name": "report.pdf",
                "size": 2048
            }),
        );
        let meta = clipboard_blob_meta(&file).unwrap();
        assert!(!meta.is_image);
        let offer = clipboard_media_offer(&meta, vec![0; 2048]).unwrap();
        assert_eq!(offer.title, "File from another device");
        assert!(offer.preview.contains("2.0 KB"));
        assert!(matches!(offer.content, ClipboardContent::File { .. }));
    }

    #[test]
    fn custom_size_limit_clamps_and_enforces_bounds() {
        assert_eq!(clamp_blob_limit_bytes(0), 1024 * 1024);
        assert_eq!(clamp_blob_limit_bytes(5), 5 * 1024 * 1024);
        assert_eq!(clamp_blob_limit_bytes(99), 20 * 1024 * 1024);

        let echo = ClipboardEcho::default();
        assert!(echo.should_send_hash_within(500, "h1", 1024));
        assert!(!echo.should_send_hash_within(1025, "h1", 1024));

        let big = item(
            KIND_CLIPBOARD,
            json!({
                "content_type": "file",
                "blob_id": "omniablob0123456789abcdef01234567",
                "mime": "application/pdf",
                "name": "big.pdf",
                "size": 2048
            }),
        );
        assert!(clipboard_blob_meta_within(&big, 1024).is_none());
        let meta = clipboard_blob_meta_within(&big, 4096).unwrap();
        assert!(clipboard_media_offer_within(&meta, vec![1; 2048], 1024).is_none());
        assert!(clipboard_media_offer_within(&meta, vec![1; 2048], 4096).is_some());
    }

    #[test]
    fn pack_paths_as_zip_bundles_multiple_files_and_folders_within_limit() {
        let root = std::env::temp_dir().join(format!("omnia-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = root.join("docs");
        std::fs::create_dir_all(&sub).unwrap();
        let f1 = root.join("hello.txt");
        let f2 = sub.join("nested.txt");
        std::fs::write(&f1, b"hello world ".repeat(50)).unwrap();
        std::fs::write(&f2, b"nested payload").unwrap();

        // Single directory -> named after the folder.
        let (dir_zip, dir_name, dir_count) = pack_paths_as_zip(std::slice::from_ref(&sub), 1024 * 1024).unwrap();
        assert_eq!(dir_name, "docs.zip");
        assert_eq!(dir_count, 1);
        assert_eq!(&dir_zip[0..4], b"PK\x03\x04");
        assert!(dir_zip.windows(b"docs/nested.txt".len()).any(|w| w == b"docs/nested.txt"));

        // Multiple items -> clipboard_N_files.zip containing both entries.
        let (multi_zip, multi_name, multi_count) = pack_paths_as_zip(&[f1.clone(), sub.clone()], 1024 * 1024).unwrap();
        assert_eq!(multi_name, "clipboard_2_files.zip");
        assert_eq!(multi_count, 2);
        assert_eq!(&multi_zip[0..4], b"PK\x03\x04");
        assert!(multi_zip.windows(b"hello.txt".len()).any(|w| w == b"hello.txt"));
        assert!(multi_zip.windows(b"docs/nested.txt".len()).any(|w| w == b"docs/nested.txt"));

        // Tiny limit -> rejected cleanly.
        assert_eq!(pack_paths_as_zip(&[f1, sub], 10), Err(PackError::TooLarge));
        // Nothing there, rather than too large.
        assert_eq!(pack_paths_as_zip(&[root.join("missing.txt")], 1024), Err(PackError::Nothing));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_failed_copy_is_retried_a_few_times_until_a_newer_one() {
        let order = CopyOrder::new();
        let first = order.start();
        assert!(order.is_newest(first));
        let second = order.start();
        assert!(!order.is_newest(first));
        assert!(order.is_newest(second));

        let mut age = Duration::ZERO;
        let mut failures = 1;
        while let Some(delay) = clipboard_retry_delay(failures, age) {
            age += delay;
            failures += 1;
        }
        assert_eq!(failures, 6);
        assert_eq!(age, Duration::from_secs(560));
        // Not after the computer slept.
        assert_eq!(clipboard_retry_delay(1, Duration::from_secs(3600)), None);
        assert_eq!(clipboard_retry_delay(0, Duration::ZERO), None);
    }

    #[test]
    fn clipboard_history_keeps_newest_items_within_capacity() {
        let mut history = ClipboardHistory::new(3);
        assert!(history.is_empty());
        assert_eq!(history.latest(), None);

        let mk_text = |preview: &str, at: u64| RecentClipboardItem {
            id: 0,
            kind: RecentClipboardKind::Text,
            preview: preview.to_owned(),
            device_name: Some("Pixel".to_owned()),
            received_at: at,
            mime: None,
            file_name: None,
            size: None,
            sha256: None,
            auto_copied: true,
            text: Some(preview.to_owned()),
            cache_path: None,
        };
        let mk_image = |name: &str, at: u64| RecentClipboardItem {
            id: 0,
            kind: RecentClipboardKind::Image,
            preview: format!("{name} · 1.0 KB"),
            device_name: Some("Pixel".to_owned()),
            received_at: at,
            mime: Some("image/png".to_owned()),
            file_name: Some(name.to_owned()),
            size: Some(1024),
            sha256: Some("abc".to_owned()),
            auto_copied: false,
            text: None,
            cache_path: Some(PathBuf::from(format!("/tmp/{name}"))),
        };

        let id1 = history.push(mk_text("first", 100));
        let id2 = history.push(mk_image("shot.png", 200));
        let id3 = history.push(mk_text("third", 300));
        assert_eq!(history.len(), 3);
        assert_eq!(history.items().iter().map(|i| i.id).collect::<Vec<_>>(), vec![id3, id2, id1]);
        assert_eq!(history.latest().map(|i| i.id), Some(id3));
        assert_eq!(history.latest_savable().map(|i| i.id), Some(id2));

        // Fourth item evicts the oldest (id1).
        let id4 = history.push(mk_text("fourth", 400));
        assert_eq!(history.len(), 3);
        assert_eq!(history.get(id1), None);
        assert_eq!(history.get(id2).and_then(|i| i.file_name).as_deref(), Some("shot.png"));
        assert_eq!(history.items().iter().map(|i| i.id).collect::<Vec<_>>(), vec![id4, id3, id2]);
        assert_eq!(history.latest_savable().map(|i| i.id), Some(id2));

        history.clear();
        assert!(history.is_empty());
        assert_eq!(history.latest(), None);
        assert_eq!(history.latest_savable(), None);
    }

    fn chat_row(room_id: &str, name: &str, heroes: &[&str], is_dm: bool, latest_message: i64) -> ChatRow {
        ChatRow {
            id: room_id.to_owned(),
            room_id: room_id.to_owned(),
            name: name.to_owned(),
            heroes: heroes.iter().map(|h| (*h).to_owned()).collect(),
            is_dm,
            is_person: is_dm,
            latest_message: Some(latest_message),
            ..ChatRow::default()
        }
    }

    #[test]
    fn resolve_call_room_prefers_phone_over_name_and_dm_over_group() {
        let rows = vec![
            chat_row("!group:x", "Jane Smith", &[], false, 500),
            chat_row("!dm-name:x", "Jane Smith", &["@telegram_1:x"], true, 200),
            chat_row("!dm-phone:x", "Mum", &["@whatsapp_61400111222:x"], true, 100),
        ];
        let merged = MergedChats::default();
        let overrides = ChatOverrides::default();

        // Phone match beats name match even when the name-matched chat is newer.
        assert_eq!(
            resolve_call_room(Some("0400 111 222"), Some("Jane Smith"), &rows, &merged, &overrides).as_deref(),
            Some("!dm-phone:x")
        );
        // Name match prefers DM over group even when the group has newer activity.
        assert_eq!(
            resolve_call_room(None, Some("jane smith (Mobile)"), &rows, &merged, &overrides).as_deref(),
            Some("!dm-name:x")
        );
        // Unknown caller returns None.
        assert_eq!(
            resolve_call_room(Some("+61499999999"), Some("Someone Else"), &rows, &merged, &overrides),
            None
        );
    }

    #[test]
    fn resolve_call_room_resolves_merged_chat_main_room_and_overrides() {
        let rows = vec![
            chat_row("!main:x", "Telegram Jane", &["@telegram_2:x"], true, 300),
            chat_row("!wa-sub:x", "+61 400 222 333", &["@whatsapp_61400222333:x"], true, 100),
        ];
        let mut merged = MergedChats::default();
        merged.merge("!main:x", "!wa-sub:x");
        let mut overrides = ChatOverrides::default();
        overrides.set_name("!main:x", Some("Jane Custom"));

        // Phone match on merged sub-room resolves to the merged chat's main room.
        assert_eq!(
            resolve_call_room(Some("0400 222 333"), None, &rows, &merged, &overrides).as_deref(),
            Some("!main:x")
        );
        // Overridden chat name on main room matches caller name.
        assert_eq!(
            resolve_call_room(None, Some("Jane Custom"), &rows, &merged, &overrides).as_deref(),
            Some("!main:x")
        );
    }
}
