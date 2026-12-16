//! omnia's Tauri shell: hands the UI's commands to the core and the core's events to the UI.
//!
//! Everything Matrix lives in `omnia-core`; this crate only owns the window, the updater and process concerns.

#![recursion_limit = "256"]

mod commands;
mod crash_reports;
mod desktop;
mod relay;
mod links;
mod login_web;
mod media;
mod share;
mod stream;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod stream_http;
mod todo;
mod updates;
mod webview_recovery;

use std::sync::Arc;

use omnia_core::{CoreEvent, Omnia, Sink};
use tauri::{Emitter, Manager};
use tokio::sync::RwLock;

/// The signed-in session, if any.
#[derive(Default)]
pub struct AppState {
    pub omnia: RwLock<Option<Arc<Omnia>>>,
    pub update: tokio::sync::Mutex<Option<tauri_plugin_updater::Update>>,
    /// Set while [`updates::install_update`] downloads and installs, so a second click doesn't start another.
    pub installing: std::sync::atomic::AtomicBool,
}

impl AppState {
    pub async fn session(&self) -> Result<Arc<Omnia>, String> {
        self.omnia.read().await.clone().ok_or_else(|| "Not signed in".to_owned())
    }
}

/// Sends the core's events to the UI as the `core` event.
pub fn sink(app: &tauri::AppHandle) -> Sink {
    let app = app.clone();
    Arc::new(move |event: CoreEvent| {
        if desktop::handle_event(&app, &event) {
            return;
        }
        if matches!(event, CoreEvent::SignedOut) {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                app.state::<AppState>().omnia.write().await.take();
            });
        }
        if let Err(e) = app.emit("core", &event) {
            tracing::warn!("Couldn't send an event to the window: {e}");
        }
    })
}

pub fn run() {
    init_logging();
    omnia_core::bug_report::install_panic_hook(omnia_core::matrix::store::data_dir());
    omnia_core::config::init();

    #[cfg(feature = "test-server")]
    if let (Ok(url), Ok(name)) = (std::env::var("OMNIA_TEST_HOMESERVER"), std::env::var("OMNIA_TEST_SERVER_NAME")) {
        tracing::warn!("Using the test server {url} ({name}), not omnia's");
        omnia_core::config::use_test_server(&url, &name);
    }

    // Before any window: toasts and the taskbar button go under the installed app's id.
    omnia_os::init();

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let stream_server = stream_http::bind();

    let builder = tauri::Builder::default();
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let builder = match &stream_server {
        Some(server) => builder.manage(stream_http::base(server)),
        None => builder,
    };
    builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            // A second start shows the running omnia instead (also how it's found without a tray icon).
            desktop::show_window(app);
        }))
        // After single-instance, which hands a second start's `matrix:` link to it.
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![desktop::START_HIDDEN]),
        ))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .manage(login_web::LoginWeb::default())
        .manage(links::PendingLink::default())
        .setup(move |app| {
            #[cfg(any(target_os = "linux", target_os = "macos"))]
            if let Some(server) = stream_server {
                stream_http::serve(app.handle().clone(), server);
            }
            #[cfg(target_os = "macos")]
            desktop::setup_macos_menu(app.handle());
            desktop::setup(app.handle());
            webview_recovery::watch(app.handle());
            links::setup(app.handle());
            crash_reports::send_last_panic(app.handle());
            Ok(())
        })
        .on_window_event(desktop::on_window_event)
        .register_asynchronous_uri_scheme_protocol("omnia-media", media::serve)
        .register_asynchronous_uri_scheme_protocol("omnia-stream", stream::serve)
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::stream_base,
            commands::restore_session,
            commands::login,
            commands::logout,
            commands::recover,
            commands::resend_state,
            commands::resend_chat_list,
            commands::set_chat_list_view,
            commands::change_settings,
            commands::appearance,
            commands::my_profile,
            commands::whatsapp_stories,
            commands::notification_defaults,
            commands::set_default_notification_mode,
            commands::set_my_avatar,
            commands::set_appearance,
            commands::themes,
            commands::add_themes,
            commands::remove_theme,
            commands::search_marketplace_themes,
            commands::download_marketplace_theme,
            commands::set_pinned,
            commands::set_low_priority,
            commands::open_room,
            commands::open_room_at,
            commands::paginate_forward,
            commands::resolve_reel,
            commands::resolve_link,
            commands::link_preview,
            commands::forward_message,
            commands::report_message,
            commands::close_room,
            commands::paginate_back,
            commands::press_telegram_button,
            commands::telegram_link,
            commands::resolve_telegram_link,
            commands::top_messages,
            commands::whatsapp_link,
            commands::paginate_until,
            commands::send_text,
            commands::translation_info,
            commands::change_translation,
            commands::check_gemini_key,
            commands::translate,
            commands::detect_language,
            commands::send_file,
            commands::gif_status,
            commands::set_gif_key,
            commands::gif_search,
            commands::send_gif,
            commands::clipboard_text,
            commands::send_voice,
            commands::room_members,
            commands::composer_info,
            commands::edit_message,
            commands::remove_message,
            commands::toggle_reaction,
            commands::vote,
            commands::end_poll,
            commands::retry_send,
            commands::cancel_send,
            commands::message_actions,
            commands::message_text,
            commands::make_task,
            commands::ad_report,
            commands::telegram_comments,
            commands::open_telegram_comments,
            commands::close_telegram_comments,
            commands::send_telegram_comment,
            commands::react_to_telegram_comment,
            commands::send_telegram_comment_file,
            commands::telegram_linked_chat,
            share::open_telegram_comment_file,
            commands::spaces,
            commands::space_children,
            commands::create_space,
            commands::start_device_verification,
            commands::accept_device_verification,
            commands::confirm_emojis,
            commands::cancel_device_verification,
            commands::send_bug_report,
            commands::take_crash,
            commands::search_people,
            commands::create_room,
            commands::sessions,
            commands::sign_out_session,
            commands::rename_session,
            commands::blocked_users,
            commands::set_blocked,
            commands::recently_hidden_ads,
            commands::message_source,
            commands::set_typing,
            commands::watch_typing,
            commands::select_send_room,
            commands::save_media,
            share::open_media_with,
            share::share_media,
            share::quick_look_media,
            share::copy_media_image,
            commands::mark_read,
            commands::set_read,
            commands::set_muted,
            commands::report_chat,
            commands::leave,
            commands::join,
            commands::upload_picture,
            commands::every_chat,
            commands::person_of,
            commands::search_chats,
            commands::search_messages,
            commands::search_more,
            commands::merge_candidates,
            commands::merge_review,
            commands::schedule_message,
            commands::cancel_scheduled,
            commands::send_scheduled_now,
            commands::refresh_scheduled,
            commands::room_details,
            commands::set_notification_mode,
            commands::chat_members,
            commands::start_dm,
            commands::login_networks,
            commands::refresh_login_networks,
            commands::network_accounts,
            commands::log_out_of_network,
            commands::log_out_of_account,
            commands::new_chat_networks,
            commands::new_chat_contacts,
            commands::new_chat_people,
            commands::start_network_chat,
            commands::open_network_login,
            commands::network_login_event,
            commands::close_network_login,
            commands::open_bridge_chat,
            commands::qr_svg,
            login_web::open_login_web,
            login_web::login_web_done,
            login_web::close_login_web,
            commands::set_room_name,
            commands::set_room_topic,
            commands::set_room_avatar,
            commands::pin_event,
            commands::pinned_messages,
            commands::room_threads,
            commands::open_thread,
            commands::close_thread,
            commands::paginate_thread,
            commands::nsfw_mode,
            commands::set_show_hidden_messages,
            commands::set_nsfw_mode,
            desktop::desktop_settings,
            desktop::set_desktop_setting,
            desktop::clipboard_sync_status,
            desktop::copy_recent_clipboard,
            desktop::save_recent_clipboard,
            desktop::clear_recent_clipboard,
            desktop::test_notification,
            desktop::take_pending_chat,
            links::take_pending_link,
            updates::check_for_update,
            updates::install_update,
        ])
        .build(tauri::generate_context!())
        .expect("error while building omnia")
        .run(|app, event| {
            if let tauri::RunEvent::Exit = event {
                relay::shutdown();
            }
            #[cfg(target_os = "macos")]
            // The Dock icon clicked: brings the window back whether it was hidden, minimised or behind other apps.
            if let tauri::RunEvent::Reopen { .. } = event {
                desktop::show_window(app);
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}

/// Logs to the console and to `logs/` in the data directory (one file a day, the last 3 kept), since a release build
/// on Windows has no console to see them in.
fn init_logging() {
    use tracing_subscriber::layer::SubscriberExt;
    use tracing_subscriber::util::SubscriberInitExt;

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "info,matrix_sdk=warn,matrix_sdk_ui=warn,matrix_sdk_crypto=warn".into());
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("omnia")
        .filename_suffix("log")
        .max_log_files(3)
        .build(omnia_core::matrix::store::data_dir().join("logs"));
    let file_layer = match file {
        Ok(file) => Some(tracing_subscriber::fmt::layer().with_ansi(false).with_writer(file)),
        Err(e) => {
            eprintln!("No log file: {e}");
            None
        }
    };
    tracing_subscriber::registry().with(filter).with(tracing_subscriber::fmt::layer()).with(file_layer).init();
}
