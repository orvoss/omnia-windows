//! The `omnia-stream` protocol: videos played while they download.
//!
//! On Windows it's `http://omnia-stream.localhost/<server>/<media id>`. WebKitGTK's media player won't load a custom
//! scheme at all (it fails with a format error before asking for any bytes), so on Linux `<video>` plays from a local
//! HTTP server instead (`stream_http`), which answers the same way.
//! `<video>` asks for parts with `Range` requests; the core fetches only those from omnia's server (decrypting them,
//! and keeping them in its on-disk cache) and this answers `206` with `Content-Range`, the total length being the
//! server's. Anything the server can't stream (not on omnia's server, it ignored the range, or it failed) is downloaded
//! whole and cut the way `omnia-media`'s `/file/` does, so a video always plays.

use std::borrow::Cow;

use tauri::http::{Request, Response, StatusCode, header};
use tauri::{AppHandle, Manager, Runtime, UriSchemeContext, UriSchemeResponder};

use omnia_core::matrix::media::is_media_key;
use omnia_core::matrix::stream::Streamed;

use crate::AppState;

pub fn serve<R: Runtime>(ctx: UriSchemeContext<'_, R>, request: Request<Vec<u8>>, responder: UriSchemeResponder) {
    // Like `omnia-media`: other sites' pages in the shared webview (sign-in pages) are refused.
    if crate::media::check_origin(&request) == crate::media::OriginCheck::Refused {
        responder.respond(empty(StatusCode::FORBIDDEN));
        return;
    }
    let app = ctx.app_handle().clone();
    let path = request.uri().path().trim_start_matches('/').to_owned();
    let range = request.headers().get(header::RANGE).and_then(|v| v.to_str().ok()).map(str::to_owned);
    tauri::async_runtime::spawn(async move {
        responder.respond(answer(&app, &path, range.as_deref()).await);
    });
}

/// Where the Linux app's local video server is (`stream_http`), given to the main window.
pub struct StreamBase(pub String);

/// The answer to a `<video>`'s request for `path` (`<server>/<media id>`), shared by the `omnia-stream` protocol and,
/// on Linux, the local HTTP server (`stream_http`).
pub(crate) async fn answer<R: Runtime>(app: &AppHandle<R>, path: &str, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    let Ok(omnia) = app.state::<AppState>().session().await else {
        return empty(StatusCode::UNAUTHORIZED);
    };
    if !is_media_key(path) {
        return empty(StatusCode::NOT_FOUND);
    }
    match omnia.stream(path, range).await {
        Ok(Streamed::Part { bytes, start, total, mime }) if !bytes.is_empty() => {
            let safe_mime = header::HeaderValue::from_str(&mime)
                .unwrap_or_else(|_| header::HeaderValue::from_static("application/octet-stream"));
            Response::builder()
                .status(StatusCode::PARTIAL_CONTENT)
                .header(header::CONTENT_TYPE, safe_mime)
                .header(header::ACCEPT_RANGES, "bytes")
                .header(header::CONTENT_RANGE, format!("bytes {start}-{}/{total}", start + bytes.len() as u64 - 1))
                .header(header::CACHE_CONTROL, "no-store")
                .body(Cow::Owned(bytes))
                .unwrap_or_else(|_| empty(StatusCode::INTERNAL_SERVER_ERROR))
        }
        Ok(Streamed::Part { .. }) => whole(&omnia, path, range).await,
        Ok(Streamed::Unsatisfiable { total }) => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{total}"))
            .body(Cow::Borrowed(&[][..]))
            .unwrap_or_else(|_| empty(StatusCode::RANGE_NOT_SATISFIABLE)),
        Ok(Streamed::NotStreamable) => whole(&omnia, path, range).await,
        Err(e) => {
            tracing::debug!("Streaming {path} failed ({e:#}); downloading it whole");
            whole(&omnia, path, range).await
        }
    }
}

async fn whole(omnia: &omnia_core::Omnia, key: &str, range: Option<&str>) -> Response<Cow<'static, [u8]>> {
    match omnia.media(key, None).await {
        Ok((bytes, mime)) => {
            // Media nothing gave the type of (like a reel through the bridge's direct media, which also ignores
            // ranges, so it comes this way): `<video>` won't play `application/octet-stream`.
            let mime = if mime.starts_with("video/") || mime.starts_with("audio/") {
                mime
            } else {
                omnia_core::matrix::media::sniff_video(&bytes).to_owned()
            };
            let mut response = crate::media::body(bytes, &mime, range);
            // `<video>` doesn't need it, and a page that learned the Linux server's address shouldn't read media.
            response.headers_mut().remove(header::ACCESS_CONTROL_ALLOW_ORIGIN);
            response
        }
        Err(e) => {
            tracing::debug!("No file for {key}: {e:#}");
            empty(StatusCode::BAD_GATEWAY)
        }
    }
}

fn empty(code: StatusCode) -> Response<Cow<'static, [u8]>> {
    Response::builder().status(code).body(Cow::Borrowed(&[][..])).unwrap()
}
