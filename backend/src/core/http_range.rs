//! HTTP `Range` header handling for `/media/*` (RFC 9110 §14), pure logic.
//!
//! Decisions (see `docs/superpowers/specs/2026-12-10-media-privacy-design.md`):
//! * only the `bytes` unit; any other unit is ignored (full response);
//! * one range per request; a multi-range request gets the full body;
//! * malformed or unsatisfiable byte ranges answer `416`.

/// What to send for a request against a representation of `len` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeOutcome {
    /// `200` with the whole body.
    Full,
    /// `206` with bytes `start..=end` (inclusive, `end < len`).
    Partial { start: u64, end: u64 },
    /// `416` with `Content-Range: bytes */len`.
    Unsatisfiable,
}

/// Longest `Range` header we bother to parse.
const MAX_HEADER_LEN: usize = 200;

/// Decide the response for an optional `Range` header value.
pub fn resolve(header: Option<&str>, len: u64) -> RangeOutcome {
    let Some(header) = header else {
        return RangeOutcome::Full;
    };
    if header.len() > MAX_HEADER_LEN {
        return RangeOutcome::Full;
    }
    let Some((unit, spec)) = header.split_once('=') else {
        return RangeOutcome::Full;
    };
    if !unit.trim().eq_ignore_ascii_case("bytes") {
        return RangeOutcome::Full;
    }
    if spec.contains(',') {
        return RangeOutcome::Full;
    }
    match parse_spec(spec.trim(), len) {
        Some((start, end)) => RangeOutcome::Partial { start, end },
        None => RangeOutcome::Unsatisfiable,
    }
}

/// Parse one byte-range-spec; `None` when malformed or unsatisfiable.
fn parse_spec(spec: &str, len: u64) -> Option<(u64, u64)> {
    let (first, last) = spec.split_once('-')?;
    let (first, last) = (first.trim(), last.trim());
    let number = |s: &str| -> Option<u64> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    if len == 0 {
        return None;
    }
    if first.is_empty() {
        // Suffix range: the last `n` bytes.
        let n = number(last)?;
        if n == 0 {
            return None;
        }
        return Some((len.saturating_sub(n), len - 1));
    }
    let start = number(first)?;
    let end = if last.is_empty() {
        len - 1
    } else {
        number(last)?
    };
    if start > end || start >= len {
        return None;
    }
    Some((start, end.min(len - 1)))
}

/// `Content-Range` value for a partial response.
pub fn content_range(start: u64, end: u64, len: u64) -> String {
    format!("bytes {start}-{end}/{len}")
}

/// `Content-Range` value for a `416` response.
pub fn unsatisfied_range(len: u64) -> String {
    format!("bytes */{len}")
}

#[cfg(test)]
mod tests {
    use super::RangeOutcome::{Full, Partial, Unsatisfiable};
    use super::*;

    fn r(h: &str, len: u64) -> RangeOutcome {
        resolve(Some(h), len)
    }

    #[test]
    fn no_header_is_full() {
        assert_eq!(resolve(None, 10), Full);
    }

    #[test]
    fn closed_range() {
        assert_eq!(r("bytes=0-0", 10), Partial { start: 0, end: 0 });
        assert_eq!(r("bytes=2-5", 10), Partial { start: 2, end: 5 });
        assert_eq!(r("bytes=0-9", 10), Partial { start: 0, end: 9 });
    }

    #[test]
    fn end_past_the_last_byte_is_clamped() {
        assert_eq!(r("bytes=5-1000", 10), Partial { start: 5, end: 9 });
    }

    #[test]
    fn open_ended_range() {
        assert_eq!(r("bytes=7-", 10), Partial { start: 7, end: 9 });
        assert_eq!(r("bytes=0-", 10), Partial { start: 0, end: 9 });
    }

    #[test]
    fn suffix_range() {
        assert_eq!(r("bytes=-3", 10), Partial { start: 7, end: 9 });
        // A suffix longer than the file is the whole file, still a 206.
        assert_eq!(r("bytes=-50", 10), Partial { start: 0, end: 9 });
    }

    #[test]
    fn whitespace_and_case_are_tolerated() {
        assert_eq!(r(" bytes = 1 - 2 ", 10), Partial { start: 1, end: 2 });
        assert_eq!(r("Bytes=1-2", 10), Partial { start: 1, end: 2 });
    }

    #[test]
    fn unsatisfiable_ranges_are_416() {
        assert_eq!(r("bytes=10-", 10), Unsatisfiable);
        assert_eq!(r("bytes=10-20", 10), Unsatisfiable);
        assert_eq!(r("bytes=-0", 10), Unsatisfiable);
        // Any range against an empty file.
        assert_eq!(r("bytes=0-", 0), Unsatisfiable);
        assert_eq!(r("bytes=-5", 0), Unsatisfiable);
    }

    #[test]
    fn malformed_byte_ranges_are_416() {
        for h in [
            "bytes=",
            "bytes=-",
            "bytes=abc",
            "bytes=5-2",
            "bytes=1-2-3",
            "bytes=+1-2",
            "bytes=0x1-2",
            "bytes=１-２",
            "bytes=99999999999999999999999-",
        ] {
            assert_eq!(r(h, 10), Unsatisfiable, "{h:?}");
        }
    }

    #[test]
    fn other_units_and_huge_headers_are_ignored() {
        assert_eq!(r("items=0-1", 10), Full);
        assert_eq!(r("", 10), Full);
        assert_eq!(r(&format!("bytes=0-1{}", ",2-3".repeat(100)), 10), Full);
    }

    #[test]
    fn multiple_ranges_get_the_full_body() {
        assert_eq!(r("bytes=0-1,4-5", 10), Full);
        assert_eq!(r("bytes=0-1, -2", 10), Full);
    }

    #[test]
    fn content_range_values() {
        assert_eq!(content_range(0, 9, 10), "bytes 0-9/10");
        assert_eq!(unsatisfied_range(10), "bytes */10");
    }
}
