//! In-app theme marketplace backed by Open VSX (VS Code colour theme `.vsix` extensions).
//!
//! Searches Open VSX's public API (`category=Themes`) and downloads `.vsix` packages directly so the UI can parse and
//! import their colour themes with [`ui/src/lib/vscode-theme.ts`] without leaving omnia.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};

const API_SEARCH: &str = "https://open-vsx.org/api/-/search";
const ALLOWED_HOST: &str = "open-vsx.org";
const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(45);
/// Matches `MAX_BYTES` in `ui/src/lib/vscode-theme.ts`.
const MAX_VSIX_BYTES: usize = 20 * 1024 * 1024;
const BROWSE_SIZE: u32 = 48;
const SEARCH_SIZE: u32 = 30;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MarketplaceTheme {
    pub id: String,
    pub namespace: String,
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub version: String,
    pub downloads: u64,
    pub verified: bool,
    pub icon_url: Option<String>,
    pub download_url: String,
    pub page_url: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MarketplacePage {
    pub themes: Vec<MarketplaceTheme>,
    pub total: u32,
    pub next_offset: u32,
    pub has_more: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SearchResponse {
    #[serde(default)]
    extensions: Vec<RawExtension>,
    #[serde(default)]
    offset: u32,
    #[serde(default)]
    total_size: u32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawExtension {
    #[serde(default)]
    namespace: String,
    #[serde(default)]
    name: String,
    display_name: Option<String>,
    description: Option<String>,
    #[serde(default)]
    version: String,
    #[serde(default)]
    download_count: u64,
    #[serde(default)]
    verified: bool,
    #[serde(default)]
    deprecated: bool,
    #[serde(default)]
    files: RawFiles,
}

#[derive(Debug, Default, Deserialize)]
struct RawFiles {
    download: Option<String>,
    icon: Option<String>,
}

fn http_client(timeout: Duration) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(timeout)
        .user_agent(format!("omnia/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .context("Couldn't start HTTP client")
}

/// Only allows `https://open-vsx.org/api/...` URLs (prevents downloading from arbitrary hosts).
pub fn validate_open_vsx_url(raw: &str) -> Result<reqwest::Url> {
    let parsed = reqwest::Url::parse(raw).context("Invalid Open VSX URL")?;
    if parsed.scheme() != "https" || parsed.host_str() != Some(ALLOWED_HOST) || !parsed.path().starts_with("/api/") {
        bail!("Refusing to fetch from a non-Open VSX address");
    }
    Ok(parsed)
}

fn clean_icon_url(raw: Option<String>) -> Option<String> {
    raw.filter(|u| validate_open_vsx_url(u).is_ok())
}

/// Filters out icon-only packs and unrelated language extensions that Open VSX tags under `Themes`.
fn is_likely_non_color_theme(ext: &RawExtension) -> bool {
    let name = ext.name.to_lowercase();
    let display = ext.display_name.as_deref().unwrap_or("").to_lowercase();
    let desc = ext.description.as_deref().unwrap_or("").to_lowercase();

    let looks_like_icons = (name.contains("icon") || display.contains("icon") || desc.starts_with("icons for") || desc.contains("file icon theme") || desc.contains("product icon"))
        && !display.contains("color")
        && !display.contains("colour")
        && !desc.contains("color theme")
        && !desc.contains("colour theme")
        && !desc.contains("dark & light theme")
        && !desc.contains("dark and light theme");
    if looks_like_icons {
        return true;
    }

    let mentions_theme = name.contains("theme")
        || display.contains("theme")
        || desc.contains("theme")
        || desc.contains("color")
        || desc.contains("colour")
        || desc.contains("dark")
        || desc.contains("light")
        || desc.contains("pastel");
    !mentions_theme
}

fn parse_search_response(body: SearchResponse, browsing: bool) -> MarketplacePage {
    let fetched = body.extensions.len() as u32;
    let next_offset = body.offset.saturating_add(fetched);
    let themes = body
        .extensions
        .into_iter()
        .filter(|ext| !ext.deprecated)
        .filter(|ext| !browsing || !is_likely_non_color_theme(ext))
        .filter_map(|ext| {
            let download_url = ext.files.download.filter(|u| validate_open_vsx_url(u).is_ok())?;
            if ext.namespace.trim().is_empty() || ext.name.trim().is_empty() {
                return None;
            }
            let display_name = ext
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(&ext.name)
                .to_owned();
            let description = ext.description.as_deref().map(str::trim).unwrap_or("").to_owned();
            let id = format!("{}.{}", ext.namespace, ext.name);
            let page_url = format!("https://{ALLOWED_HOST}/extension/{}/{}", ext.namespace, ext.name);
            Some(MarketplaceTheme {
                id,
                namespace: ext.namespace,
                name: ext.name,
                display_name,
                description,
                version: ext.version,
                downloads: ext.download_count,
                verified: ext.verified,
                icon_url: clean_icon_url(ext.files.icon),
                download_url,
                page_url,
            })
        })
        .collect();
    MarketplacePage {
        themes,
        total: body.total_size,
        next_offset,
        has_more: fetched > 0 && next_offset < body.total_size,
    }
}

/// Searches Open VSX for VS Code colour theme extensions (or lists popular ones when `query` is blank).
pub async fn search(query: &str, offset: u32) -> Result<MarketplacePage> {
    let trimmed = query.trim();
    let browsing = trimmed.is_empty();
    let size = if browsing { BROWSE_SIZE } else { SEARCH_SIZE };

    let mut url = reqwest::Url::parse(API_SEARCH)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("category", "Themes");
        pairs.append_pair("size", &size.to_string());
        pairs.append_pair("offset", &offset.to_string());
        if browsing {
            pairs.append_pair("sortBy", "downloadCount");
            pairs.append_pair("sortOrder", "desc");
        } else {
            pairs.append_pair("query", trimmed);
            pairs.append_pair("sortBy", "relevance");
            pairs.append_pair("sortOrder", "desc");
        }
    }

    let response = http_client(REQUEST_TIMEOUT)?
        .get(url)
        .send()
        .await
        .context("Couldn't reach Open VSX")?;
    if !response.status().is_success() {
        bail!("Open VSX returned {}", response.status());
    }
    let body: SearchResponse = response.json().await.context("Couldn't read Open VSX response")?;
    Ok(parse_search_response(body, browsing))
}

/// Downloads a `.vsix` archive from Open VSX, enforcing host and size limits.
pub async fn download_vsix(url: &str) -> Result<Vec<u8>> {
    let parsed = validate_open_vsx_url(url)?;
    let response = http_client(DOWNLOAD_TIMEOUT)?
        .get(parsed)
        .send()
        .await
        .context("Couldn't download the theme from Open VSX")?;
    if !response.status().is_success() {
        bail!("Open VSX returned {} while downloading the theme", response.status());
    }
    if let Some(len) = response.content_length()
        && len > MAX_VSIX_BYTES as u64
    {
        bail!("That extension is larger than 20 MB.");
    }
    let mut out = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.context("Download interrupted")?;
        if out.len().saturating_add(chunk.len()) > MAX_VSIX_BYTES {
            bail!("That extension is larger than 20 MB.");
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_open_vsx_urls_only() {
        assert!(validate_open_vsx_url("https://open-vsx.org/api/Catppuccin/catppuccin-vsc/3.16.0/file/Catppuccin.catppuccin-vsc-3.16.0.vsix").is_ok());
        assert!(validate_open_vsx_url("http://open-vsx.org/api/foo/bar").is_err());
        assert!(validate_open_vsx_url("https://evil.example/api/foo/bar").is_err());
        assert!(validate_open_vsx_url("https://open-vsx.org/extension/foo/bar").is_err());
    }

    #[test]
    fn filters_icon_packs_and_deprecated_extensions_when_browsing() {
        let body: SearchResponse = serde_json::from_value(serde_json::json!({
            "offset": 0,
            "totalSize": 4,
            "extensions": [
                {
                    "namespace": "PKief",
                    "name": "material-icon-theme",
                    "displayName": "Material Icon Theme",
                    "description": "Material Design Icons for Visual Studio Code",
                    "version": "5.0.0",
                    "downloadCount": 7000000,
                    "verified": true,
                    "deprecated": false,
                    "files": { "download": "https://open-vsx.org/api/PKief/material-icon-theme/5.0.0/file/a.vsix" }
                },
                {
                    "namespace": "ms-vscode",
                    "name": "powershell",
                    "displayName": "PowerShell",
                    "description": "Develop PowerShell modules, commands and scripts in Visual Studio Code!",
                    "version": "2025.4.0",
                    "downloadCount": 2800000,
                    "verified": true,
                    "deprecated": false,
                    "files": { "download": "https://open-vsx.org/api/ms-vscode/powershell/2025.4.0/file/b.vsix" }
                },
                {
                    "namespace": "Catppuccin",
                    "name": "catppuccin-vsc",
                    "displayName": "Catppuccin for VSCode",
                    "description": "Soothing pastel theme for VSCode",
                    "version": "3.16.0",
                    "downloadCount": 900000,
                    "verified": true,
                    "deprecated": false,
                    "files": {
                        "download": "https://open-vsx.org/api/Catppuccin/catppuccin-vsc/3.16.0/file/c.vsix",
                        "icon": "https://open-vsx.org/api/Catppuccin/catppuccin-vsc/3.16.0/file/icon.png"
                    }
                },
                {
                    "namespace": "old",
                    "name": "deprecated-theme",
                    "displayName": "Old Theme",
                    "description": "Color theme",
                    "version": "1.0.0",
                    "downloadCount": 100,
                    "verified": false,
                    "deprecated": true,
                    "files": { "download": "https://open-vsx.org/api/old/deprecated-theme/1.0.0/file/d.vsix" }
                }
            ]
        }))
        .unwrap();

        let page = parse_search_response(body, true);
        assert_eq!(page.themes.len(), 1);
        assert_eq!(page.themes[0].id, "Catppuccin.catppuccin-vsc");
        assert_eq!(page.themes[0].page_url, "https://open-vsx.org/extension/Catppuccin/catppuccin-vsc");
        assert_eq!(page.next_offset, 4);
        assert!(!page.has_more);
    }
}
