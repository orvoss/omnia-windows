//! Bug and crash reports, sent to omnia's own server (`<homeserver>/_omnia/rageshake/api/submit`, omnia-server's
//! `rageshake` service) in the rageshake protocol, never to Element: text fields plus the recent logs gzipped as
//! `compressed-log`. Like the phone's (whose app name is `omnia-android`), the service takes no Matrix token, so a
//! report can be sent signed out too.
//!
//! A panic is written to `crash.txt` in the data directory ([`install_panic_hook`]); the next start sends it by
//! itself ([`take_crash`], [`keep_crash`] if it couldn't).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use flate2::{Compression, write::GzEncoder};
use serde::Serialize;

/// The rageshake `app` field: which omnia sent the report.
pub const APP_NAME: &str = "omnia-windows";
/// At most this much of the newest logs goes with a report (before gzip).
const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;
const CRASH_FILE: &str = "crash.txt";

/// What the user (or the crash) says, and what's sent with it.
#[derive(Clone, Debug, Default)]
pub struct Report {
    pub text: String,
    pub version: String,
    pub user_id: Option<String>,
    pub device_id: Option<String>,
    /// Send the recent logs.
    pub logs: bool,
    /// The crash this reports, if any.
    pub crash: Option<String>,
}

/// The report's endpoint on omnia's server.
pub fn submit_url() -> String {
    format!("{}/_omnia/rageshake/api/submit", crate::config::homeserver_url().trim_end_matches('/'))
}

/// Sends `report`, with the newest logs from `log_dir` if asked.
pub async fn send(report: &Report, log_dir: &Path) -> Result<()> {
    send_to(&submit_url(), report, log_dir).await
}

async fn send_to(url: &str, report: &Report, log_dir: &Path) -> Result<()> {
    let logs = if report.logs { recent_logs(log_dir) } else { Vec::new() };
    let boundary = format!("omnia-{}", uuid::Uuid::new_v4().simple());
    let body = multipart(&boundary, &fields(report), &logs)?;
    let response = reqwest::Client::new()
        .post(url)
        .header("Content-Type", format!("multipart/form-data; boundary={boundary}"))
        .body(body)
        .timeout(Duration::from_secs(120))
        .send()
        .await
        .context("Couldn't reach omnia's server")?;
    if !response.status().is_success() {
        bail!("omnia's server didn't take the report ({})", response.status());
    }
    Ok(())
}

/// The rageshake text fields.
fn fields(report: &Report) -> Vec<(&'static str, String)> {
    let mut fields = vec![
        ("text", if report.text.trim().is_empty() { "(no description)".to_owned() } else { report.text.trim().to_owned() }),
        ("app", APP_NAME.to_owned()),
        ("version", report.version.clone()),
        ("user_agent", format!("omnia {} on {} {}", report.version, std::env::consts::OS, std::env::consts::ARCH)),
        ("os", std::env::consts::OS.to_owned()),
    ];
    if let Some(user) = &report.user_id {
        fields.push(("user_id", user.clone()));
    }
    if let Some(device) = &report.device_id {
        fields.push(("device_id", device.clone()));
    }
    if let Some(crash) = &report.crash {
        fields.push(("label", "crash".to_owned()));
        fields.push(("crash", crash.clone()));
    }
    fields
}

/// A `multipart/form-data` body: the text fields, then each log as a gzipped `compressed-log` file.
fn multipart(boundary: &str, fields: &[(&str, String)], logs: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    for (name, value) in fields {
        write!(body, "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n")?;
    }
    for (file, contents) in logs {
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(contents)?;
        let gz = gz.finish()?;
        write!(
            body,
            "--{boundary}\r\nContent-Disposition: form-data; name=\"compressed-log\"; filename=\"{file}.gz\"\r\nContent-Type: application/gzip\r\n\r\n"
        )?;
        body.extend_from_slice(&gz);
        body.extend_from_slice(b"\r\n");
    }
    write!(body, "--{boundary}--\r\n")?;
    Ok(body)
}

/// The newest log files' contents, newest first, up to [`MAX_LOG_BYTES`] in all (the end of a file that doesn't fit).
fn recent_logs(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().ends_with(".log"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut left = MAX_LOG_BYTES;
    let mut logs = Vec::new();
    for (_, path) in files {
        if left == 0 {
            break;
        }
        let Ok(bytes) = std::fs::read(&path) else { continue };
        let keep = (bytes.len() as u64).min(left) as usize;
        left -= keep as u64;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        logs.push((name, bytes[bytes.len() - keep..].to_vec()));
    }
    logs
}

/// Writes a panic's message, place and backtrace to `crash.txt` in `data_dir` (after the default hook prints it), so
/// the next start can offer to report it.
pub fn install_panic_hook(data_dir: PathBuf) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        let backtrace = std::backtrace::Backtrace::force_capture();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_owned();
        let text = format!("{info}\nthread: {thread}\n\n{backtrace}");
        let _ = std::fs::create_dir_all(&data_dir);
        let _ = std::fs::write(data_dir.join(CRASH_FILE), text);
    }));
}

/// The crash from the last run, if there was one (taken: it's offered once).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Crash {
    pub details: String,
}

/// Puts a crash back as the pending one, to send at the next start (sending it failed).
pub fn keep_crash(data_dir: &Path, details: &str) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(data_dir.join(CRASH_FILE), details);
}

pub fn take_crash(data_dir: &Path) -> Option<Crash> {
    let path = data_dir.join(CRASH_FILE);
    let details = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    (!details.trim().is_empty()).then_some(Crash { details })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_has_each_field_and_gzipped_logs() {
        let report = Report {
            text: "  Sending hangs  ".into(),
            version: "0.1.0".into(),
            user_id: Some("@me:example.com".into()),
            logs: true,
            crash: Some("panicked at x".into()),
            ..Default::default()
        };
        let body = multipart("B", &fields(&report), &[("omnia.log".into(), b"line one\n".to_vec())]).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.starts_with("--B\r\nContent-Disposition: form-data; name=\"text\"\r\n\r\nSending hangs\r\n"));
        assert!(text.contains("name=\"app\"\r\n\r\nomnia-windows\r\n"));
        assert!(text.contains("name=\"user_id\"\r\n\r\n@me:example.com\r\n"));
        assert!(text.contains("name=\"label\"\r\n\r\ncrash\r\n"));
        assert!(text.contains("name=\"compressed-log\"; filename=\"omnia.log.gz\""));
        assert!(text.ends_with("--B--\r\n"));
        // The log is gzip (its magic bytes) and reads back.
        let start = body.windows(2).position(|w| w == [0x1f, 0x8b]).expect("gzip data");
        let mut out = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&body[start..]), &mut out).unwrap();
        assert_eq!(out, "line one\n");
    }

    /// Against omnia-server's `scripts/omnia-rageshake.py` run locally: set `OMNIA_RAGESHAKE_TEST_URL` to its
    /// `/api/submit`.
    #[tokio::test]
    async fn the_server_takes_a_report() {
        let Ok(url) = std::env::var("OMNIA_RAGESHAKE_TEST_URL") else { return };
        let dir = std::env::temp_dir().join(format!("omnia-report-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("omnia.2026-11-04.log"), "2026-11-04 INFO started\n").unwrap();
        let report = Report { text: "A test report".into(), version: "0.1.0".into(), logs: true, crash: Some("panicked".into()), ..Default::default() };
        send_to(&url, &report, &dir).await.expect("the server took it");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn logs_are_the_newest_files_capped_and_a_crash_is_offered_once() {
        let dir = std::env::temp_dir().join(format!("omnia-report-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(dir.join("logs")).unwrap();
        std::fs::write(dir.join("logs/omnia.2026-11-03.log"), "old").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(dir.join("logs/omnia.2026-11-04.log"), "new").unwrap();
        std::fs::write(dir.join("logs/notes.txt"), "not a log").unwrap();
        let logs = recent_logs(&dir.join("logs"));
        assert_eq!(logs.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), vec!["omnia.2026-11-04.log", "omnia.2026-11-03.log"]);
        assert!(recent_logs(&dir.join("missing")).is_empty());

        assert_eq!(take_crash(&dir), None);
        std::fs::write(dir.join(CRASH_FILE), "panicked at core/src/x.rs").unwrap();
        assert_eq!(take_crash(&dir).map(|c| c.details), Some("panicked at core/src/x.rs".to_owned()));
        assert_eq!(take_crash(&dir), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
