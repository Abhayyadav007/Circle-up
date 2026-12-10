//! HMAC-SHA256 signatures for the UPI gateway webhook.

use hmac::{Hmac, Mac};
use sha2::Sha256;

use crate::core::error::AppError;

/// Header carrying the hex HMAC of the raw request body.
pub const SIGNATURE_HEADER: &str = "x-webhook-signature";

/// Hex HMAC-SHA256 of `body` under `secret`.
pub fn sign(secret: &str, body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(body);
    hex::encode(mac.finalize().into_bytes())
}

/// Constant-time check of a hex signature.
pub fn verify(secret: &str, body: &[u8], signature: Option<&str>) -> Result<(), AppError> {
    let raw = signature
        .and_then(|s| hex::decode(s).ok())
        .ok_or(AppError::Unauthorized)?;
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("any key length");
    mac.update(body);
    mac.verify_slice(&raw).map_err(|_| AppError::Unauthorized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_matches_rfc4231_style_vector() {
        // HMAC-SHA256("key", "The quick brown fox jumps over the lazy dog")
        assert_eq!(
            sign("key", b"The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn verify_accepts_only_the_right_signature() {
        let sig = sign("s3cret", b"{}");
        verify("s3cret", b"{}", Some(&sig)).unwrap();
        verify("s3cret", b"{}", Some(&sig.to_uppercase())).unwrap();
        for bad in [
            None,
            Some(""),
            Some("zz"),
            Some(&sign("other", b"{}")[..]),
            Some(&sig[..10]),
        ] {
            assert!(
                matches!(verify("s3cret", b"{}", bad), Err(AppError::Unauthorized)),
                "{bad:?}"
            );
        }
        assert!(verify("s3cret", b"{ }", Some(&sig)).is_err());
    }
}
