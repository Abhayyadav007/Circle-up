//! Wire contract for `posts`. `PostView` is also returned by the `feed` slice —
//! keep it stable. Mirror in `mobile/src/features/post/api`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
pub struct CreateUploadRequest {
    /// MIME type of the file to upload, e.g. `image/jpeg`.
    pub content_type: String,
}

#[derive(Debug, Deserialize)]
pub struct CreatePostRequest {
    /// The `key` returned by `POST /posts/uploads`.
    pub image_key: String,
    #[serde(default)]
    pub caption: Option<String>,
}

/// Author summary embedded in a post payload.
#[derive(Debug, Serialize)]
pub struct PostAuthor {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

/// Downscaled JPEGs of a post's image (`thumb` 320 px wide, `medium` 1080 px,
/// never upscaled). `null` on the wire for old posts or when generation
/// failed — clients then fall back to `image_url`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImageVariants {
    pub thumb_url: String,
    pub medium_url: String,
}

impl ImageVariants {
    /// Both keys resolved through `url`, or `None` unless both are set.
    pub fn from_keys(
        thumb_key: Option<&str>,
        medium_key: Option<&str>,
        url: impl Fn(&str) -> String,
    ) -> Option<Self> {
        Some(Self {
            thumb_url: url(thumb_key?),
            medium_url: url(medium_key?),
        })
    }
}

/// Canonical post representation used everywhere a post is returned.
#[derive(Debug, Serialize)]
pub struct PostView {
    pub id: Uuid,
    pub caption: String,
    /// The original upload.
    pub image_url: String,
    /// Downscaled JPEGs, or `null` (old post / generation failed).
    pub image_variants: Option<ImageVariants>,
    pub created_at: DateTime<Utc>,
    pub author: PostAuthor,
    pub like_count: i64,
    pub comment_count: i64,
    /// `true` when the authenticated caller has liked this post.
    pub liked_by_me: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(key: &str) -> String {
        format!("https://cdn.test/{key}")
    }

    #[test]
    fn image_variants_need_both_keys() {
        assert_eq!(ImageVariants::from_keys(None, None, url), None);
        assert_eq!(ImageVariants::from_keys(Some("t.jpg"), None, url), None);
        assert_eq!(ImageVariants::from_keys(None, Some("m.jpg"), url), None);
        assert_eq!(
            ImageVariants::from_keys(Some("t.jpg"), Some("m.jpg"), url),
            Some(ImageVariants {
                thumb_url: "https://cdn.test/t.jpg".into(),
                medium_url: "https://cdn.test/m.jpg".into(),
            })
        );
    }

    #[test]
    fn image_variants_serialize_per_contract() {
        let v = ImageVariants::from_keys(Some("t.jpg"), Some("m.jpg"), url);
        assert_eq!(
            serde_json::to_value(&v).unwrap(),
            serde_json::json!({
                "thumb_url": "https://cdn.test/t.jpg",
                "medium_url": "https://cdn.test/m.jpg",
            })
        );
        let none: Option<ImageVariants> = None;
        assert_eq!(serde_json::to_value(none).unwrap(), serde_json::Value::Null);
    }
}
