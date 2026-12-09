//! Wire contract for `videos`. `VideoDto` is the one shape every endpoint that
//! returns a video uses (feeds and Studio included). Mirror in
//! `mobile/src/features/videos/api` / `mobile/src/api/types.ts`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::config::VideoLimits;
use crate::core::error::AppError;

/// Longest title, in characters.
pub const TITLE_MAX_CHARS: usize = 100;
/// Longest description, in characters.
pub const DESCRIPTION_MAX_CHARS: usize = 5_000;

/// Accepted source container types and the extension stored in the key.
const SOURCE_TYPES: [(&str, &str); 2] = [("video/mp4", "mp4"), ("video/quicktime", "mov")];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VideoKind {
    Reel,
    Video,
}

impl VideoKind {
    pub fn as_str(self) -> &'static str {
        match self {
            VideoKind::Reel => "reel",
            VideoKind::Video => "video",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Visibility {
    Public,
    Unlisted,
    Private,
}

impl Visibility {
    pub fn as_str(self) -> &'static str {
        match self {
            Visibility::Public => "public",
            Visibility::Unlisted => "unlisted",
            Visibility::Private => "private",
        }
    }
}

/// `POST /videos/uploads`.
#[derive(Debug, Deserialize)]
pub struct CreateUploadRequest {
    pub kind: VideoKind,
    #[serde(default)]
    pub title: String,
    /// Size of the file the client is about to upload.
    pub size_bytes: i64,
    /// Duration the client measured, if known. Lets over-long reels/videos be
    /// rejected before any bytes move; the transcoder re-checks with ffprobe.
    #[serde(default)]
    pub duration_ms: Option<i64>,
    /// `video/mp4` (default) or `video/quicktime`.
    #[serde(default)]
    pub content_type: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    /// Defaults to the channel's `default_visibility`.
    #[serde(default)]
    pub visibility: Option<Visibility>,
}

/// A [`CreateUploadRequest`] that passed [`CreateUploadRequest::validate`].
#[derive(Debug)]
pub struct ValidUpload {
    pub kind: VideoKind,
    pub title: String,
    pub description: String,
    pub visibility: Option<Visibility>,
    pub content_type: String,
    pub extension: &'static str,
}

impl CreateUploadRequest {
    /// Apply the upload limits and field rules. Pure: no I/O.
    pub fn validate(&self, limits: &VideoLimits) -> Result<ValidUpload, AppError> {
        if self.size_bytes <= 0 {
            return Err(AppError::bad_request("size_bytes must be positive"));
        }
        if self.size_bytes as u64 > limits.max_bytes {
            return Err(AppError::bad_request(format!(
                "file too large: the limit is {} MB",
                limits.max_bytes / (1024 * 1024)
            )));
        }
        if let Some(ms) = self.duration_ms {
            check_duration(self.kind, ms, limits)?;
        }
        let content_type = self.content_type.as_deref().unwrap_or("video/mp4");
        let extension = SOURCE_TYPES
            .iter()
            .find(|(ct, _)| *ct == content_type)
            .map(|(_, ext)| *ext)
            .ok_or_else(|| {
                AppError::bad_request("content_type must be video/mp4 or video/quicktime")
            })?;
        let title = validate_title(self.kind, &self.title)?;
        let description = self.description.clone().unwrap_or_default();
        validate_description(&description)?;

        Ok(ValidUpload {
            kind: self.kind,
            title,
            description,
            visibility: self.visibility,
            content_type: content_type.to_string(),
            extension,
        })
    }
}

/// Reject a duration over the configured limit for `kind`. Used at upload
/// (client-reported) and again by the transcoder (ffprobe-measured).
pub fn check_duration(kind: VideoKind, ms: i64, limits: &VideoLimits) -> Result<(), AppError> {
    if ms < 0 {
        return Err(AppError::bad_request("duration_ms must not be negative"));
    }
    match kind {
        VideoKind::Reel if ms > i64::from(limits.reel_max_secs) * 1000 => {
            Err(AppError::bad_request(format!(
                "Reels can be up to {} seconds.",
                limits.reel_max_secs
            )))
        }
        VideoKind::Video if ms > i64::from(limits.max_secs) * 1000 => Err(AppError::bad_request(
            format!("Videos can be up to {}.", human_duration(limits.max_secs)),
        )),
        _ => Ok(()),
    }
}

fn human_duration(secs: u32) -> String {
    if secs.is_multiple_of(60) {
        format!("{} minutes", secs / 60)
    } else {
        format!("{secs} seconds")
    }
}

/// Trim and check a title. Long videos need one; reels may leave it empty.
pub fn validate_title(kind: VideoKind, title: &str) -> Result<String, AppError> {
    let title = title.trim();
    if title.chars().count() > TITLE_MAX_CHARS {
        return Err(AppError::bad_request(format!(
            "title can be up to {TITLE_MAX_CHARS} characters"
        )));
    }
    if title.is_empty() && kind == VideoKind::Video {
        return Err(AppError::bad_request("videos need a title"));
    }
    Ok(title.to_string())
}

pub fn validate_description(description: &str) -> Result<(), AppError> {
    if description.chars().count() > DESCRIPTION_MAX_CHARS {
        return Err(AppError::bad_request(format!(
            "description can be up to {DESCRIPTION_MAX_CHARS} characters"
        )));
    }
    Ok(())
}

/// Response of `POST /videos/uploads`: PUT the file to `upload_url` with
/// `upload_headers`, then call `POST /videos/{video_id}/finalize`.
#[derive(Debug, Serialize)]
pub struct CreateUploadResponse {
    pub video_id: Uuid,
    pub source_key: String,
    pub upload_url: String,
    pub upload_method: &'static str,
    pub upload_headers: Vec<(String, String)>,
    pub expires_in: u64,
}

/// `PATCH /videos/{id}`; omitted fields are left unchanged.
#[derive(Debug, Deserialize)]
pub struct UpdateVideoRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub visibility: Option<Visibility>,
}

/// Query for `GET /profiles/{username}/videos`.
#[derive(Debug, Deserialize)]
pub struct ListVideosQuery {
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub kind: Option<VideoKind>,
}

#[derive(Debug, Serialize)]
pub struct VideoAuthor {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

/// Canonical video representation. URLs are resolved from storage keys; the
/// source key never leaves the server.
#[derive(Debug, Serialize)]
pub struct VideoDto {
    pub id: Uuid,
    pub author: VideoAuthor,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub visibility: String,
    pub thumbnail_url: Option<String>,
    pub hls_url: Option<String>,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub published_at: Option<DateTime<Utc>>,
    pub like_count: i64,
    pub comment_count: i64,
    pub view_count: i64,
    pub viewer_has_liked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::VideoLimits;

    fn upload(kind: VideoKind, size_bytes: i64) -> CreateUploadRequest {
        CreateUploadRequest {
            kind,
            title: "Title".into(),
            size_bytes,
            duration_ms: None,
            content_type: None,
            description: None,
            visibility: None,
        }
    }

    fn limits() -> VideoLimits {
        VideoLimits::default()
    }

    #[test]
    fn upload_at_byte_limit_is_accepted_and_one_over_is_not() {
        let max = limits().max_bytes as i64;
        assert!(upload(VideoKind::Video, max).validate(&limits()).is_ok());
        let err = upload(VideoKind::Video, max + 1)
            .validate(&limits())
            .unwrap_err();
        assert!(err.to_string().contains("too large"), "{err}");
    }

    #[test]
    fn empty_or_negative_size_is_rejected() {
        assert!(upload(VideoKind::Video, 0).validate(&limits()).is_err());
        assert!(upload(VideoKind::Video, -5).validate(&limits()).is_err());
    }

    #[test]
    fn reel_duration_limit_uses_config_and_clear_message() {
        let mut req = upload(VideoKind::Reel, 10);
        req.duration_ms = Some(90_000);
        assert!(req.validate(&limits()).is_ok());
        req.duration_ms = Some(90_001);
        assert_eq!(
            req.validate(&limits()).unwrap_err().to_string(),
            "Reels can be up to 90 seconds."
        );
        let short = VideoLimits {
            reel_max_secs: 30,
            ..limits()
        };
        req.duration_ms = Some(31_000);
        assert_eq!(
            req.validate(&short).unwrap_err().to_string(),
            "Reels can be up to 30 seconds."
        );
    }

    #[test]
    fn long_video_duration_limit_is_15_minutes() {
        let mut req = upload(VideoKind::Video, 10);
        req.duration_ms = Some(900_000);
        assert!(req.validate(&limits()).is_ok());
        req.duration_ms = Some(900_001);
        assert_eq!(
            req.validate(&limits()).unwrap_err().to_string(),
            "Videos can be up to 15 minutes."
        );
    }

    #[test]
    fn content_type_maps_to_source_extension() {
        let mut req = upload(VideoKind::Video, 10);
        assert_eq!(req.validate(&limits()).unwrap().extension, "mp4");
        req.content_type = Some("video/quicktime".into());
        let ok = req.validate(&limits()).unwrap();
        assert_eq!(
            (ok.content_type.as_str(), ok.extension),
            ("video/quicktime", "mov")
        );
        req.content_type = Some("image/png".into());
        assert!(req.validate(&limits()).is_err());
    }

    #[test]
    fn title_is_trimmed_and_required_only_for_long_videos() {
        let mut req = upload(VideoKind::Video, 10);
        req.title = "  Hi  ".into();
        assert_eq!(req.validate(&limits()).unwrap().title, "Hi");
        req.title = "   ".into();
        assert!(req.validate(&limits()).is_err());
        req.kind = VideoKind::Reel;
        assert_eq!(req.validate(&limits()).unwrap().title, "");
    }

    #[test]
    fn title_and_description_lengths_are_capped() {
        assert!(validate_title(VideoKind::Video, &"é".repeat(100)).is_ok());
        assert!(validate_title(VideoKind::Video, &"é".repeat(101)).is_err());
        assert!(validate_description(&"x".repeat(5_000)).is_ok());
        assert!(validate_description(&"x".repeat(5_001)).is_err());
    }

    #[test]
    fn kind_and_visibility_use_lowercase_wire_names() {
        let v: Visibility = serde_json::from_str("\"unlisted\"").unwrap();
        assert_eq!(v, Visibility::Unlisted);
        assert_eq!(v.as_str(), "unlisted");
        assert!(serde_json::from_str::<Visibility>("\"friends\"").is_err());
        let k: VideoKind = serde_json::from_str("\"reel\"").unwrap();
        assert_eq!(k.as_str(), "reel");
        assert!(serde_json::from_str::<VideoKind>("\"live\"").is_err());
    }
}
