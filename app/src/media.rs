//! The `omnia-media` protocol: pictures and files from the core, so they never go through JSON.
//!
//! On Windows it's `http://omnia-media.localhost/...`, elsewhere `omnia-media://localhost/...`:
//!
//! - `/thumbnail/<server>/<media id>?size=<px>`: the thumbnail of `mxc://<server>/<media id>` (chat photos).
//! - `/file/<server>/<media id>`: a message's file, decrypted if it's encrypted. Takes `Range` requests, so `<video>`
//!   and `<audio>` can seek (the whole file is fetched first; phase 3's streaming replaces that for videos).
//! - `/file/<server>/<media id>?size=<px>`: its thumbnail when the server can make one (not for encrypted files,
//!   which come whole).
//! - `/tg-avatar/<peer>`: a Telegram profile's picture (JPEG; 404 when it has none). `<peer>` is `user:<id>`,
//!   `chat:<id>` or `channel:<id>`.
//! - `/tg-comment-media/<room>/<event>/<comment>`: a Telegram comment's photo, video or sticker preview (JPEG from
//!   the server, or the bridged group's own picture; 404 when none). `<room>` and `<event>` are the chat's and the
//!   channel post's ids, each percent-encoded.
//! - `/tg-comment-file/<room>/<event>/<comment>`: a comment's voice message, video or file, for `<audio>` and
//!   `<video>` (takes `Range` requests).
//!
//! On Linux, `<audio>` and `<video>` load these from the local HTTP server instead (`stream_http`), which answers
//! through [`answer`] the same way: WebKitGTK's player won't load a custom scheme.

use std::borrow::Cow;

use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use omnia_core::matrix::media::{byte_range, is_media_key, thumbnail_request};

use crate::AppState;

pub fn serve<R: Runtime>(ctx: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    let origin = check_origin(&request);
    if origin == OriginCheck::Refused {
        responder.respond(status(StatusCode::FORBIDDEN));
        return;
    }
    let app = ctx.app_handle().clone();
    let uri = request.uri().clone();
    let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    tauri::async_runtime::spawn(async move {
        let mut response = answer(&app, uri.path(), uri.query(), range.as_deref()).await;
        with_cors(&mut response, &origin);
        responder.respond(response);
    });
}

/// The origins omnia's own window is served from: Tauri's custom scheme (macOS, Linux), its `http`/`https` stand-in on
/// Windows (WebView2), and in debug builds the Vite dev server (`devUrl`). Sign-in pages of other sites
/// (`login_web.rs`) share the webview's environment, so anything else is refused.
const APP_ORIGINS: &[&str] = &["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"];
#[cfg(debug_assertions)]
const DEV_ORIGINS: &[&str] = &["http://localhost:1420", "http://127.0.0.1:1420"];

fn is_app_origin(origin: &str) -> bool {
    #[cfg(debug_assertions)]
    if DEV_ORIGINS.contains(&origin) {
        return true;
    }
    APP_ORIGINS.contains(&origin)
}

/// What a request's `Origin` says about who asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OriginCheck {
    /// No `Origin`: a plain `<img>`/`<video>`/`<audio>` load (no CORS mode), which can't read the bytes. Answered
    /// without CORS headers.
    Absent,
    /// omnia's own window, in CORS mode (`crossorigin`, `fetch`): its origin is echoed back.
    Allowed(String),
    /// Another origin (including `null`, or one that isn't text): refused outright.
    Refused,
}

pub(crate) fn origin_check(origin: Option<&[u8]>) -> OriginCheck {
    match origin.map(std::str::from_utf8) {
        None => OriginCheck::Absent,
        Some(Ok(origin)) if is_app_origin(origin) => OriginCheck::Allowed(origin.to_owned()),
        Some(_) => OriginCheck::Refused,
    }
}

pub(crate) fn check_origin<B>(request: &Request<B>) -> OriginCheck {
    origin_check(request.headers().get(header::ORIGIN).map(|v| v.as_bytes()))
}

/// Adds the CORS answer for `origin`: our own window's origin echoed (so a picture loaded with `crossorigin` can be
/// drawn to a canvas, the viewer's Copy), never `*`. `Vary: Origin` always, so a cached answer without the header isn't
/// reused for a CORS request or the other way round.
pub(crate) fn with_cors(response: &mut Response<Cow<'static, [u8]>>, origin: &OriginCheck) {
    let headers = response.headers_mut();
    headers.remove(header::ACCESS_CONTROL_ALLOW_ORIGIN);
    headers.append(header::VARY, header::HeaderValue::from_static("Origin"));
    if let OriginCheck::Allowed(origin) = origin
        && let Ok(value) = header::HeaderValue::from_str(origin)
    {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
}

/// The answer to a request for `path` (`/file/...`, `/tg-avatar/...` and so on, as above), shared by the protocol and,
/// for `<audio>` and `<video>` on Linux, the local HTTP server (`stream_http`).
pub(crate) async fn answer<R: Runtime>(app: &AppHandle<R>, path: &str, query: Option<&str>, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    let Ok(omnia) = app.state::<AppState>().session().await else {
        return status(StatusCode::UNAUTHORIZED);
    };
    let size = query
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("size=")))
        .and_then(|v| v.parse::<u32>().ok());
    if let Some(key) = path.strip_prefix("/file/").filter(|k| is_media_key(k)) {
        match omnia.media(key, size.map(|s| s.clamp(32, 1600))).await {
            Ok((bytes, mime)) => body(bytes, &mime, range),
            Err(e) => {
                tracing::debug!("No file for {key}: {e:#}");
                status(StatusCode::BAD_GATEWAY)
            }
        }
    } else if let Some(route) = telegram_route(path) {
        telegram(&omnia, route, range).await
    } else if let Some((mxc, size)) = thumbnail_request(path, query) {
        match omnia.thumbnail(&mxc, size).await {
            Ok((bytes, mime)) => body(bytes, mime, None),
            Err(e) => {
                // At info, the default level: a chat picture that won't load is otherwise invisible in the log.
                tracing::info!("No thumbnail for {mxc}: {e:#}");
                status(StatusCode::BAD_GATEWAY)
            }
        }
    } else {
        status(StatusCode::NOT_FOUND)
    }
}

pub(crate) fn body(bytes: Vec<u8>, mime: &str, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    // mxc:// content never changes.
    body_cached(bytes, mime, range, "max-age=31536000, immutable")
}

fn body_cached(bytes: Vec<u8>, mime: &str, range: Option<&str>, cache_control: &str) -> Response<Cow<'static, [u8]>> {
    let len = bytes.len();
    let safe_mime = header::HeaderValue::from_str(mime).unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream"));
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, safe_mime)
        .header(header::ACCEPT_RANGES, "bytes")
        // CORS headers are added by `serve` for omnia's own window only (`with_cors`).
        .header(header::CACHE_CONTROL, cache_control);
    let built = match range.map(|r| byte_range(r, len)) {
        Some(Some((start, end))) if start < end && end <= len => builder
            .status(StatusCode::PARTIAL_CONTENT)
            .header(header::CONTENT_RANGE, format!("bytes {start}-{}/{len}", end - 1))
            .body(Cow::Owned(bytes[start..end].to_vec())),
        Some(_) => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{len}"))
            .body(Cow::Borrowed(&[][..])),
        None => builder.body(Cow::Owned(bytes)),
    };
    built.unwrap_or_else(|_| status(StatusCode::INTERNAL_SERVER_ERROR))
}

/// A Telegram request of the protocol.
#[derive(Debug, PartialEq, Eq)]
enum TelegramRoute {
    Avatar(String),
    CommentMedia { room: String, event: String, comment: i64 },
    CommentFile { room: String, event: String, comment: i64 },
}

/// The Telegram route a path asks for, its percent-encoded parts decoded.
fn telegram_route(path: &str) -> Option<TelegramRoute> {
    let parts: Vec<String> = path.strip_prefix('/')?.split('/').map(crate::commands::percent_decode).collect();
    match parts.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["tg-avatar", peer] => Some(TelegramRoute::Avatar((*peer).to_owned())),
        [kind @ ("tg-comment-media" | "tg-comment-file"), room, event, comment] if !room.is_empty() && !event.is_empty() => {
            let (room, event, comment) = ((*room).to_owned(), (*event).to_owned(), comment.parse().ok()?);
            Some(if *kind == "tg-comment-media" {
                TelegramRoute::CommentMedia { room, event, comment }
            } else {
                TelegramRoute::CommentFile { room, event, comment }
            })
        }
        _ => None,
    }
}

async fn telegram(omnia: &omnia_core::Omnia, route: TelegramRoute, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    // These can change (a comment's picture arrives later), so they aren't immutable like mxc:// content.
    const CACHE: &str = "max-age=300";
    match route {
        TelegramRoute::Avatar(peer) => match omnia.telegram_avatar(&peer).await {
            Some(bytes) => body_cached(bytes, "image/jpeg", None, CACHE),
            None => status(StatusCode::NOT_FOUND),
        },
        TelegramRoute::CommentMedia { room, event, comment } => match omnia.telegram_comment_media(&room, &event, comment).await {
            Some((bytes, mime)) => body_cached(bytes, &mime, None, CACHE),
            None => status(StatusCode::NOT_FOUND),
        },
        TelegramRoute::CommentFile { room, event, comment } => match omnia.telegram_comment_file(&room, &event, comment).await {
            Ok((bytes, mime)) => body_cached(bytes, &mime, range, CACHE),
            Err(e) => {
                tracing::debug!("No comment file: {e:#}");
                status(StatusCode::BAD_GATEWAY)
            }
        },
    }
}

fn status(code: StatusCode) -> Response<Cow<'static, [u8]>> {
    // Error responses must never be cached (a transient offline 502 needs to recover when sync reconnects).
    Response::builder()
        .status(code)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Cow::Borrowed(&[][..]))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::{OriginCheck, TelegramRoute, body, origin_check, telegram_route, with_cors};
    use tauri::http::header;

    #[test]
    fn only_omnias_own_window_gets_cors() {
        for origin in ["tauri://localhost", "http://tauri.localhost", "https://tauri.localhost"] {
            assert_eq!(origin_check(Some(origin.as_bytes())), OriginCheck::Allowed(origin.to_owned()));
        }
        #[cfg(debug_assertions)]
        for origin in ["http://localhost:1420", "http://127.0.0.1:1420"] {
            assert_eq!(origin_check(Some(origin.as_bytes())), OriginCheck::Allowed(origin.to_owned()));
        }
        assert_eq!(origin_check(None), OriginCheck::Absent);
        for origin in [
            "https://evil.example",
            "http://tauri.localhost.evil.com",
            "https://accounts.google.com",
            "null",
            "",
            "tauri://localhost/",
            "TAURI://LOCALHOST",
            "http://tauri.localhost:8080",
            "http://localhost:1421",
            "http://localhost",
        ] {
            assert_eq!(origin_check(Some(origin.as_bytes())), OriginCheck::Refused, "{origin}");
        }
        assert_eq!(origin_check(Some(&[0xff, 0xfe])), OriginCheck::Refused);
    }

    #[test]
    fn cors_headers_echo_only_allowed_origins() {
        let mut allowed = body(vec![1, 2, 3], "image/png", None);
        with_cors(&mut allowed, &OriginCheck::Allowed("http://tauri.localhost".into()));
        assert_eq!(allowed.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "http://tauri.localhost");
        assert_eq!(allowed.headers()[header::VARY], "Origin");

        let mut plain = body(vec![1, 2, 3], "image/png", Some("bytes=0-1"));
        with_cors(&mut plain, &OriginCheck::Absent);
        assert!(plain.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
        assert_eq!(plain.headers()[header::VARY], "Origin");
        // Ranges still work for `<video>`/`<audio>`.
        assert_eq!(plain.status(), tauri::http::StatusCode::PARTIAL_CONTENT);
        assert_eq!(plain.body().as_ref(), &[1, 2]);

        // Never a wildcard.
        assert!(body(vec![1], "image/png", None).headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN).is_none());
    }

    #[test]
    fn telegram_routes_are_read_and_decoded() {
        assert_eq!(telegram_route("/tg-avatar/user%3A12"), Some(TelegramRoute::Avatar("user:12".into())));
        assert_eq!(
            telegram_route("/tg-comment-media/%21r%3Ax.y/%24ev%2Fent/7"),
            Some(TelegramRoute::CommentMedia { room: "!r:x.y".into(), event: "$ev/ent".into(), comment: 7 })
        );
        assert_eq!(
            telegram_route("/tg-comment-file/%21r%3Ax/%24e/-3"),
            Some(TelegramRoute::CommentFile { room: "!r:x".into(), event: "$e".into(), comment: -3 })
        );
        assert_eq!(telegram_route("/tg-comment-file/%21r/%24e/x"), None);
        assert_eq!(telegram_route("/tg-comment-file//%24e/1"), None);
        assert_eq!(telegram_route("/tg-comment-file/a/b/1/extra"), None);
        assert_eq!(telegram_route("/file/a/b"), None);
    }
}
