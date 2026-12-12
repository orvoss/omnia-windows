//! Crash reports sent by themselves, with the recent logs, to omnia's own server (see `omnia_core::bug_report`): the
//! last run's panic at start, and a web view crash as it happens (`webview_recovery`). Nothing is asked: a report the
//! owner has to remember to send after a crash never came.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use omnia_core::bug_report::{self, Report};
use tauri::{AppHandle, Manager};

use crate::AppState;

/// At most one web view crash report this often, so a crash loop doesn't flood the server.
const WEBVIEW_REPORT_SPACING: Duration = Duration::from_secs(10 * 60);
static LAST_WEBVIEW_REPORT: Mutex<Option<Instant>> = Mutex::new(None);

/// Sends the last run's panic, if there was one. If it can't be sent (offline), it's kept for the next start.
pub fn send_last_panic(app: &AppHandle) {
    let data_dir = omnia_core::matrix::store::data_dir();
    let Some(crash) = bug_report::take_crash(&data_dir) else { return };
    send(app, "omnia crashed (sent by itself)".to_owned(), crash.details.clone(), Some(crash.details));
}

/// Sends a report of the web view's page process dying (`what` says how), unless one went in the last minutes.
pub fn send_webview_crash(app: &AppHandle, what: &str) {
    {
        let mut last = LAST_WEBVIEW_REPORT.lock().unwrap_or_else(|e| e.into_inner());
        if last.is_some_and(|at| at.elapsed() < WEBVIEW_REPORT_SPACING) {
            return;
        }
        *last = Some(Instant::now());
    }
    send(app, format!("The web view crashed: {what} (sent by itself)"), format!("web view: {what}"), None);
}

/// Sends the report in the background; `keep` is written back as the pending crash if sending fails.
fn send(app: &AppHandle, text: String, crash: String, keep: Option<String>) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        // The log written just now is in the report: give the logger a moment to flush.
        tokio::time::sleep(Duration::from_secs(2)).await;
        let session = app.state::<AppState>().omnia.read().await.clone();
        let report = Report {
            text,
            version: app.package_info().version.to_string(),
            user_id: session.as_ref().map(|o| o.user_id()),
            device_id: session.as_ref().and_then(|o| o.device_id()),
            logs: true,
            crash: Some(crash),
        };
        let data_dir = omnia_core::matrix::store::data_dir();
        match bug_report::send(&report, &data_dir.join("logs")).await {
            Ok(()) => tracing::info!("Sent a crash report"),
            Err(e) => {
                tracing::warn!("Couldn't send a crash report: {e:#}");
                if let Some(details) = keep {
                    bug_report::keep_crash(&data_dir, &details);
                }
            }
        }
    });
}
