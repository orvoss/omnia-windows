//! A toast's picture: the chat's photo cut into a circle with the network's badge over its bottom right corner, like
//! the avatars in omnia's chat list (`NetworkBadge`). Toasts can only show picture files, and only PNG, JPEG and GIF,
//! so the picture is drawn here (with resvg) and saved as a PNG. Drawn the same everywhere, so it's tested on Linux.

use resvg::{tiny_skia, usvg};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::LazyLock;

/// The picture's size: Windows shows it at 48 px, twice that for high DPI screens.
pub const SIZE: u32 = 96;

/// The badge's side, as a share of the picture's (the chat list's avatars use about the same).
const BADGE: f32 = 0.42;
/// The see-through gap around the badge, so it looks cut out of the photo.
const GAP: f32 = 3.0;

/// The network logos, shared with the UI (`ui/src/lib/network-logos.json`): drawn white on a 24 x 24 box.
#[derive(Deserialize)]
struct Logo {
    d: String,
    transform: Option<String>,
    #[serde(rename = "evenOdd", default)]
    even_odd: bool,
}

static LOGOS: LazyLock<HashMap<String, Logo>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../ui/src/lib/network-logos.json")).expect("the network logos are valid JSON")
});

/// How a network's badge looks: its colour (one) or gradient (several, bottom left to top right) and its logo.
#[derive(Clone, Debug)]
pub struct Badge {
    /// `#RRGGBB` or Android's `#AARRGGBB` (the alpha is dropped).
    pub colors: Vec<String>,
    /// A key of the logos (`NetworkInfo::icon`).
    pub icon: String,
}

/// The picture as PNG bytes: `photo` (PNG, JPEG, GIF or WebP bytes) in a circle, with `badge` on its corner. Without
/// a photo, the badge alone fills the picture. `None` with neither, or if the photo can't be read.
pub fn toast_picture(photo: Option<&[u8]>, badge: Option<&Badge>) -> Option<Vec<u8>> {
    let svg = picture_svg(photo, badge)?;
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())
        .inspect_err(|e| tracing::debug!("Couldn't read a toast picture's SVG: {e}"))
        .ok()?;
    let mut pixmap = tiny_skia::Pixmap::new(SIZE, SIZE)?;
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pixmap.as_mut());
    pixmap.encode_png().ok()
}

fn picture_svg(photo: Option<&[u8]>, badge: Option<&Badge>) -> Option<String> {
    let size = SIZE as f32;
    let mut defs = String::new();
    let mut body = String::new();
    match (photo, badge) {
        (None, None) => return None,
        (None, Some(badge)) => body.push_str(&badge_svg(badge, 0.0, size, &mut defs)?),
        (Some(photo), badge) => {
            let mime = image_type(photo)?;
            let half = size / 2.0;
            defs.push_str(&format!(r#"<clipPath id="round"><circle cx="{half}" cy="{half}" r="{half}"/></clipPath>"#));
            let badge_size = (size * BADGE).round();
            let at = size - badge_size;
            let mut photo_attrs = r#"clip-path="url(#round)""#.to_owned();
            if badge.is_some() {
                // The gap: the photo is masked away around the badge.
                let (gap_at, gap_size) = (at - GAP, badge_size + 2.0 * GAP);
                let r = gap_size * 0.28;
                defs.push_str(&format!(
                    r##"<mask id="gap" maskUnits="userSpaceOnUse" x="0" y="0" width="{size}" height="{size}"><rect width="{size}" height="{size}" fill="#fff"/><rect x="{gap_at}" y="{gap_at}" width="{gap_size}" height="{gap_size}" rx="{r}" fill="#000"/></mask>"##
                ));
                photo_attrs.push_str(r#" mask="url(#gap)""#);
            }
            body.push_str(&format!(
                r#"<g {photo_attrs}><image width="{size}" height="{size}" preserveAspectRatio="xMidYMid slice" href="data:{mime};base64,{}"/></g>"#,
                base64(photo)
            ));
            if let Some(badge) = badge {
                body.push_str(&badge_svg(badge, at, badge_size, &mut defs)?);
            }
        }
    }
    Some(format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" viewBox="0 0 {size} {size}"><defs>{defs}</defs>{body}</svg>"#
    ))
}

/// The badge at (`at`, `at`), `side` square: a rounded square in the network's colours with the logo in white.
fn badge_svg(badge: &Badge, at: f32, side: f32, defs: &mut String) -> Option<String> {
    let logo = LOGOS.get(&badge.icon)?;
    let colors: Vec<String> = badge.colors.iter().filter_map(|c| css_color(c)).collect();
    let fill = match colors.as_slice() {
        [] => return None,
        [one] => one.clone(),
        many => {
            let last = (many.len() - 1) as f32;
            let stops: String = many
                .iter()
                .enumerate()
                .map(|(i, c)| format!(r#"<stop offset="{}" stop-color="{c}"/>"#, i as f32 / last))
                .collect();
            defs.push_str(&format!(r#"<linearGradient id="badge" x1="0" y1="1" x2="1" y2="0">{stops}</linearGradient>"#));
            "url(#badge)".to_owned()
        }
    };
    let rule = if logo.even_odd { r#" fill-rule="evenodd""# } else { "" };
    let transform = logo.transform.as_deref().map(|t| format!(r#" transform="{t}""#)).unwrap_or_default();
    Some(format!(
        r##"<rect x="{at}" y="{at}" width="{side}" height="{side}" rx="{}" fill="{fill}"/><g transform="translate({at} {at}) scale({})"><path d="{}" fill="#fff"{rule}{transform}/></g>"##,
        side * 0.28,
        side / 24.0,
        logo.d
    ))
}

/// `#RRGGBB` from `#RRGGBB` or `#AARRGGBB`.
fn css_color(color: &str) -> Option<String> {
    let hex = color.strip_prefix('#')?;
    let rgb = match hex.len() {
        6 => hex,
        8 => &hex[2..],
        _ => return None,
    };
    rgb.chars().all(|c| c.is_ascii_hexdigit()).then(|| format!("#{rgb}"))
}

/// The picture's type, from its first bytes.
fn image_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF8") {
        Some("image/gif")
    } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> tiny_skia::Pixmap {
        tiny_skia::Pixmap::decode_png(png).unwrap()
    }

    fn px(p: &tiny_skia::Pixmap, x: u32, y: u32) -> [u8; 4] {
        let c = p.pixel(x, y).unwrap().demultiply();
        [c.red(), c.green(), c.blue(), c.alpha()]
    }

    /// A one-colour square photo.
    fn photo(rgb: [u8; 3]) -> Vec<u8> {
        let mut p = tiny_skia::Pixmap::new(40, 40).unwrap();
        p.fill(tiny_skia::Color::from_rgba8(rgb[0], rgb[1], rgb[2], 255));
        p.encode_png().unwrap()
    }

    fn whatsapp() -> Badge {
        Badge { colors: vec!["#FF25D366".into()], icon: "whatsapp".into() }
    }

    #[test]
    fn every_logo_is_known() {
        for icon in ["whatsapp", "signal", "telegram", "googlemessages", "instagram", "messenger", "discord", "linkedin"] {
            assert!(LOGOS.contains_key(icon), "{icon}");
        }
    }

    #[test]
    fn the_photo_is_round_with_the_badge_on_its_corner_and_a_gap_around_it() {
        let picture = decode(&toast_picture(Some(&photo([200, 10, 10])), Some(&whatsapp())).unwrap());
        assert_eq!((picture.width(), picture.height()), (SIZE, SIZE));
        // The circle's corners are see-through, its middle the photo.
        assert_eq!(px(&picture, 1, 1)[3], 0);
        assert_eq!(px(&picture, 48, 48), [200, 10, 10, 255]);
        // The badge's edge is WhatsApp's green (its middle is the white logo).
        assert_eq!(px(&picture, 76, 94), [0x25, 0xd3, 0x66, 255]);
        // Just outside the badge, the gap.
        assert_eq!(px(&picture, 54, 70)[3], 0);
    }

    #[test]
    fn without_a_photo_the_badge_fills_the_picture() {
        let picture = decode(&toast_picture(None, Some(&whatsapp())).unwrap());
        assert_eq!(px(&picture, 3, 48), [0x25, 0xd3, 0x66, 255]);
        assert!(toast_picture(None, None).is_none());
    }

    #[test]
    fn a_photo_without_a_network_is_just_round() {
        let picture = decode(&toast_picture(Some(&photo([10, 10, 200])), None).unwrap());
        assert_eq!(px(&picture, 75, 75), [10, 10, 200, 255]);
        assert_eq!(px(&picture, 95, 95)[3], 0);
    }

    #[test]
    fn gradients_and_unreadable_photos() {
        let instagram = Badge { colors: vec!["#FEDA75".into(), "#4F5BD5".into()], icon: "instagram".into() };
        let picture = decode(&toast_picture(None, Some(&instagram)).unwrap());
        // Bottom left is the first colour, top right the last.
        let (bl, tr) = (px(&picture, 10, 86), px(&picture, 86, 10));
        assert!(bl[0] > 0xe0 && tr[2] > 0xb0, "{bl:?} {tr:?}");
        assert!(toast_picture(Some(b"not a picture"), Some(&whatsapp())).is_none());
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
