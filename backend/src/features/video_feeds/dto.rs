//! Wire contract for `video_feeds`. Items are `videos::dto::VideoDto` in the
//! standard `Page` envelope.

use serde::Deserialize;

/// Query for `GET /videos`: pagination plus an optional title search.
#[derive(Debug, Deserialize)]
pub struct VideosQuery {
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub q: Option<String>,
}
