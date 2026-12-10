//! Who may fetch which stored object at `/media/*`.
//!
//! Only video media is ever restricted. Everything under `videos/<id>/`
//! belongs to video `<id>` (HLS output, thumbnail): it is public when the
//! video is `ready` and `public`, otherwise a signed token scoped to
//! `videos/<id>/` is required. Keys under `videos/<x>/` where `<x>` is not a
//! video (the `videos/<user>/<video>/source.*` upload area, deleted videos)
//! always need a token, and none is ever issued for them. Every other prefix
//! (`posts/`, `avatars/`, `banners/`, `live/`, …) is public.

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;

/// How a media URL must be issued.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaAccess {
    /// Plain URL, cacheable by anyone.
    Public,
    /// Signed URL whose token covers `scope`.
    Restricted { scope: String },
}

/// Token scope covering all media of video `id`.
pub fn video_scope(id: Uuid) -> String {
    format!("videos/{id}/")
}

/// Access for a video's media given its visibility and status.
pub fn for_video(id: Uuid, visibility: Option<&str>, status: Option<&str>) -> MediaAccess {
    if visibility == Some("public") && status == Some("ready") {
        MediaAccess::Public
    } else {
        MediaAccess::Restricted {
            scope: video_scope(id),
        }
    }
}

/// The `<id>` of a `videos/<id>/…` key, if the key is shaped like one.
/// `Some(None)` means "under `videos/` but the segment is not a uuid".
fn video_segment(key: &str) -> Option<Option<Uuid>> {
    let rest = key.strip_prefix("videos/")?;
    let segment = rest.split('/').next().unwrap_or_default();
    Some(segment.parse().ok())
}

/// Whether reading `key` without a token is refused.
pub async fn requires_token(db: &PgPool, key: &str) -> Result<bool, AppError> {
    let Some(segment) = video_segment(key) else {
        return Ok(false);
    };
    let Some(id) = segment else {
        return Ok(true);
    };
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT visibility, status FROM videos WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?;
    Ok(match row {
        Some((visibility, status)) => {
            for_video(id, Some(&visibility), Some(&status)) != MediaAccess::Public
        }
        None => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ready_public_videos_are_public() {
        let id = Uuid::new_v4();
        assert_eq!(
            for_video(id, Some("public"), Some("ready")),
            MediaAccess::Public
        );
        for (v, s) in [
            ("unlisted", "ready"),
            ("private", "ready"),
            ("public", "processing"),
            ("public", "failed"),
        ] {
            assert_eq!(
                for_video(id, Some(v), Some(s)),
                MediaAccess::Restricted {
                    scope: format!("videos/{id}/")
                },
                "{v}/{s}"
            );
        }
        assert_ne!(for_video(id, None, None), MediaAccess::Public);
    }

    #[test]
    fn key_shapes() {
        let id = Uuid::new_v4();
        assert_eq!(
            video_segment(&format!("videos/{id}/hls/master.m3u8")),
            Some(Some(id))
        );
        assert_eq!(video_segment("videos/not-a-uuid/x.ts"), Some(None));
        assert_eq!(video_segment("videos/"), Some(None));
        assert_eq!(video_segment("posts/u/a.jpg"), None);
        assert_eq!(video_segment("live/abc/index.m3u8"), None);
        assert_eq!(video_segment("xvideos/a"), None);
    }
}
