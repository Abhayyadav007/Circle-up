//! Pure validation of a product tag set. No I/O; unit-tested directly.

use serde::Deserialize;
use uuid::Uuid;

use crate::core::error::AppError;

/// Products one video, reel or post can carry.
pub const TAGS_MAX: usize = 10;

/// One tag in a `PUT …/products` body.
#[derive(Debug, Clone, Deserialize)]
pub struct TagInput {
    pub product_id: Uuid,
    /// Where in the video the product appears (videos/reels only).
    #[serde(default)]
    pub timecode_ms: Option<i64>,
}

/// What is being tagged.
#[derive(Debug, Clone, Copy)]
pub enum Target {
    /// A video or reel; `duration_ms` is unknown until transcoded.
    Video {
        duration_ms: Option<i32>,
    },
    Post,
}

pub fn validate_tags(tags: &[TagInput], target: Target) -> Result<(), AppError> {
    if tags.len() > TAGS_MAX {
        return Err(AppError::bad_request("at most 10 products can be tagged"));
    }
    for (i, t) in tags.iter().enumerate() {
        if tags[..i].iter().any(|o| o.product_id == t.product_id) {
            return Err(AppError::bad_request("a product is tagged twice"));
        }
        let Some(tc) = t.timecode_ms else { continue };
        let max = match target {
            Target::Post => {
                return Err(AppError::bad_request("posts cannot have timecodes"));
            }
            Target::Video { duration_ms } => duration_ms.map_or(i64::from(i32::MAX), i64::from),
        };
        if !(0..=max).contains(&tc) {
            return Err(AppError::bad_request(
                "timecode_ms must fall inside the video",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn tag(n: u128, timecode_ms: Option<i64>) -> TagInput {
        TagInput {
            product_id: Uuid::from_u128(n),
            timecode_ms,
        }
    }

    #[test]
    fn empty_set_clears_tags() {
        assert!(validate_tags(&[], Target::Video { duration_ms: None }).is_ok());
    }

    #[test]
    fn at_most_ten_tags() {
        let ten: Vec<_> = (0..10).map(|n| tag(n, None)).collect();
        assert!(validate_tags(&ten, Target::Post).is_ok());
        let eleven: Vec<_> = (0..11).map(|n| tag(n, None)).collect();
        assert!(validate_tags(&eleven, Target::Post).is_err());
    }

    #[test]
    fn duplicate_products_are_rejected() {
        assert!(validate_tags(
            &[tag(1, None), tag(1, Some(5))],
            Target::Video { duration_ms: None }
        )
        .is_err());
    }

    #[test]
    fn posts_cannot_have_timecodes() {
        assert!(validate_tags(&[tag(1, Some(0))], Target::Post).is_err());
    }

    #[test]
    fn timecodes_must_fall_inside_the_video() {
        let video = Target::Video {
            duration_ms: Some(60_000),
        };
        assert!(validate_tags(&[tag(1, Some(0)), tag(2, Some(60_000))], video).is_ok());
        assert!(validate_tags(&[tag(1, Some(-1))], video).is_err());
        assert!(validate_tags(&[tag(1, Some(60_001))], video).is_err());
        // Unknown duration (still processing): any non-negative timecode within bounds.
        let unknown = Target::Video { duration_ms: None };
        assert!(validate_tags(&[tag(1, Some(3_600_000))], unknown).is_ok());
        assert!(validate_tags(&[tag(1, Some(i64::from(i32::MAX) + 1))], unknown).is_err());
    }
}
