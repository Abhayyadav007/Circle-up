//! Wire contract for `views`. Mirror in `mobile/src/features/videos/api`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct RecordViewRequest {
    /// How much of the video this viewer has watched so far, in ms.
    pub watched_ms: i64,
}

#[derive(Debug, Serialize)]
pub struct RecordViewResponse {
    /// True when this call counted a new view; false when it only updated the
    /// watch time of this viewer's view from the last 30 minutes.
    pub counted: bool,
}
