//! Short-lived signed media tokens for `/media/*` (local serving).
//!
//! A token grants one operation (`get` or `put`) on a *scope*: an exact object
//! key, or a key prefix ending in `/` (e.g. `videos/<id>/`, so the HLS
//! playlists' relative segment URLs are covered). It travels in the URL path:
//! `<PUBLIC_URL>/media/s/<token>/<key>`.
//!
//! Format: `v1.<op>.<exp_unix>.<b64url(scope)>.<b64url(mac)>`, with
//! `mac = HMAC-SHA256(k, "v1|<op>|<exp>|<scope>")` and
//! `k = HMAC-SHA256(JWT_SECRET, CONTEXT)` — a key derived for this purpose
//! only, so media tokens and JWTs can never be swapped for one another.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;

type HmacSha256 = Hmac<Sha256>;

/// Derivation context for the media-token key.
pub const CONTEXT: &[u8] = b"circleup/media-token/v1";

/// What a token allows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaOp {
    Get,
    Put,
}

impl MediaOp {
    fn as_str(self) -> &'static str {
        match self {
            MediaOp::Get => "get",
            MediaOp::Put => "put",
        }
    }
}

/// Why a token was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    Malformed,
    BadSignature,
    Expired,
    WrongOp,
    OutOfScope,
}

/// Signs and verifies media tokens.
#[derive(Clone)]
pub struct MediaSigner {
    key: [u8; 32],
    ttl_secs: u64,
}

impl std::fmt::Debug for MediaSigner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MediaSigner")
            .field("ttl_secs", &self.ttl_secs)
            .finish_non_exhaustive()
    }
}

/// Whether `scope` covers `key`: equal, or a `/`-terminated prefix of it.
pub fn scope_covers(scope: &str, key: &str) -> bool {
    if scope.is_empty() || scope.starts_with('/') || key.contains("..") {
        return false;
    }
    key == scope || (scope.ends_with('/') && key.starts_with(scope))
}

/// Longest token accepted (scopes are short object keys).
const MAX_TOKEN_LEN: usize = 1024;

impl MediaSigner {
    /// Derive the signing key from the app secret (`JWT_SECRET`).
    pub fn new(secret: &str, ttl_secs: u64) -> Self {
        let mut mac =
            HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC accepts any key length");
        mac.update(CONTEXT);
        Self {
            key: mac.finalize().into_bytes().into(),
            ttl_secs,
        }
    }

    fn mac(&self, op: &str, expires_at: &str, scope: &str) -> HmacSha256 {
        let mut mac = HmacSha256::new_from_slice(&self.key).expect("HMAC accepts any key length");
        mac.update(format!("v1|{op}|{expires_at}|{scope}").as_bytes());
        mac
    }

    pub fn ttl_secs(&self) -> u64 {
        self.ttl_secs
    }

    /// A token for `op` on `scope`, valid until `expires_at` (unix secs).
    pub fn sign(&self, op: MediaOp, scope: &str, expires_at: i64) -> String {
        let exp = expires_at.to_string();
        let mac = self.mac(op.as_str(), &exp, scope).finalize().into_bytes();
        format!(
            "v1.{}.{exp}.{}.{}",
            op.as_str(),
            URL_SAFE_NO_PAD.encode(scope),
            URL_SAFE_NO_PAD.encode(mac)
        )
    }

    /// Check `token` allows `op` on `key` at time `now` (unix secs); returns
    /// the token's expiry.
    pub fn verify(&self, token: &str, op: MediaOp, key: &str, now: i64) -> Result<i64, TokenError> {
        if token.len() > MAX_TOKEN_LEN {
            return Err(TokenError::Malformed);
        }
        let parts: Vec<&str> = token.split('.').collect();
        let [version, token_op, exp, scope, mac] = parts[..] else {
            return Err(TokenError::Malformed);
        };
        if version != "v1" || !matches!(token_op, "get" | "put") {
            return Err(TokenError::Malformed);
        }
        if exp.is_empty() || !exp.bytes().all(|b| b.is_ascii_digit()) {
            return Err(TokenError::Malformed);
        }
        let expires_at: i64 = exp.parse().map_err(|_| TokenError::Malformed)?;
        let scope = URL_SAFE_NO_PAD
            .decode(scope)
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
            .ok_or(TokenError::Malformed)?;
        let mac = URL_SAFE_NO_PAD
            .decode(mac)
            .map_err(|_| TokenError::Malformed)?;

        // Constant-time comparison.
        self.mac(token_op, exp, &scope)
            .verify_slice(&mac)
            .map_err(|_| TokenError::BadSignature)?;
        if token_op != op.as_str() {
            return Err(TokenError::WrongOp);
        }
        if now > expires_at {
            return Err(TokenError::Expired);
        }
        if !scope_covers(&scope, key) {
            return Err(TokenError::OutOfScope);
        }
        Ok(expires_at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;
    const VID: &str = "videos/8a7f2c4e-0000-4000-8000-000000000001/";

    fn signer() -> MediaSigner {
        MediaSigner::new("test-secret-at-least-32-bytes-long!!", 3600)
    }

    #[test]
    fn round_trip_on_a_prefix_scope() {
        let s = signer();
        let t = s.sign(MediaOp::Get, VID, NOW + 60);
        assert_eq!(
            s.verify(&t, MediaOp::Get, &format!("{VID}hls/master.m3u8"), NOW),
            Ok(NOW + 60)
        );
        assert_eq!(
            s.verify(&t, MediaOp::Get, &format!("{VID}hls/360p/seg_000.ts"), NOW),
            Ok(NOW + 60)
        );
        assert_eq!(
            s.verify(&t, MediaOp::Get, &format!("{VID}thumbnail.jpg"), NOW),
            Ok(NOW + 60)
        );
    }

    #[test]
    fn exact_key_scope_covers_only_that_key() {
        let s = signer();
        let t = s.sign(MediaOp::Put, "posts/u/a.jpg", NOW + 60);
        assert!(s.verify(&t, MediaOp::Put, "posts/u/a.jpg", NOW).is_ok());
        assert_eq!(
            s.verify(&t, MediaOp::Put, "posts/u/a.jpg2", NOW),
            Err(TokenError::OutOfScope)
        );
        assert_eq!(
            s.verify(&t, MediaOp::Put, "posts/u/b.jpg", NOW),
            Err(TokenError::OutOfScope)
        );
    }

    #[test]
    fn tokens_are_url_path_safe() {
        let t = signer().sign(MediaOp::Get, "videos/ü nicode/", NOW);
        assert!(
            t.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b)),
            "{t}"
        );
    }

    #[test]
    fn expired_tokens_are_refused() {
        let s = signer();
        let t = s.sign(MediaOp::Get, VID, NOW);
        assert!(
            s.verify(&t, MediaOp::Get, VID, NOW).is_ok(),
            "valid up to its expiry second"
        );
        assert_eq!(
            s.verify(&t, MediaOp::Get, VID, NOW + 1),
            Err(TokenError::Expired)
        );
    }

    #[test]
    fn wrong_op_is_refused() {
        let s = signer();
        let get = s.sign(MediaOp::Get, VID, NOW + 60);
        let put = s.sign(MediaOp::Put, VID, NOW + 60);
        assert_eq!(
            s.verify(&get, MediaOp::Put, VID, NOW),
            Err(TokenError::WrongOp)
        );
        assert_eq!(
            s.verify(&put, MediaOp::Get, VID, NOW),
            Err(TokenError::WrongOp)
        );
    }

    #[test]
    fn wrong_path_is_refused() {
        let s = signer();
        let t = s.sign(MediaOp::Get, VID, NOW + 60);
        let other = "videos/8a7f2c4e-0000-4000-8000-000000000002/hls/master.m3u8";
        assert_eq!(
            s.verify(&t, MediaOp::Get, other, NOW),
            Err(TokenError::OutOfScope)
        );
        // A scope without the trailing slash never acts as a prefix.
        let bare = s.sign(MediaOp::Get, "videos/abc", NOW + 60);
        assert_eq!(
            s.verify(&bare, MediaOp::Get, "videos/abcd/x.ts", NOW),
            Err(TokenError::OutOfScope)
        );
        assert_eq!(
            s.verify(&bare, MediaOp::Get, "videos/abc/x.ts", NOW),
            Err(TokenError::OutOfScope)
        );
        // Traversal out of the scope.
        assert_eq!(
            s.verify(&t, MediaOp::Get, &format!("{VID}../other/x.ts"), NOW),
            Err(TokenError::OutOfScope)
        );
    }

    #[test]
    fn every_tampered_field_is_refused() {
        let s = signer();
        let t = s.sign(MediaOp::Get, VID, NOW + 60);
        let parts: Vec<&str> = t.split('.').collect();
        assert_eq!(parts.len(), 5, "{t}");
        let with = |i: usize, v: &str| {
            let mut p = parts.clone();
            p[i] = v;
            p.join(".")
        };
        let later = (NOW + 999_999).to_string();
        let other_scope = URL_SAFE_NO_PAD.encode("videos/");
        let key = format!("{VID}x.ts");
        for (tampered, why) in [
            (with(1, "put"), "op"),
            (with(2, &later), "expiry"),
            (with(3, &other_scope), "scope"),
            (with(4, &URL_SAFE_NO_PAD.encode([0u8; 32])), "mac"),
            (with(0, "v2"), "version"),
        ] {
            let op = if why == "op" {
                MediaOp::Put
            } else {
                MediaOp::Get
            };
            let err = s.verify(&tampered, op, &key, NOW).unwrap_err();
            assert!(
                matches!(err, TokenError::BadSignature | TokenError::Malformed),
                "{why}: {err:?}"
            );
        }
    }

    #[test]
    fn another_secret_or_the_raw_secret_cannot_sign() {
        let t = MediaSigner::new("a-different-secret-of-enough-length!", 3600).sign(
            MediaOp::Get,
            VID,
            NOW + 60,
        );
        assert_eq!(
            signer().verify(&t, MediaOp::Get, VID, NOW),
            Err(TokenError::BadSignature)
        );

        // A MAC keyed with the raw secret (no derivation) is not accepted.
        let raw = {
            let mut mac =
                HmacSha256::new_from_slice(b"test-secret-at-least-32-bytes-long!!").unwrap();
            mac.update(format!("v1|get|{}|{VID}", NOW + 60).as_bytes());
            URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes())
        };
        let forged = format!("v1.get.{}.{}.{raw}", NOW + 60, URL_SAFE_NO_PAD.encode(VID));
        assert_eq!(
            signer().verify(&forged, MediaOp::Get, VID, NOW),
            Err(TokenError::BadSignature)
        );
    }

    #[test]
    fn malformed_tokens_are_refused() {
        let s = signer();
        for t in [
            "",
            "v1",
            "v1.get.123",
            "v1.get.notanumber.c2NvcGU.bWFj",
            "v1.get.123.%%%.bWFj",
            "v1.get.123.c2NvcGU.%%%",
            "v1.get.-5.c2NvcGU.bWFj",
            "v1.get.1.2.3.4",
            &"a".repeat(5000),
        ] {
            assert_eq!(
                s.verify(t, MediaOp::Get, "scope", NOW),
                Err(TokenError::Malformed),
                "{t:?}"
            );
        }
    }

    #[test]
    fn scope_rules() {
        assert!(scope_covers("a/b.jpg", "a/b.jpg"));
        assert!(scope_covers("a/", "a/b/c.ts"));
        assert!(!scope_covers("a", "a/b"));
        assert!(!scope_covers("a/", "a/../b"));
        assert!(!scope_covers("", "a"));
        assert!(!scope_covers("/", "a"));
    }

    #[test]
    fn debug_never_prints_the_key() {
        let text = format!("{:?}", signer());
        assert!(!text.contains("key"), "{text}");
    }
}
