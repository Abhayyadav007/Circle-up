//! Pure rules for recording views. No I/O, so they are unit-tested directly.
//!
//! `can_view` is a deliberately small local copy of the video visibility rule
//! (public/unlisted: anyone; private: owner only; only `ready` videos play).
//! The videos slice owns the canonical `visible_to` SQL fragment; the manager
//! folds this into it when the slices are consolidated.

use uuid::Uuid;

use crate::core::error::AppError;

/// A signed-in viewer counts as one view per video within this many minutes.
pub const DEDUPE_WINDOW_MINUTES: i32 = 30;

/// Upper bound for one view's watch time (24 h). Keeps `watched_ms` inside
/// `INTEGER` and drops absurd client values; the repository further clamps to
/// the video's own duration when it is known.
pub const MAX_WATCHED_MS: i32 = 24 * 60 * 60 * 1000;

/// Whether `viewer` (None = signed out) may watch a video with these fields.
pub fn can_view(visibility: &str, status: &str, author_id: Uuid, viewer: Option<Uuid>) -> bool {
    if status != "ready" {
        return false;
    }
    match visibility {
        "public" | "unlisted" => true,
        "private" => viewer == Some(author_id),
        _ => false,
    }
}

/// Validate a client-reported watch time and clamp it to [`MAX_WATCHED_MS`].
pub fn validate_watched_ms(watched_ms: i64) -> Result<i32, AppError> {
    if watched_ms < 0 {
        return Err(AppError::bad_request("watched_ms must be zero or more"));
    }
    Ok(watched_ms.min(MAX_WATCHED_MS as i64) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn public_and_unlisted_ready_videos_are_viewable_by_anyone() {
        let author = Uuid::new_v4();
        assert!(can_view("public", "ready", author, None));
        assert!(can_view("unlisted", "ready", author, None));
        assert!(can_view("unlisted", "ready", author, Some(Uuid::new_v4())));
    }

    #[test]
    fn private_video_is_viewable_only_by_its_owner() {
        let author = Uuid::new_v4();
        assert!(!can_view("private", "ready", author, None));
        assert!(!can_view("private", "ready", author, Some(Uuid::new_v4())));
        assert!(can_view("private", "ready", author, Some(author)));
    }

    #[test]
    fn video_that_is_not_ready_cannot_be_viewed() {
        let author = Uuid::new_v4();
        for status in ["uploaded", "processing", "failed"] {
            assert!(
                !can_view("public", status, author, Some(author)),
                "{status}"
            );
        }
    }

    #[test]
    fn watched_ms_must_be_non_negative() {
        assert!(validate_watched_ms(-1).is_err());
        assert_eq!(validate_watched_ms(0).unwrap(), 0);
        assert_eq!(validate_watched_ms(12_345).unwrap(), 12_345);
    }

    #[test]
    fn watched_ms_is_capped_to_the_maximum_video_length() {
        assert_eq!(validate_watched_ms(i64::MAX).unwrap(), MAX_WATCHED_MS);
    }
}
