//! The signed-in user's own profile (name and picture), shown at the top of Settings with a camera badge to change the
//! picture (omnia-android's `OmniaProfileHero`).

use anyhow::{Context, Result, bail};
use matrix_sdk::Client;
use serde::Serialize;

use super::media;

/// The user's name and picture.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MyProfile {
    pub display_name: Option<String>,
    /// An `mxc://` URL.
    pub avatar: Option<String>,
}

/// The profile as the server has it.
pub async fn get(client: &Client) -> Result<MyProfile> {
    let account = client.account();
    let display_name = account.get_display_name().await.context("reading your name")?;
    let avatar = account.get_avatar_url().await.context("reading your picture")?.map(|u| u.to_string());
    Ok(MyProfile { display_name, avatar })
}

/// Uploads `bytes` as the user's picture and returns its `mxc://` URL.
pub async fn set_avatar(client: &Client, bytes: Vec<u8>) -> Result<String> {
    let mime = checked_picture(&bytes)?;
    let uri = client.account().upload_avatar(&mime, bytes).await.context("changing your picture")?;
    Ok(uri.to_string())
}

/// The picture's MIME type, or why it can't be the user's picture.
fn checked_picture(bytes: &[u8]) -> Result<mime::Mime> {
    if bytes.len() > media::MAX_PHOTO_BYTES {
        bail!("That picture is too big (the most is 10 MB)");
    }
    let mime = media::sniff_image(bytes);
    if !media::is_uploadable_image(mime) {
        bail!("That isn't a picture omnia can use. Pick a PNG, JPEG, GIF or WebP file.");
    }
    Ok(mime.parse().expect("a valid MIME type"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_of_a_sensible_size_are_taken() {
        assert!(checked_picture(b"\x89PNG\r\n\x1a\n....").is_ok());
        assert!(checked_picture(b"<svg></svg>").is_err());
        assert!(checked_picture(&vec![0xFF; media::MAX_PHOTO_BYTES + 1]).is_err());
    }
}
