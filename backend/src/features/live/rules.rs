//! Pure validation and ingest rules for the live slice.

use crate::core::error::AppError;

pub const TITLE_MAX_CHARS: usize = 100;
pub const CHAT_MAX_CHARS: usize = 500;
pub const REASON_MAX_CHARS: usize = 500;

/// What to do with an uploaded segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SegmentDecision {
    /// The next expected segment: convert and store it.
    Accept,
    /// A replay of a stored segment with identical bytes: answer 200, no-op.
    AlreadyStored,
    /// Out of order or a changed replay: 409 with this message.
    Conflict(String),
}

/// `last_seq`: highest stored seq (None before the first). `stored_hash`: the
/// sha256 of the stored segment with this `seq`, if any.
pub fn segment_decision(
    last_seq: Option<i32>,
    seq: i32,
    stored_hash: Option<&str>,
    hash: &str,
) -> SegmentDecision {
    let expected = last_seq.map_or(0, |s| s + 1);
    match stored_hash {
        Some(h) if h == hash => SegmentDecision::AlreadyStored,
        Some(_) => SegmentDecision::Conflict(format!(
            "segment {seq} was already uploaded with different content"
        )),
        None if seq == expected => SegmentDecision::Accept,
        None => SegmentDecision::Conflict(format!("expected segment {expected}, got {seq}")),
    }
}

fn bounded(field: &str, raw: &str, max: usize, allow_newlines: bool) -> Result<String, AppError> {
    let text = raw.trim();
    if text.chars().count() > max {
        return Err(AppError::bad_request(format!(
            "{field} can be up to {max} characters"
        )));
    }
    if text
        .chars()
        .any(|c| c.is_control() && !(allow_newlines && c == '\n'))
    {
        return Err(AppError::bad_request(format!(
            "{field} contains control characters"
        )));
    }
    Ok(text.to_string())
}

pub fn validate_title(raw: &str) -> Result<String, AppError> {
    let title = bounded("title", raw, TITLE_MAX_CHARS, false)?;
    if title.is_empty() {
        return Err(AppError::bad_request("live streams need a title"));
    }
    Ok(title)
}

pub fn validate_chat(raw: &str) -> Result<String, AppError> {
    let body = bounded("message", raw, CHAT_MAX_CHARS, true)?;
    if body.is_empty() {
        return Err(AppError::bad_request("message can't be empty"));
    }
    Ok(body)
}

pub fn validate_reason(raw: Option<&str>) -> Result<String, AppError> {
    bounded("reason", raw.unwrap_or(""), REASON_MAX_CHARS, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_seq_is_accepted() {
        assert_eq!(
            segment_decision(None, 0, None, "h"),
            SegmentDecision::Accept
        );
        assert_eq!(
            segment_decision(Some(3), 4, None, "h"),
            SegmentDecision::Accept
        );
    }

    #[test]
    fn replay_with_same_bytes_is_idempotent() {
        assert_eq!(
            segment_decision(Some(3), 2, Some("h"), "h"),
            SegmentDecision::AlreadyStored
        );
    }

    #[test]
    fn replay_with_different_bytes_conflicts() {
        assert_eq!(
            segment_decision(Some(3), 2, Some("old"), "new"),
            SegmentDecision::Conflict(
                "segment 2 was already uploaded with different content".into()
            )
        );
    }

    #[test]
    fn gaps_and_negative_seqs_name_the_expected_seq() {
        assert_eq!(
            segment_decision(Some(3), 6, None, "h"),
            SegmentDecision::Conflict("expected segment 4, got 6".into())
        );
        assert_eq!(
            segment_decision(None, 1, None, "h"),
            SegmentDecision::Conflict("expected segment 0, got 1".into())
        );
        assert_eq!(
            segment_decision(Some(3), -1, None, "h"),
            SegmentDecision::Conflict("expected segment 4, got -1".into())
        );
    }

    #[test]
    fn titles_are_trimmed_and_bounded() {
        assert_eq!(validate_title("  Morning run  ").unwrap(), "Morning run");
        assert_eq!(validate_title("🎥 live").unwrap(), "🎥 live");
        assert!(validate_title("   ").is_err());
        assert!(validate_title(&"a".repeat(101)).is_err());
        assert!(
            validate_title(&"é".repeat(100)).is_ok(),
            "counts characters, not bytes"
        );
        assert!(validate_title("bad\u{0000}title").is_err());
    }

    #[test]
    fn chat_bodies_are_trimmed_bounded_and_printable() {
        assert_eq!(validate_chat("  hi 👋 ").unwrap(), "hi 👋");
        assert!(validate_chat("").is_err());
        assert!(validate_chat(" \n\t ").is_err());
        assert!(validate_chat(&"x".repeat(501)).is_err());
        assert!(validate_chat(&"字".repeat(500)).is_ok());
        assert!(validate_chat("ding\u{0007}").is_err());
        assert!(
            validate_chat("line one\nline two").is_ok(),
            "newlines are fine"
        );
    }

    #[test]
    fn report_reasons_are_optional_and_bounded() {
        assert_eq!(validate_reason(None).unwrap(), "");
        assert_eq!(validate_reason(Some(" spam ")).unwrap(), "spam");
        assert!(validate_reason(Some(&"r".repeat(501))).is_err());
    }
}
