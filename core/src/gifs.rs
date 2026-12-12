//! GIF search for the composer's GIF picker, from KLIPY (Tenor's public API shut down on 2026-06-30).
//!
//! KLIPY's rules (docs.klipy.com/integration-requirements, /attribution): requests and media loads come from the
//! user's app (no proxy), media is loaded from the URLs as given (the picker's previews load straight from
//! `static.klipy.com`), results are shown in the order given and on their own, and the search box says "Search KLIPY".
//! A GIF that's picked is downloaded here and sent to the chat as a picture, as any GIF a user sends.
//!
//! The app key is built in from `OMNIA_KLIPY_KEY` (a CI secret), or supplied at runtime via `OMNIA_KLIPY_KEY` or a
//! user-saved key in the OS secret store (for local builds such as `tools/build-macos.sh`).

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use serde::{Deserialize, Serialize};

const API: &str = "https://api.klipy.com/api/v1";
/// Where KLIPY's media comes from; the only host a GIF is downloaded from.
const MEDIA_HOST: &str = "static.klipy.com";
/// A GIF bigger than this is sent at the smaller size.
const MAX_SEND_BYTES: u64 = 6 * 1024 * 1024;

/// The key built in at compile time, if any.
pub fn app_key() -> Option<&'static str> {
    option_env!("OMNIA_KLIPY_KEY").map(str::trim).filter(|k| !k.is_empty())
}

/// Strips whitespace, line breaks, and matching quotes from a pasted KLIPY key.
pub fn clean_key(key: &str) -> String {
    let trimmed = key.trim();
    let unquoted = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| trimmed.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(trimmed);
    unquoted.chars().filter(|c| !c.is_whitespace()).collect()
}

/// The key from the build or process environment (`OMNIA_KLIPY_KEY`), if any.
pub fn builtin_key() -> Option<String> {
    if let Some(key) = app_key() {
        return Some(key.to_owned());
    }
    std::env::var("OMNIA_KLIPY_KEY").ok().map(|k| clean_key(&k)).filter(|k| !k.is_empty())
}

/// Picks the KLIPY key to use: built-in / environment first, then a saved key.
pub fn resolve_key(saved_key: Option<&str>) -> Option<String> {
    builtin_key().or_else(|| saved_key.map(clean_key).filter(|k| !k.is_empty()))
}

/// Whether the GIF picker has a KLIPY key available, and whether it came from the build/environment.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct GifStatus {
    pub configured: bool,
    pub built_in: bool,
}

/// One page of GIFs, in KLIPY's order.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GifPage {
    pub gifs: Vec<Gif>,
    pub has_next: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Gif {
    pub id: String,
    pub title: String,
    /// The small animated picture shown in the picker (WebP if there is one).
    pub preview: String,
    pub width: u32,
    pub height: u32,
    /// The GIF that's sent.
    pub send: String,
    /// A still placeholder (a data: URL) while the preview loads.
    pub placeholder: Option<String>,
}

#[derive(Deserialize)]
struct Answer {
    #[serde(default)]
    result: bool,
    data: Option<AnswerData>,
}

#[derive(Deserialize)]
struct AnswerData {
    #[serde(default)]
    data: Vec<Item>,
    #[serde(default)]
    has_next: bool,
}

#[derive(Deserialize)]
struct Item {
    id: Option<serde_json::Value>,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    title: String,
    file: Option<Sizes>,
    blur_preview: Option<String>,
}

#[derive(Deserialize, Default)]
struct Sizes {
    hd: Option<Formats>,
    md: Option<Formats>,
    sm: Option<Formats>,
    xs: Option<Formats>,
}

#[derive(Deserialize, Default)]
struct Formats {
    gif: Option<File>,
    webp: Option<File>,
}

#[derive(Deserialize, Clone)]
struct File {
    url: String,
    #[serde(default)]
    width: u32,
    #[serde(default)]
    height: u32,
    #[serde(default)]
    size: u64,
}

/// Trending GIFs (`query` empty) or a search, page `page` (from 1).
pub async fn search(
    query: &str,
    page: u32,
    customer_id: &str,
    locale: Option<&str>,
    saved_key: Option<&str>,
) -> Result<GifPage> {
    let key = resolve_key(saved_key).ok_or_else(|| anyhow!("GIFs aren't set up in this build of omnia"))?;
    let query = query.trim();
    let endpoint = if query.is_empty() { "trending" } else { "search" };
    let mut url = reqwest::Url::parse(&format!("{API}/{key}/gifs/{endpoint}"))?;
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("page", &page.max(1).to_string()).append_pair("per_page", "30");
        if !query.is_empty() {
            q.append_pair("q", query);
        }
        if !customer_id.is_empty() {
            q.append_pair("customer_id", customer_id);
        }
        if let Some(locale) = locale.filter(|l| l.len() == 2) {
            q.append_pair("locale", &locale.to_ascii_lowercase());
        }
    }
    let response = reqwest::Client::new()
        .get(url)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .context("Couldn't reach KLIPY")?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        bail!("KLIPY refused the API key");
    }
    if !status.is_success() {
        bail!("KLIPY didn't answer ({status})");
    }
    parse(&response.bytes().await.context("Couldn't reach KLIPY")?)
}

fn parse(body: &[u8]) -> Result<GifPage> {
    let answer: Answer = serde_json::from_slice(body).context("KLIPY's answer wasn't understood")?;
    let Some(data) = answer.data.filter(|_| answer.result) else {
        bail!("KLIPY didn't answer");
    };
    let gifs = data.data.into_iter().filter_map(gif_of).collect();
    Ok(GifPage { gifs, has_next: data.has_next })
}

/// An item as a [`Gif`]; ads and other kinds without GIF files are left out.
fn gif_of(item: Item) -> Option<Gif> {
    let sizes = item.file?;
    let pick = |f: &Option<Formats>| f.as_ref().and_then(|f| f.gif.clone());
    let preview = [&sizes.sm, &sizes.md, &sizes.xs]
        .into_iter()
        .find_map(|f| f.as_ref().and_then(|f| f.webp.clone().or_else(|| f.gif.clone())))?;
    let send = [&sizes.md, &sizes.hd, &sizes.sm]
        .into_iter()
        .filter_map(pick)
        .find(|f| f.size == 0 || f.size <= MAX_SEND_BYTES)
        .or_else(|| pick(&sizes.sm))
        .or_else(|| pick(&sizes.xs))?;
    let id = match item.id {
        Some(serde_json::Value::String(s)) => s,
        Some(other) => other.to_string(),
        None => item.slug.clone(),
    };
    let title = if item.title.trim().is_empty() { item.slug.replace('-', " ") } else { item.title };
    Some(Gif {
        id,
        title,
        width: preview.width,
        height: preview.height,
        preview: preview.url,
        send: send.url,
        placeholder: item.blur_preview.filter(|p| p.starts_with("data:image/")),
    })
}

/// Downloads a picked GIF (only from KLIPY's media host), with a file name for it.
pub async fn download(url: &str, title: &str) -> Result<(Vec<u8>, String)> {
    let parsed = reqwest::Url::parse(url).context("bad GIF address")?;
    if parsed.scheme() != "https" || parsed.host_str() != Some(MEDIA_HOST) {
        bail!("That GIF isn't from KLIPY");
    }
    let response = reqwest::Client::new()
        .get(parsed)
        .timeout(Duration::from_secs(60))
        .send()
        .await
        .context("Couldn't download the GIF")?;
    if !response.status().is_success() {
        bail!("Couldn't download the GIF ({})", response.status());
    }
    let bytes = response.bytes().await.context("Couldn't download the GIF")?.to_vec();
    if !bytes.starts_with(b"GIF8") {
        bail!("KLIPY didn't send a GIF");
    }
    Ok((bytes, file_name(title)))
}

/// `title` as a file name: letters, digits and dashes, `.gif` on the end.
fn file_name(title: &str) -> String {
    let mut name = String::new();
    for c in title.trim().chars() {
        if c.is_alphanumeric() {
            name.extend(c.to_lowercase());
        } else if !name.is_empty() && !name.ends_with('-') {
            name.push('-');
        }
        if name.chars().count() >= 40 {
            break;
        }
    }
    let name = name.trim_end_matches('-');
    format!("{}.gif", if name.is_empty() { "gif" } else { name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(url: &str, w: u32, size: u64) -> serde_json::Value {
        serde_json::json!({ "url": url, "width": w, "height": w, "size": size })
    }

    #[test]
    fn parses_klipy_answers_in_order() {
        let body = serde_json::json!({
            "result": true,
            "data": {
                "data": [
                    {
                        "id": 8041071659142944u64, "slug": "hello-hi-662", "title": "Hello", "type": "gif",
                        "blur_preview": "data:image/jpeg;base64,AAAA",
                        "file": {
                            "hd": { "gif": file("https://static.klipy.com/hd.gif", 498, 4_001_918) },
                            "md": { "gif": file("https://static.klipy.com/md.gif", 498, 3_721_260), "webp": file("https://static.klipy.com/md.webp", 498, 1) },
                            "sm": { "gif": file("https://static.klipy.com/sm.gif", 220, 314_884), "webp": file("https://static.klipy.com/sm.webp", 220, 80_118) },
                            "xs": { "gif": file("https://static.klipy.com/xs.gif", 90, 71_468) }
                        }
                    },
                    { "id": "ad-1", "type": "ad" },
                    {
                        "id": 2, "slug": "big-wave", "title": "",
                        "file": {
                            "hd": { "gif": file("https://static.klipy.com/2hd.gif", 498, 9_000_000) },
                            "md": { "gif": file("https://static.klipy.com/2md.gif", 498, 7_000_000) },
                            "sm": { "gif": file("https://static.klipy.com/2sm.gif", 220, 900_000) }
                        }
                    }
                ],
                "current_page": 1, "per_page": 24, "has_next": true
            }
        });
        let page = parse(body.to_string().as_bytes()).unwrap();
        assert!(page.has_next);
        assert_eq!(page.gifs.len(), 2);
        let first = &page.gifs[0];
        assert_eq!(first.id, "8041071659142944");
        assert_eq!(first.preview, "https://static.klipy.com/sm.webp");
        assert_eq!((first.width, first.height), (220, 220));
        assert_eq!(first.send, "https://static.klipy.com/md.gif");
        assert_eq!(first.placeholder.as_deref(), Some("data:image/jpeg;base64,AAAA"));
        // Too big at md and hd: sent at sm. No WebP: the GIF is the preview. No title: the slug.
        let second = &page.gifs[1];
        assert_eq!(second.send, "https://static.klipy.com/2sm.gif");
        assert_eq!(second.preview, "https://static.klipy.com/2sm.gif");
        assert_eq!(second.title, "big wave");
    }

    #[test]
    fn failed_answers_are_errors() {
        assert!(parse(br#"{"result":false,"data":null}"#).is_err());
        assert!(parse(b"not json").is_err());
    }

    #[test]
    fn file_names() {
        assert_eq!(file_name("Hello there!"), "hello-there.gif");
        assert_eq!(file_name("  "), "gif.gif");
        assert_eq!(file_name("🎉"), "gif.gif");
    }

    #[test]
    fn clean_key_strips_whitespace_and_quotes() {
        assert_eq!(clean_key(" \"abc_123\n456\" \n"), "abc_123456");
        assert_eq!(clean_key(" 'my-key' "), "my-key");
        assert_eq!(clean_key("   "), "");
    }

    #[tokio::test]
    async fn downloads_only_from_klipy() {
        assert!(download("https://example.com/a.gif", "a").await.is_err());
        assert!(download("http://static.klipy.com/a.gif", "a").await.is_err());
    }
}
