//! Clipboard sync's watcher: text, images, files, and folders copied on this computer go to the user's other devices
//! through the device relay (`omnia_core::omnia::relay`) when Clipboard sync and Send are on. Content another program
//! marked as private (a password manager's) is never sent, where the system says so: Windows' clipboard formats
//! (`omnia_os::clipboard`), and the `x-kde-passwordManagerHint` target Linux password managers offer.
//!
//! Windows and macOS have no call for "the clipboard changed" without a window of our own to receive it, so a thread
//! looks at the system's change counter twice a second (reading nothing until it moves), and sleeps outright while
//! Clipboard Sync or Send is off ([`set_polling_active`]). On Linux, native Wayland sessions
//! (including Hyprland/Omarchy) use event-driven `wl-paste --watch` (with polling fallback), run only while Clipboard
//! Sync and Send are on, and X11/XWayland or environments without `wl-paste` use GTK's `owner-change`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "linux")]
use omnia_core::omnia::relay::sha256_hex;
use omnia_core::omnia::relay::{
    CopyOrder, MAX_BUNDLE_FILES, MAX_CLIPBOARD_CHARS, PackError, clipboard_retry_delay, format_size, pack_paths_as_zip,
};
use omnia_core::Omnia;
use omnia_core::server::is_temporary;
use tauri::{AppHandle, Manager};

use crate::AppState;
use crate::desktop::Desktop;

/// The watcher is started once, with the first session.
static STARTED: AtomicBool = AtomicBool::new(false);
/// Epoch milliseconds of the last incoming clipboard write on this computer, used to suppress echo loops when the OS
/// re-encodes an image (e.g. JPEG -> RGBA -> PNG on Windows/GTK) into different bytes with a new SHA-256.
static LAST_RECEIVED_AT_MS: AtomicU64 = AtomicU64::new(0);
const RECEIVE_ECHO_COOLDOWN_MS: u64 = 2_500;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Records that we just wrote an incoming clipboard item locally so the OS watcher ignores the immediate change event.
pub fn suppress_echo_briefly() {
    LAST_RECEIVED_AT_MS.store(now_ms(), Ordering::Relaxed);
}

fn is_within_receive_cooldown() -> bool {
    let last = LAST_RECEIVED_AT_MS.load(Ordering::Relaxed);
    last > 0 && now_ms().saturating_sub(last) < RECEIVE_ECHO_COOLDOWN_MS
}

/// Whether the polling watcher (Windows, macOS) should look at the clipboard, and the condition it sleeps on while not.
struct PollGate {
    active: Mutex<bool>,
    wake: Condvar,
}

impl PollGate {
    const fn new() -> Self {
        Self { active: Mutex::new(false), wake: Condvar::new() }
    }

    fn set(&self, active: bool) {
        *self.active.lock().unwrap_or_else(|e| e.into_inner()) = active;
        if active {
            self.wake.notify_all();
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    fn is_active(&self) -> bool {
        *self.active.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Returns at once while active; otherwise sleeps until [`PollGate::set`] turns it on. Returns whether it slept,
    /// so the caller can forget what was copied in the meantime.
    fn wait_until_active(&self) -> bool {
        let mut active = self.active.lock().unwrap_or_else(|e| e.into_inner());
        if *active {
            return false;
        }
        while !*active {
            active = self.wake.wait(active).unwrap_or_else(|e| e.into_inner());
        }
        true
    }
}

static POLLING: PollGate = PollGate::new();

/// Wakes (`true`) or parks (`false`) the clipboard watcher: it only needs to run while Clipboard Sync and Send are both
/// on. Call whenever either changes. On Windows and macOS it parks the polling thread; on native Wayland it also ends
/// the `wl-paste --watch` process, so none runs while sharing is off, and starts a new one when it's turned on again.
pub fn set_polling_active(active: bool) {
    POLLING.set(active);
    #[cfg(target_os = "linux")]
    if !active {
        WAYLAND_WATCH.stop();
    }
}

/// Ends the clipboard watcher's helper process (Linux's `wl-paste --watch`) as omnia quits.
pub fn shutdown() {
    POLLING.set(false);
    #[cfg(target_os = "linux")]
    WAYLAND_WATCH.stop();
}

/// The running `wl-paste --watch` process, so turning Send Clipboard or Clipboard Sync off (or quitting) can end it.
#[cfg(target_os = "linux")]
struct WaylandWatch {
    pid: Mutex<Option<u32>>,
}

#[cfg(target_os = "linux")]
impl WaylandWatch {
    /// Keeps `pid` as the running watcher, unless sharing was turned off since it was spawned: then it's ended at once.
    /// Checked under the same lock [`WaylandWatch::stop`] takes, so a watcher can't outlive the setting.
    fn adopt(&self, pid: u32) -> bool {
        let mut slot = self.pid.lock().unwrap_or_else(|e| e.into_inner());
        if POLLING.is_active() {
            *slot = Some(pid);
            true
        } else {
            terminate(pid);
            false
        }
    }

    /// Forgets `pid` once it has exited (and been reaped), so a later stop can't signal a reused PID.
    fn release(&self, pid: u32) {
        let mut slot = self.pid.lock().unwrap_or_else(|e| e.into_inner());
        if *slot == Some(pid) {
            *slot = None;
        }
    }

    fn stop(&self) {
        if let Some(pid) = self.pid.lock().unwrap_or_else(|e| e.into_inner()).take() {
            terminate(pid);
        }
    }
}

#[cfg(target_os = "linux")]
fn terminate(pid: u32) {
    if let Ok(pid) = libc::pid_t::try_from(pid) {
        // SAFETY: plain syscall; the PID is our own unreaped child's (it's released only after `wait`).
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }
}

#[cfg(target_os = "linux")]
static WAYLAND_WATCH: WaylandWatch = WaylandWatch { pid: Mutex::new(None) };

/// Starts watching the clipboard (what it does depends on the setting each time it changes).
pub fn start(app: &AppHandle) {
    if STARTED.swap(true, Ordering::Relaxed) {
        return;
    }
    #[cfg(any(windows, target_os = "macos"))]
    watch_polling(app.clone());
    #[cfg(target_os = "linux")]
    watch_linux(app);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let _ = app;
}

/// The order of the copies made here and received from other devices.
static COPIES: CopyOrder = CopyOrder::new();

/// An item came from another device: a copy that couldn't be sent yet is older, and isn't tried again.
pub fn newer_item_received() {
    COPIES.start();
}

/// A copy to send to the other devices.
enum Outgoing {
    Text(String),
    Binary { is_image: bool, bytes: Vec<u8>, mime: String, name: String, file_count: Option<usize> },
}

impl Outgoing {
    fn kind(&self) -> &'static str {
        match self {
            Self::Text(_) => "text",
            Self::Binary { is_image: true, .. } => "image",
            Self::Binary { .. } => "file",
        }
    }

    /// What Settings shows once it's sent.
    fn label(&self) -> String {
        match self {
            Self::Text(text) => text.trim().replace('\n', " ").chars().take(80).collect(),
            Self::Binary { name, bytes, .. } => format!("{name} \u{b7} {}", format_size(bytes.len())),
        }
    }

    async fn send(&self, omnia: &Omnia) -> anyhow::Result<bool> {
        match self {
            Self::Text(text) => omnia.send_clipboard(text).await,
            Self::Binary { is_image: true, bytes, mime, name, .. } => omnia.send_clipboard_image(bytes.clone(), mime, name).await,
            Self::Binary { bytes, mime, name, file_count, .. } => omnia.send_clipboard_file(bytes.clone(), mime, name, *file_count).await,
        }
    }
}

/// Sends `copy`. While the server can't be reached it's tried again for a few minutes ([`clipboard_retry_delay`]), unless
/// there's a newer copy by then or sending was turned off (the core then leaves it alone).
fn send(app: &AppHandle, copy: Outgoing) {
    let number = COPIES.start();
    let copied_at = now_ms();
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut failures = 0;
        loop {
            let Some(omnia) = app.state::<AppState>().omnia.read().await.clone() else { return };
            let error = match copy.send(&omnia).await {
                Ok(sent) => {
                    if sent {
                        crate::desktop::record_clipboard_sent(&app, copy.label());
                    }
                    return;
                }
                Err(e) => e,
            };
            drop(omnia);
            failures += 1;
            // The content itself is never logged.
            tracing::warn!("Couldn't share the copied {} (try {failures}): {error:#}", copy.kind());
            let delay = if is_temporary(&error) {
                clipboard_retry_delay(failures, Duration::from_millis(now_ms().saturating_sub(copied_at)))
            } else {
                None
            };
            if failures == 1 {
                let again = if delay.is_some() { " Trying again for a few minutes." } else { "" };
                crate::desktop::notify_clipboard_error(&app, &format!("Couldn't send copied {} to your other devices.{again}", copy.kind()));
            }
            let Some(delay) = delay else { return };
            tokio::time::sleep(delay).await;
            // The computer may have slept meanwhile.
            let too_old = clipboard_retry_delay(1, Duration::from_millis(now_ms().saturating_sub(copied_at))).is_none();
            if too_old || !COPIES.is_newest(number) {
                return;
            }
        }
    });
}

/// Sends `text`, just copied here, to the other devices if Clipboard sync + Send are on.
fn send_text(app: &AppHandle, text: String) {
    let settings = app.state::<Desktop>().settings();
    if !settings.clipboard_sync || !settings.clipboard_send || text.trim().is_empty() {
        return;
    }
    if text.chars().count() > MAX_CLIPBOARD_CHARS {
        COPIES.start();
        crate::desktop::notify_clipboard_error(app, "The copied text is too long to sync (100,000 character limit).");
        return;
    }
    send(app, Outgoing::Text(text));
}

/// Sends an image (`is_image = true`) or file/bundle (`is_image = false`), just copied here, to the other devices.
fn send_binary(app: &AppHandle, is_image: bool, bytes: Vec<u8>, mime: String, name: String, file_count: Option<usize>) {
    let settings = app.state::<Desktop>().settings();
    let allowed = if is_image { settings.clipboard_images } else { settings.clipboard_files };
    if !settings.clipboard_sync || !settings.clipboard_send || !allowed || bytes.is_empty() {
        return;
    }
    if bytes.len() > settings.max_blob_bytes() {
        cannot_send(app, is_image, PackError::TooLarge);
        return;
    }
    send(app, Outgoing::Binary { is_image, bytes, mime, name, file_count });
}

/// Says why a copied image or file isn't sent, if that kind is synced at all.
fn cannot_send(app: &AppHandle, is_image: bool, why: PackError) {
    let settings = app.state::<Desktop>().settings();
    let allowed = if is_image { settings.clipboard_images } else { settings.clipboard_files };
    if !settings.clipboard_sync || !settings.clipboard_send || !allowed {
        return;
    }
    let detail = match why {
        PackError::Nothing => return,
        PackError::TooLarge => {
            let what = if is_image { "image is" } else { "files are" };
            format!("The copied {what} too large to sync ({} MB limit).", settings.max_blob_bytes() / (1024 * 1024))
        }
        PackError::TooManyFiles => format!("Too many files to sync at once ({MAX_BUNDLE_FILES} file limit)."),
    };
    COPIES.start();
    crate::desktop::notify_clipboard_error(app, &detail);
}

/// Reads and sends copied files, or says why they can't be sent.
fn send_paths(app: &AppHandle, paths: &[PathBuf], max_bytes: usize) {
    match read_paths_for_relay(paths, max_bytes) {
        Ok(file) => send_binary(app, file.is_image, file.bytes, file.mime, file.name, file.file_count),
        Err((is_image, why)) => cannot_send(app, is_image, why),
    }
}

/// Prepared file or zipped multi-file/folder bundle ready for relay upload.
struct PreparedFile {
    bytes: Vec<u8>,
    mime: String,
    name: String,
    is_image: bool,
    file_count: Option<usize>,
}

/// Reads a single regular file within `max_bytes`, or zips multiple files and/or directories into a `.zip` bundle. The error
/// says whether it's an image, and why it can't be sent.
fn read_paths_for_relay(paths: &[PathBuf], max_bytes: usize) -> Result<PreparedFile, (bool, PackError)> {
    if let [path] = paths
        && let Ok(meta) = std::fs::symlink_metadata(path)
        && meta.is_file()
    {
        let mime = mime_for_path(path).to_owned();
        let is_image = mime.starts_with("image/") && mime != "image/svg+xml";
        if meta.len() > max_bytes as u64 {
            return Err((is_image, PackError::TooLarge));
        }
        let nothing = (is_image, PackError::Nothing);
        let name = path.file_name().ok_or(nothing)?.to_string_lossy().into_owned();
        let bytes = std::fs::read(path).map_err(|_| nothing)?;
        if bytes.is_empty() {
            return Err(nothing);
        }
        if bytes.len() > max_bytes {
            return Err((is_image, PackError::TooLarge));
        }
        return Ok(PreparedFile { bytes, mime, name, is_image, file_count: None });
    }
    let (bytes, name, count) = pack_paths_as_zip(paths, max_bytes).map_err(|why| (false, why))?;
    Ok(PreparedFile { bytes, mime: "application/zip".to_owned(), name, is_image: false, file_count: Some(count) })
}

#[cfg(target_os = "linux")]
fn is_sensitive_linux_mime(mime: &str) -> bool {
    let lower = mime.to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "x-kde-passwordmanagerhint"
            | "application/x-keepassxc-sensitive"
            | "application/x-keepass-sensitive"
            | "org.freedesktop.secret"
    ) || lower.contains("passwordmanagerhint")
}

/// Parses a `text/uri-list` payload into local filesystem paths (ignoring comment lines and non-file URIs).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn parse_uri_list(raw: &str) -> Vec<PathBuf> {
    raw.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| url::Url::parse(line).ok().and_then(|u| u.to_file_path().ok()))
        .collect()
}

fn mime_for_path(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        Some("bmp") => "image/bmp",
        Some("svg") => "image/svg+xml",
        Some("pdf") => "application/pdf",
        Some("txt" | "log" | "md") => "text/plain",
        Some("json") => "application/json",
        Some("zip") => "application/zip",
        Some("mp4") => "video/mp4",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

/// Reads the clipboard with `read` only if it is still the copy numbered `expected` ([`omnia_os::clipboard::change_count`])
/// and isn't private, before and after the read. Each check opens the clipboard on its own, so a password copied
/// between them (or a marker added while the content was read) would otherwise slip through: a read that saw the
/// counter move, or private content at either end, is thrown away (`None`). The caller sees the new copy next time.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn read_unchanged<T>(
    expected: Option<u32>,
    change_count: impl Fn() -> Option<u32>,
    is_sensitive: impl Fn() -> bool,
    read: impl FnOnce() -> Option<T>,
) -> Option<T> {
    // No counter: nothing to tie the read to.
    expected?;
    if change_count() != expected || is_sensitive() {
        return None;
    }
    let value = read()?;
    if change_count() != expected || is_sensitive() {
        return None;
    }
    Some(value)
}

/// What one look at the clipboard found to send, read while it was checked (see [`read_unchanged`]).
#[cfg(any(windows, target_os = "macos"))]
enum Copied {
    Files(Vec<PathBuf>),
    /// Exactly as the copying app stored it (macOS).
    #[cfg_attr(windows, allow(dead_code))]
    EncodedImage(Vec<u8>, String, String),
    /// Decoded pixels, and the text also offered, sent instead if the picture can't be.
    RgbaImage(arboard::ImageData<'static>, Option<String>),
    Text(String),
}

#[cfg(any(windows, target_os = "macos"))]
fn watch_polling(app: AppHandle) {
    use image::ImageEncoder;

    std::thread::spawn(move || {
        // What was on the clipboard before omnia started isn't sent.
        let mut last = omnia_os::clipboard::change_count();
        loop {
            if POLLING.wait_until_active() {
                // What was copied while Clipboard Sync or Send was off isn't sent either.
                last = omnia_os::clipboard::change_count();
            }
            std::thread::sleep(std::time::Duration::from_millis(500));
            let now = omnia_os::clipboard::change_count();
            if now == last {
                continue;
            }
            last = now;
            let settings = app.state::<Desktop>().settings();
            if !settings.clipboard_sync || !settings.clipboard_send {
                continue;
            }
            let max_bytes = settings.max_blob_bytes();
            // Images can change SHA-256 across OS RGBA->PNG re-encoding, so suppress only raw-image echoes during cooldown.
            let want_image = settings.clipboard_images && !is_within_receive_cooldown();
            let want_files = settings.clipboard_files || settings.clipboard_images;
            let copied = read_unchanged(now, omnia_os::clipboard::change_count, omnia_os::clipboard::is_sensitive, || {
                // Copied files: sent as files or not at all. Finder (and Explorer) also offer the file's name as plain
                // text, which mustn't go out as copied text when file syncing is off.
                if omnia_os::clipboard::has_files() {
                    return want_files.then(|| Copied::Files(omnia_os::clipboard::read_files()));
                }
                // macOS: the PNG or JPEG exactly as the copying app put it there, without decoding and re-encoding.
                #[cfg(target_os = "macos")]
                if want_image && let Some((bytes, mime, name)) = omnia_os::clipboard::read_image(max_bytes) {
                    return Some(Copied::EncodedImage(bytes, mime, name));
                }
                let mut clipboard = arboard::Clipboard::new().ok()?;
                if want_image && let Ok(img) = clipboard.get_image() {
                    return Some(Copied::RgbaImage(img, clipboard.get_text().ok()));
                }
                // Text is exact-deduped by ClipboardEcho, so user copies immediately after receiving still sync.
                clipboard.get_text().ok().map(Copied::Text)
            });
            match copied {
                None => {}
                Some(Copied::Files(files)) => send_paths(&app, &files, max_bytes),
                Some(Copied::EncodedImage(bytes, mime, name)) => send_binary(&app, true, bytes, mime, name, None),
                Some(Copied::RgbaImage(img, text)) => {
                    let mut png = Vec::new();
                    let encoded = image::codecs::png::PngEncoder::new(&mut png)
                        .write_image(&img.bytes, img.width as u32, img.height as u32, image::ExtendedColorType::Rgba8)
                        .is_ok();
                    if encoded && png.len() <= max_bytes {
                        send_binary(&app, true, png, "image/png".to_owned(), "clipboard.png".to_owned(), None);
                    } else if let Some(text) = text.filter(|t| !t.trim().is_empty()) {
                        send_text(&app, text);
                    } else if encoded {
                        cannot_send(&app, true, PackError::TooLarge);
                    }
                }
                Some(Copied::Text(text)) => send_text(&app, text),
            }
        }
    });
}

#[cfg(target_os = "linux")]
fn watch_linux(app: &AppHandle) {
    if is_wayland_with_wl_paste() {
        watch_wayland(app.clone());
        return;
    }
    watch_linux_gtk(app);
}

#[cfg(target_os = "linux")]
fn is_wayland_with_wl_paste() -> bool {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return false;
    }
    std::process::Command::new("wl-paste")
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(target_os = "linux")]
fn watch_wayland(app: AppHandle) {
    use std::io::{BufRead, BufReader};
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    tracing::info!("Clipboard sync: using native Wayland wl-paste watcher");
    std::thread::spawn(move || {
        let mut last_hash = None;
        let mut seeded = false;
        // Once `--watch` is found not to work, polled instead (only while sharing is on).
        let mut polling = false;
        loop {
            // No `wl-paste` runs at all while Clipboard Sync or Send Clipboard is off.
            let slept = POLLING.wait_until_active();
            if slept || !seeded {
                // What was on the clipboard before (at startup, or copied while sharing was off) isn't sent.
                last_hash = read_wayland_hash(app.state::<Desktop>().settings().max_blob_bytes());
                seeded = true;
            }
            if polling {
                std::thread::sleep(Duration::from_millis(1500));
                if POLLING.is_active() {
                    poll_wayland_once(&app, &mut last_hash);
                }
                continue;
            }
            let started = Instant::now();
            let mut cmd = Command::new("wl-paste");
            cmd.args(["--watch", "sh", "-c", "printf 'change\\n'"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null());
            // Ensure the kernel terminates `wl-paste --watch` automatically if omnia exits.
            unsafe {
                cmd.pre_exec(|| {
                    libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                    Ok(())
                });
            }
            match cmd.spawn() {
                Ok(mut proc) => {
                    let pid = proc.id();
                    if WAYLAND_WATCH.adopt(pid)
                        && let Some(stdout) = proc.stdout.take()
                    {
                        let reader = BufReader::new(stdout);
                        for line in reader.lines() {
                            if line.is_err() {
                                break;
                            }
                            poll_wayland_once(&app, &mut last_hash);
                        }
                    }
                    let _ = proc.kill();
                    let _ = proc.wait();
                    WAYLAND_WATCH.release(pid);
                }
                Err(e) => {
                    tracing::warn!("wl-paste --watch failed ({e}); falling back to polling");
                }
            }
            if !POLLING.is_active() {
                // Ended because sharing was turned off: wait for it to be turned on again.
                continue;
            }
            // If `--watch` exited almost immediately (compositor lacks data-control watch), poll wl-paste instead.
            if started.elapsed() < Duration::from_secs(2) {
                tracing::info!("Clipboard sync: wl-paste --watch unsupported; polling wl-paste every 1.5s");
                polling = true;
                continue;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

#[cfg(target_os = "linux")]
fn wl_paste_types() -> Vec<String> {
    let Ok(out) = std::process::Command::new("wl-paste").arg("--list-types").output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&out.stdout).lines().map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()).collect()
}

/// How much copied text is read: four bytes (the most UTF-8 uses) for each character of the longest text sent, so a text
/// over this is always over that limit too.
#[cfg(target_os = "linux")]
const MAX_WAYLAND_TEXT_BYTES: usize = MAX_CLIPBOARD_CHARS * 4;

/// What `wl-paste` gave: all of it, or only its start when it's over the limit (enough to tell it from another copy).
#[cfg(target_os = "linux")]
struct Pasted {
    bytes: Vec<u8>,
    too_large: bool,
}

#[cfg(target_os = "linux")]
fn wl_paste(mime: Option<&str>, max_bytes: usize) -> Option<Pasted> {
    use std::io::Read;
    use std::process::{Command, Stdio};

    let mut cmd = Command::new("wl-paste");
    cmd.arg("--no-newline");
    if let Some(m) = mime {
        cmd.args(["--type", m]);
    }
    let mut child = cmd.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let mut buf = Vec::new();
    let limit = max_bytes.saturating_add(1) as u64;
    if stdout.by_ref().take(limit).read_to_end(&mut buf).is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    if buf.len() > max_bytes {
        let _ = child.kill();
        let _ = child.wait();
        return Some(Pasted { bytes: buf, too_large: true });
    }
    let status = child.wait().ok()?;
    if !status.success() || buf.is_empty() {
        return None;
    }
    Some(Pasted { bytes: buf, too_large: false })
}

#[cfg(target_os = "linux")]
fn read_wayland_hash(max_bytes: usize) -> Option<String> {
    let types = wl_paste_types();
    if types.iter().any(|t| is_sensitive_linux_mime(t)) {
        return None;
    }
    if types.iter().any(|t| t == "text/uri-list")
        && let Some(raw) = wl_paste(Some("text/uri-list"), 256 * 1024)
    {
        return Some(sha256_hex(&raw.bytes));
    }
    for mime in ["image/png", "image/jpeg", "image/webp", "image/gif", "image/bmp"] {
        if types.iter().any(|t| t == mime)
            && let Some(raw) = wl_paste(Some(mime), max_bytes)
        {
            return Some(sha256_hex(&raw.bytes));
        }
    }
    wl_paste(None, MAX_WAYLAND_TEXT_BYTES).map(|raw| sha256_hex(&raw.bytes))
}

#[cfg(target_os = "linux")]
fn poll_wayland_once(app: &AppHandle, last_hash: &mut Option<String>) {
    let settings = app.state::<Desktop>().settings();
    if !settings.clipboard_sync || !settings.clipboard_send {
        return;
    }
    let types = wl_paste_types();
    if types.is_empty() || types.iter().any(|t| is_sensitive_linux_mime(t)) {
        return;
    }
    let max_bytes = settings.max_blob_bytes();
    if types.iter().any(|t| t == "text/uri-list") {
        if !settings.clipboard_files && !settings.clipboard_images {
            return;
        }
        if let Some(raw) = wl_paste(Some("text/uri-list"), 256 * 1024) {
            let hash = sha256_hex(&raw.bytes);
            if last_hash.as_deref() == Some(hash.as_str()) {
                return;
            }
            *last_hash = Some(hash);
            let paths = parse_uri_list(&String::from_utf8_lossy(&raw.bytes));
            send_paths(app, &paths, max_bytes);
        }
        return;
    }
    let image_match = [
        ("image/png", "png"),
        ("image/jpeg", "jpg"),
        ("image/webp", "webp"),
        ("image/gif", "gif"),
        ("image/bmp", "bmp"),
    ]
    .into_iter()
    .find(|(mime, _)| types.iter().any(|t| t == mime));
    let text_mime = ["text/plain;charset=utf-8", "text/plain", "UTF8_STRING", "TEXT"]
        .into_iter()
        .find(|m| types.iter().any(|t| t == m));
    if let Some((mime, ext)) = image_match {
        if is_within_receive_cooldown() {
            return;
        }
        if settings.clipboard_images
            && let Some(image) = wl_paste(Some(mime), max_bytes)
            // Too large: the text offered with it, if any, is sent instead.
            && !(image.too_large && text_mime.is_some())
        {
            let hash = sha256_hex(&image.bytes);
            if last_hash.as_deref() == Some(hash.as_str()) {
                return;
            }
            *last_hash = Some(hash);
            if image.too_large {
                cannot_send(app, true, PackError::TooLarge);
            } else {
                send_binary(app, true, image.bytes, mime.to_owned(), format!("clipboard.{ext}"), None);
            }
            return;
        }
        // If images are off and there's no plain text offer alongside the image, don't pull raw image bytes via wl-paste.
        if text_mime.is_none() {
            return;
        }
    }
    if let Some(mime) = text_mime
        && let Some(raw) = wl_paste(Some(mime), MAX_WAYLAND_TEXT_BYTES)
    {
        let hash = sha256_hex(&raw.bytes);
        if last_hash.as_deref() == Some(hash.as_str()) {
            return;
        }
        *last_hash = Some(hash);
        // Cut where the limit fell, which may be inside a character; still too long to send, which `send_text` says.
        if raw.too_large {
            send_text(app, String::from_utf8_lossy(&raw.bytes).into_owned());
        } else if let Ok(text) = String::from_utf8(raw.bytes) {
            send_text(app, text);
        }
    }
}

#[cfg(target_os = "linux")]
fn watch_linux_gtk(app: &AppHandle) {
    use gtk::glib::prelude::ObjectExt;

    let app = app.clone();
    let on_main = app.clone();
    if let Err(e) = on_main.run_on_main_thread(move || {
        let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
        // gtk-rs doesn't wrap the signal's event argument, so it's connected by name.
        clipboard.connect_local("owner-change", false, move |_| {
            let settings = app.state::<Desktop>().settings();
            if !settings.clipboard_sync || !settings.clipboard_send {
                return None;
            }
            let app = app.clone();
            let max_bytes = settings.max_blob_bytes();
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            // Asks the program that owns the clipboard what it offers (a moment's wait in GTK's own loop).
            let targets = clipboard.wait_for_targets().unwrap_or_default();
            let private = targets.iter().any(|target| is_sensitive_linux_mime(target.name().as_str()));
            if private {
                return None;
            }
            if (settings.clipboard_files || settings.clipboard_images) && targets.iter().any(|t| t.name() == "text/uri-list") {
                let paths: Vec<PathBuf> = clipboard
                    .wait_for_uris()
                    .into_iter()
                    .filter_map(|u| url::Url::parse(u.as_str()).ok().and_then(|p| p.to_file_path().ok()))
                    .collect();
                if !paths.is_empty() {
                    let app_bg = app.clone();
                    std::thread::spawn(move || {
                        send_paths(&app_bg, &paths, max_bytes);
                    });
                    return None;
                }
            }
            let mut image_too_large = false;
            if settings.clipboard_images && !is_within_receive_cooldown() {
                let has_image = targets.iter().any(|t| {
                    matches!(t.name().as_str(), "image/png" | "image/jpeg" | "image/webp" | "image/bmp" | "image/gif")
                });
                if has_image {
                    if let Some(data) = clipboard.wait_for_contents(&gtk::gdk::Atom::intern("image/png")) {
                        let bytes = data.data();
                        if !bytes.is_empty() && bytes.len() <= max_bytes {
                            send_binary(&app, true, bytes, "image/png".to_owned(), "clipboard.png".to_owned(), None);
                            return None;
                        }
                    }
                    if let Some(pixbuf) = clipboard.wait_for_image()
                        && let Ok(bytes) = pixbuf.save_to_bufferv("png", &[])
                    {
                        if bytes.len() <= max_bytes {
                            send_binary(&app, true, bytes, "image/png".to_owned(), "clipboard.png".to_owned(), None);
                            return None;
                        }
                        image_too_large = true;
                    }
                }
            }
            clipboard.request_text(move |_, text| {
                if let Some(text) = text {
                    send_text(&app, text.to_owned());
                } else if image_too_large {
                    cannot_send(&app, true, PackError::TooLarge);
                }
            });
            None
        });
    }) {
        tracing::warn!("Couldn't watch the clipboard: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poll_gate_passes_while_active_and_sleeps_until_woken_otherwise() {
        use std::sync::Arc;
        use std::sync::mpsc;
        use std::time::Duration;

        let gate = Arc::new(PollGate::new());
        gate.set(true);
        assert!(!gate.wait_until_active(), "an active gate doesn't sleep");

        gate.set(false);
        let (tx, rx) = mpsc::channel();
        let waiter = {
            let gate = gate.clone();
            std::thread::spawn(move || tx.send(gate.wait_until_active()).unwrap())
        };
        assert!(rx.recv_timeout(Duration::from_millis(150)).is_err(), "a parked gate waits");
        gate.set(false);
        assert!(rx.recv_timeout(Duration::from_millis(100)).is_err(), "turning it off again doesn't wake it");
        gate.set(true);
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true), "turning it on wakes it and says it slept");
        waiter.join().unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn wayland_watcher_process_is_ended_when_sharing_turns_off() {
        use std::os::unix::process::ExitStatusExt;
        use std::process::Command;

        // Spawned while sharing is off: ended at once, never kept.
        POLLING.set(false);
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(!WAYLAND_WATCH.adopt(child.id()));
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
        WAYLAND_WATCH.release(child.id());

        // Kept while sharing is on, ended when it's turned off.
        POLLING.set(true);
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(WAYLAND_WATCH.adopt(child.id()));
        set_polling_active(false);
        assert_eq!(child.wait().unwrap().signal(), Some(libc::SIGTERM));
        WAYLAND_WATCH.release(child.id());
        assert!(WAYLAND_WATCH.pid.lock().unwrap().is_none());
    }

    #[test]
    fn a_read_is_kept_only_if_the_clipboard_stayed_the_same_and_public() {
        use std::cell::Cell;

        // Unchanged and public: kept.
        assert_eq!(read_unchanged(Some(7), || Some(7), || false, || Some("text")), Some("text"));
        // No counter: nothing read.
        let read = Cell::new(false);
        assert_eq!(
            read_unchanged(None, || None, || false, || {
                read.set(true);
                Some("text")
            }),
            None
        );
        assert!(!read.get());
        // Moved before the read (a newer copy): not read at all.
        let read = Cell::new(false);
        assert_eq!(
            read_unchanged(Some(7), || Some(8), || false, || {
                read.set(true);
                Some("text")
            }),
            None
        );
        assert!(!read.get());
        // Private from the start: not read.
        let read = Cell::new(false);
        assert_eq!(
            read_unchanged(Some(7), || Some(7), || true, || {
                read.set(true);
                Some("text")
            }),
            None
        );
        assert!(!read.get());
        // A password copied while the read ran: the counter moved, so the read is thrown away.
        let count = Cell::new(7);
        assert_eq!(
            read_unchanged(Some(7), || Some(count.get()), || false, || {
                count.set(8);
                Some("password")
            }),
            None
        );
        // Marked private (or the marker couldn't be read: fail closed) only after the read: thrown away.
        let private = Cell::new(false);
        assert_eq!(
            read_unchanged(Some(7), || Some(7), || private.get(), || {
                private.set(true);
                Some("password")
            }),
            None
        );
        // A read that found nothing.
        assert_eq!(read_unchanged::<&str>(Some(7), || Some(7), || false, || None), None);
    }

    #[test]
    fn copied_files_over_the_limit_say_so() {
        let root = std::env::temp_dir().join(format!("omnia-relay-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let photo = root.join("photo.png");
        let empty = root.join("empty.txt");
        // Not compressible, so the bundle is over the limit too.
        let noise: Vec<u8> = (0..4096u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        std::fs::write(&photo, &noise).unwrap();
        std::fs::write(&empty, b"").unwrap();
        let why = |paths: &[PathBuf], max: usize| read_paths_for_relay(paths, max).err();

        assert_eq!(why(std::slice::from_ref(&photo), 100), Some((true, PackError::TooLarge)));
        assert_eq!(why(&[photo.clone(), empty.clone()], 100), Some((false, PackError::TooLarge)));
        assert_eq!(why(&[empty], 100), Some((false, PackError::Nothing)));
        assert_eq!(why(&[root.join("missing.txt")], 100), Some((false, PackError::Nothing)));
        assert_eq!(why(&[photo], 8192), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn parse_uri_list_ignores_comments_and_extracts_local_paths() {
        let raw = "# comment\r\nfile:///tmp/hello%20world.txt\r\nhttps://example.com/x\nfile:///tmp/second.png\n";
        let paths = parse_uri_list(raw);
        assert_eq!(paths, vec![PathBuf::from("/tmp/hello world.txt"), PathBuf::from("/tmp/second.png")]);
    }
}
