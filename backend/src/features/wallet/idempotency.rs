//! `Idempotency-Key` handling for money-moving requests.
//!
//! The key row is inserted in the *same* DB transaction as the money
//! movement. A concurrent duplicate blocks on the primary key until the first
//! commits (then replays its stored response) or rolls back (then proceeds).
//! Failed requests leave no key behind, so a client may retry them.

use axum::http::HeaderMap;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::core::error::AppError;

pub const HEADER: &str = "idempotency-key";
pub const MAX_KEY_LEN: usize = 128;

/// The required, bounded, printable-ASCII `Idempotency-Key` header.
pub fn key_from_headers(headers: &HeaderMap) -> Result<String, AppError> {
    let raw = headers
        .get(HEADER)
        .ok_or_else(|| AppError::bad_request("Idempotency-Key header is required"))?
        .as_bytes();
    if raw.is_empty() || raw.len() > MAX_KEY_LEN || !raw.iter().all(|b| b.is_ascii_graphic()) {
        return Err(AppError::bad_request(format!(
            "Idempotency-Key must be 1-{MAX_KEY_LEN} printable ASCII characters"
        )));
    }
    Ok(String::from_utf8_lossy(raw).into_owned())
}

/// Stable hash of the request payload, to detect a key reused for another body.
pub fn request_hash(payload: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(payload).expect("serializable payload");
    hex::encode(Sha256::digest(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use serde_json::json;

    fn headers(v: Option<&[u8]>) -> HeaderMap {
        let mut h = HeaderMap::new();
        if let Some(v) = v {
            h.insert(HEADER, HeaderValue::from_bytes(v).unwrap());
        }
        h
    }

    #[test]
    fn key_is_required_bounded_and_printable() {
        assert_eq!(
            key_from_headers(&headers(Some(b"abc-123_X:y"))).unwrap(),
            "abc-123_X:y"
        );
        assert_eq!(
            key_from_headers(&headers(Some(&[b'k'; 128])))
                .unwrap()
                .len(),
            128
        );
        for bad in [
            None,
            Some(&b""[..]),
            Some(&[b'k'; 129][..]),
            Some(b"has space"),
            Some(b"tab\there"),
            Some("ü".as_bytes()),
        ] {
            assert!(key_from_headers(&headers(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn request_hash_is_stable_and_payload_sensitive() {
        let a = request_hash(&json!({ "tier": 1, "id": "x" }));
        assert_eq!(a, request_hash(&json!({ "tier": 1, "id": "x" })));
        assert_ne!(a, request_hash(&json!({ "tier": 5, "id": "x" })));
        assert_eq!(a.len(), 64);
    }
}
