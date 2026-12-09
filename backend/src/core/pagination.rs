//! Cursor-based pagination shared by the feed, comments, followers, etc.
//!
//! A cursor encodes `(created_at, id)` of the last item seen, base64'd. This is
//! stable under inserts (unlike `OFFSET`) and cheap to index.

use base64::Engine;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::AppError;

/// Query params accepted by any paginated endpoint: `?limit=20&cursor=...`.
#[derive(Debug, Deserialize)]
pub struct PageParams {
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

impl PageParams {
    /// Clamp the caller's limit into `[1, 50]`, defaulting to 20.
    pub fn limit(&self) -> i64 {
        self.limit.unwrap_or(20).clamp(1, 50)
    }

    pub fn decode_cursor(&self) -> Result<Option<Cursor>, AppError> {
        self.cursor.as_deref().map(Cursor::decode).transpose()
    }
}

/// The `(created_at, id)` keyset position.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cursor {
    pub created_at: DateTime<Utc>,
    pub id: Uuid,
}

impl Cursor {
    pub fn encode(&self) -> String {
        let raw = format!("{}|{}", self.created_at.timestamp_micros(), self.id);
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw)
    }

    pub fn decode(s: &str) -> Result<Self, AppError> {
        let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(s)
            .map_err(|_| AppError::bad_request("invalid cursor"))?;
        let raw = String::from_utf8(bytes).map_err(|_| AppError::bad_request("invalid cursor"))?;
        let (ts, id) = raw
            .split_once('|')
            .ok_or_else(|| AppError::bad_request("invalid cursor"))?;
        let micros: i64 = ts
            .parse()
            .map_err(|_| AppError::bad_request("invalid cursor"))?;
        Ok(Cursor {
            created_at: DateTime::from_timestamp_micros(micros)
                .ok_or_else(|| AppError::bad_request("invalid cursor"))?,
            id: id
                .parse()
                .map_err(|_| AppError::bad_request("invalid cursor"))?,
        })
    }
}

/// Standard paginated response envelope.
#[derive(Debug, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    /// Pass back as `?cursor=` to fetch the next page. `None` = end of list.
    pub next_cursor: Option<String>,
}

impl<T> Page<T> {
    /// Build a page from `limit + 1` fetched rows: if the extra row is present,
    /// there's a next page. `cursor_of` extracts the keyset from an item.
    pub fn build(mut rows: Vec<T>, limit: i64, cursor_of: impl Fn(&T) -> Cursor) -> Self {
        let has_more = rows.len() as i64 > limit;
        if has_more {
            rows.truncate(limit as usize);
        }
        let next_cursor = has_more
            .then(|| rows.last().map(|r| cursor_of(r).encode()))
            .flatten();
        Page {
            items: rows,
            next_cursor,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    fn params(limit: Option<i64>, cursor: Option<&str>) -> PageParams {
        PageParams {
            limit,
            cursor: cursor.map(str::to_string),
        }
    }

    fn b64(s: &str) -> String {
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(s)
    }

    #[test]
    fn limit_defaults_to_20_and_clamps_to_1_through_50() {
        assert_eq!(params(None, None).limit(), 20);
        assert_eq!(params(Some(0), None).limit(), 1);
        assert_eq!(params(Some(-5), None).limit(), 1);
        assert_eq!(params(Some(50), None).limit(), 50);
        assert_eq!(params(Some(51), None).limit(), 50);
        assert_eq!(params(Some(i64::MAX), None).limit(), 50);
    }

    #[test]
    fn cursor_round_trips_with_microsecond_precision() {
        let c = Cursor {
            created_at: DateTime::from_timestamp_micros(1_700_000_000_123_456).unwrap(),
            id: Uuid::from_u128(42),
        };
        let back = params(None, Some(&c.encode()))
            .decode_cursor()
            .unwrap()
            .unwrap();
        assert_eq!((back.created_at, back.id), (c.created_at, c.id));
        assert!(params(None, None).decode_cursor().unwrap().is_none());
    }

    #[test]
    fn malformed_cursors_are_bad_requests() {
        let id = Uuid::from_u128(1);
        for raw in [
            "!!not base64!!".to_string(),
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode([0xff, 0xfe]),
            b64("no-separator"),
            b64(&format!("abc|{id}")),
            b64(&format!("{}|{id}", i64::MAX)),
            b64("123|not-a-uuid"),
            String::new(),
        ] {
            let err = Cursor::decode(&raw).unwrap_err();
            assert!(
                matches!(err, AppError::BadRequest(ref m) if m == "invalid cursor"),
                "{raw}"
            );
        }
    }

    fn cur(n: &u32) -> Cursor {
        Cursor {
            created_at: DateTime::from_timestamp_micros(i64::from(*n)).unwrap(),
            id: Uuid::from_u128(u128::from(*n)),
        }
    }

    #[test]
    fn page_build_has_next_cursor_only_when_an_extra_row_was_fetched() {
        let exact = Page::build(vec![1u32, 2, 3], 3, cur);
        assert_eq!(exact.items, vec![1, 2, 3]);
        assert!(exact.next_cursor.is_none());

        let more = Page::build(vec![1u32, 2, 3, 4], 3, cur);
        assert_eq!(more.items, vec![1, 2, 3]);
        let next = Cursor::decode(more.next_cursor.as_deref().unwrap()).unwrap();
        assert_eq!(next.id, Uuid::from_u128(3), "cursor is the last item kept");

        let empty = Page::build(Vec::<u32>::new(), 3, cur);
        assert!(empty.items.is_empty() && empty.next_cursor.is_none());
    }
}
