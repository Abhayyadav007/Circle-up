//! Wire contract for `comments`. Mirror in `mobile/src/features/comments/api`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::AppError;

/// Longest comment, in characters.
pub const BODY_MAX_CHARS: usize = 1_000;

/// Trim a comment body and check it is 1–1000 characters.
pub fn validate_body(body: &str) -> Result<String, AppError> {
    let text = body.trim();
    if text.is_empty() || text.chars().count() > BODY_MAX_CHARS {
        return Err(AppError::bad_request("comment must be 1–1000 characters"));
    }
    Ok(text.to_string())
}

#[derive(Debug, Deserialize)]
pub struct CreateCommentRequest {
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct CommentAuthor {
    pub id: Uuid,
    pub username: String,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CommentView {
    pub id: Uuid,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub author: CommentAuthor,
    /// The top-level comment this replies to; `None` for top-level comments.
    /// Replies are one level deep: replying to a reply attaches to its parent.
    pub parent_id: Option<Uuid>,
    /// Number of replies (always 0 for a reply).
    pub reply_count: i64,
    /// True when the caller may delete this comment (its author, or the owner
    /// of the post/video it is on).
    pub can_delete: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_is_trimmed() {
        assert_eq!(validate_body("  hi  ").unwrap(), "hi");
    }

    #[test]
    fn blank_body_is_rejected() {
        assert!(validate_body("").is_err());
        assert!(validate_body(" \n\t ").is_err());
    }

    #[test]
    fn body_limit_counts_characters_not_bytes() {
        assert!(validate_body(&"é".repeat(1000)).is_ok());
        assert!(validate_body(&"x".repeat(1001)).is_err());
    }
}
