//! Photos, profiles, members and per-server roles.

use crate::model::{Member, Members, Profile};
use anyhow::{Context, Result, anyhow, bail};
use matrix_sdk::{
    Client, Room, RoomMemberships,
    deserialized_responses::RawAnySyncOrStrippedState,
    media::{MediaFormat, MediaRequestParameters, MediaThumbnailSettings},
    ruma::{
        MxcUri, OwnedMxcUri, OwnedRoomId, UInt, UserId,
        events::{StateEventType, room::MediaSource},
    },
};
use matrix_sdk_ui::spaces::SpaceService;
use std::collections::HashMap;
use std::io::Cursor;
use std::path::Path;

/// The custom state event that stores someone's role in a server.
/// State key: `user/` + the user ID. Content: `{"role": "Webmaster"}`.
///
/// Not the bare user ID: Matrix reserves state keys starting with `@` for that
/// user alone, so admins couldn't set anyone else's role.
pub const ROLE_EVENT: &str = "chat.pagr.role";
const ROLE_KEY_PREFIX: &str = "user/";

pub fn role_key(user: &UserId) -> String {
    format!("{ROLE_KEY_PREFIX}{user}")
}

/// Longest edge of an uploaded profile photo, in pixels.
pub const PHOTO_MAX: u32 = 512;
/// Largest photo file we accept before decoding.
pub const PHOTO_MAX_BYTES: u64 = 20 * 1024 * 1024;

/// Download a small thumbnail for an avatar.
pub async fn fetch_avatar(client: &Client, mxc: &str) -> Result<Vec<u8>> {
    let uri: &MxcUri = mxc.into();
    if !uri.is_valid() {
        bail!("not an mxc URI: {mxc}");
    }
    let request = MediaRequestParameters {
        source: MediaSource::Plain(OwnedMxcUri::from(mxc)),
        format: MediaFormat::Thumbnail(MediaThumbnailSettings::new(
            UInt::from(96u32),
            UInt::from(96u32),
        )),
    };
    Ok(client.media().get_media_content(&request, true).await?)
}

/// Decode any common image, shrink it, and re-encode as PNG. Re-encoding drops
/// EXIF (location, camera) and anything else riding along in the file.
pub fn prepare_photo(bytes: &[u8]) -> Result<Vec<u8>> {
    let img = image::load_from_memory(bytes).context("that file isn't an image pagr can read")?;
    let img = if img.width() > PHOTO_MAX || img.height() > PHOTO_MAX {
        img.thumbnail(PHOTO_MAX, PHOTO_MAX)
    } else {
        img
    };
    let mut out = Vec::new();
    img.to_rgba8()
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .context("encoding the photo")?;
    Ok(out)
}

pub async fn set_photo(client: &Client, path: &Path) -> Result<()> {
    let meta = std::fs::metadata(path).with_context(|| format!("can't read {}", path.display()))?;
    if meta.len() > PHOTO_MAX_BYTES {
        bail!("that file is over 20 MB");
    }
    let bytes = std::fs::read(path)?;
    let png = prepare_photo(&bytes)?;
    client
        .account()
        .upload_avatar(&mime::IMAGE_PNG, png)
        .await?;
    Ok(())
}

pub async fn my_profile(client: &Client) -> Result<Profile> {
    let user_id = client
        .user_id()
        .ok_or_else(|| anyhow!("not logged in"))?
        .to_owned();
    let account = client.account();
    let name = account.get_display_name().await.unwrap_or(None);
    let avatar = account
        .get_avatar_url()
        .await
        .unwrap_or(None)
        .map(|u| u.to_string());
    Ok(Profile {
        user_id,
        name,
        avatar,
    })
}

/// Where roles for this room live: its first server, or the room itself.
pub async fn role_source(client: &Client, spaces: &SpaceService, room: &Room) -> Room {
    if room.is_space() {
        return room.clone();
    }
    for id in spaces.joined_parent_ids_of_child(room.room_id()).await {
        if let Some(space) = client.get_room(&id) {
            return space;
        }
    }
    room.clone()
}

/// Roles stored in a room, by user ID.
pub async fn roles(room: &Room) -> Result<HashMap<String, String>> {
    let mut out = HashMap::new();
    for raw in room
        .get_state_events(StateEventType::from(ROLE_EVENT))
        .await?
    {
        let json = match &raw {
            RawAnySyncOrStrippedState::Sync(r) => r.json().get().to_owned(),
            RawAnySyncOrStrippedState::Stripped(r) => r.json().get().to_owned(),
        };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&json) else {
            continue;
        };
        let (Some(key), Some(role)) = (
            v.get("state_key").and_then(|k| k.as_str()),
            v.pointer("/content/role").and_then(|r| r.as_str()),
        ) else {
            continue;
        };
        let role = role.trim();
        if let Some(user) = key.strip_prefix(ROLE_KEY_PREFIX)
            && !role.is_empty()
        {
            out.insert(user.to_owned(), clip_role(role));
        }
    }
    Ok(out)
}

/// Roles are a short label, not an essay.
pub fn clip_role(role: &str) -> String {
    role.chars().take(32).collect()
}

pub async fn members(
    client: &Client,
    spaces: &SpaceService,
    room_id: &OwnedRoomId,
) -> Result<Members> {
    let room = client
        .get_room(room_id)
        .ok_or_else(|| anyhow!("unknown room"))?;
    let source = role_source(client, spaces, &room).await;
    let roles = roles(&source).await.unwrap_or_default();
    let me = client
        .user_id()
        .ok_or_else(|| anyhow!("not logged in"))?
        .to_owned();
    let can_set_roles = source
        .power_levels()
        .await
        .map(|pl| pl.user_can_send_state(&me, StateEventType::from(ROLE_EVENT)))
        .unwrap_or(false);

    let mut members: Vec<Member> = room
        .members(RoomMemberships::JOIN)
        .await?
        .into_iter()
        .map(|m| Member {
            user_id: m.user_id().to_owned(),
            name: m.name().to_owned(),
            avatar: m.avatar_url().map(|u| u.to_string()),
            role: roles.get(m.user_id().as_str()).cloned(),
        })
        .collect();
    members.sort_by_key(|m| (m.role.is_none(), m.name.to_lowercase()));

    let space = if source.room_id() != room.room_id() || room.is_space() {
        let name = source
            .display_name()
            .await
            .map(|n| n.to_string())
            .unwrap_or_default();
        Some((source.room_id().to_owned(), name))
    } else {
        None
    };
    Ok(Members {
        room: room_id.clone(),
        space,
        members,
        can_set_roles,
    })
}

pub async fn set_role(
    client: &Client,
    source: &OwnedRoomId,
    user: &UserId,
    role: &str,
) -> Result<()> {
    let room = client
        .get_room(source)
        .ok_or_else(|| anyhow!("unknown server"))?;
    let content = serde_json::json!({ "role": clip_role(role.trim()) });
    room.send_state_event_raw(ROLE_EVENT, &role_key(user), content)
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn photos_are_shrunk_and_reencoded_without_metadata() {
        // A 1200×800 JPEG with a fake EXIF segment.
        let img = image::RgbImage::from_pixel(1200, 800, image::Rgb([200, 30, 30]));
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
            .unwrap();
        let exif = b"\xFF\xE1\x00\x16Exif\x00\x00GPS-LAT-51.5-LON-0.1";
        let mut with_exif = jpeg[..2].to_vec();
        with_exif.extend_from_slice(exif);
        with_exif.extend_from_slice(&jpeg[2..]);

        let png = prepare_photo(&with_exif).unwrap();
        let out = image::load_from_memory(&png).unwrap();
        assert_eq!((out.width(), out.height()), (512, 341));
        assert!(!png.windows(7).any(|w| w == b"GPS-LAT"));
        assert_eq!(&png[1..4], b"PNG");
    }

    #[test]
    fn non_images_are_refused() {
        assert!(prepare_photo(b"not an image").is_err());
    }

    #[test]
    fn role_keys_never_start_with_at() {
        let key = role_key(matrix_sdk::ruma::user_id!("@bob:pagr.chat"));
        assert_eq!(key, "user/@bob:pagr.chat");
        assert!(!key.starts_with('@'));
    }

    #[test]
    fn roles_are_clipped() {
        assert_eq!(clip_role(&"x".repeat(100)).len(), 32);
    }
}
