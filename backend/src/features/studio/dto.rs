//! Wire contract for `studio`. Mirror in `mobile/src/features/studio/api`.
//!
//! Every count is a plain integer (never null, never NaN), so a creator with
//! no content gets zeros.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::features::posts::dto::ImageVariants;

#[derive(Debug, Deserialize)]
pub struct ContentQuery {
    pub kind: Option<String>,
    pub visibility: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct AnalyticsQuery {
    pub range: Option<String>,
}

/// One row of Studio Content: a reel, long video, or image post.
#[derive(Debug, Serialize)]
pub struct ContentItem {
    pub id: Uuid,
    /// `reel` | `video` | `post`.
    pub kind: String,
    /// Video title, or the post's caption.
    pub title: String,
    /// Video processing status; `null` for posts.
    pub status: Option<String>,
    /// `null` for posts (they have no visibility).
    pub visibility: Option<String>,
    /// Video thumbnail, or the post's original image.
    pub thumbnail_url: Option<String>,
    /// Posts only: downscaled image variants, `null` for videos and for
    /// posts without variants (see `posts::dto::ImageVariants`).
    pub image_variants: Option<ImageVariants>,
    pub created_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i32>,
    /// `null` for posts (no view tracking).
    pub view_count: Option<i64>,
    pub like_count: i64,
    pub comment_count: i64,
    /// Why transcoding failed, when `status = failed`.
    pub failure_reason: Option<String>,
    /// Metadata/visibility can be edited (videos only).
    pub can_edit: bool,
    pub can_delete: bool,
}

#[derive(Debug, Serialize)]
pub struct DashboardResponse {
    pub subscribers: i64,
    pub totals: LifetimeTotals,
    pub last_28_days: RangeTotals,
    /// The five most recent videos and reels with their stats.
    pub recent_content: Vec<ContentItem>,
    /// The five newest comments across the creator's content.
    pub latest_comments: Vec<StudioComment>,
}

#[derive(Debug, Serialize)]
pub struct LifetimeTotals {
    pub views: i64,
    pub watch_time_ms: i64,
    pub videos: i64,
    pub posts: i64,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct RangeTotals {
    pub views: i64,
    pub watch_time_ms: i64,
    pub subscribers_gained: i64,
}

#[derive(Debug, Serialize)]
pub struct AnalyticsResponse {
    pub totals: RangeTotals,
    /// One point per UTC day in the range, oldest first, gaps filled with 0.
    pub series: Vec<SeriesPoint>,
    /// Up to five videos with the most views in the range.
    pub top_content: Vec<TopContent>,
}

#[derive(Debug, Serialize)]
pub struct SeriesPoint {
    /// `YYYY-MM-DD` (UTC).
    pub date: String,
    pub views: i64,
    pub watch_time_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct TopContent {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub views: i64,
    pub watch_time_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct StudioComment {
    pub id: Uuid,
    pub body: String,
    pub created_at: DateTime<Utc>,
    /// Set for replies: the top-level comment replied to.
    pub parent_id: Option<Uuid>,
    pub author: CommentAuthor,
    pub target: CommentTarget,
}

#[derive(Debug, Serialize)]
pub struct CommentAuthor {
    pub id: Uuid,
    pub username: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CommentTarget {
    /// `reel` | `video` | `post`.
    pub kind: String,
    pub id: Uuid,
    pub title: String,
}

/// Channel customization and defaults (Studio Customization + Settings).
#[derive(Debug, Serialize)]
pub struct SettingsResponse {
    pub display_name: Option<String>,
    pub bio: String,
    pub avatar_key: Option<String>,
    pub avatar_url: Option<String>,
    pub banner_key: Option<String>,
    pub banner_url: Option<String>,
    /// Visibility new uploads start with.
    pub default_visibility: String,
}

/// Partial update: absent = keep; `null` clears nullable fields.
#[derive(Debug, Deserialize)]
pub struct UpdateSettingsRequest {
    #[serde(
        default,
        deserialize_with = "crate::features::profiles::dto::opt_field"
    )]
    pub display_name: Option<Option<String>>,
    #[serde(default)]
    pub bio: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::features::profiles::dto::opt_field"
    )]
    pub avatar_key: Option<Option<String>>,
    #[serde(
        default,
        deserialize_with = "crate::features::profiles::dto::opt_field"
    )]
    pub banner_key: Option<Option<String>>,
    #[serde(default)]
    pub default_visibility: Option<String>,
}
