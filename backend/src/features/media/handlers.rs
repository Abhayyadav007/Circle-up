//! Handlers for `media`.

use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
};

use crate::core::error::AppError;
use crate::core::http_range::{self, RangeOutcome};
use crate::core::media_access;
use crate::core::media_token::MediaOp;
use crate::core::state::{now_unix, AppState};

/// Cache policy for public, immutable objects (segments, thumbnails, images).
pub const PUBLIC_CACHE: &str = "public, max-age=31536000, immutable";

/// Live playlists change every few seconds; everything else is written once
/// under a unique key.
fn public_cache(key: &str) -> String {
    if key.starts_with("live/") && key.ends_with(".m3u8") {
        "no-cache".to_string()
    } else {
        PUBLIC_CACHE.to_string()
    }
}

/// A `/media/{*path}` path: `s/<token>/<key>` (signed) or a plain `<key>`.
fn split_signed(path: &str) -> (Option<&str>, &str) {
    match path
        .strip_prefix("s/")
        .and_then(|rest| rest.split_once('/'))
    {
        Some((token, key)) => (Some(token), key),
        None => (None, path),
    }
}

/// Check a signed path's token for `op` on its key; the token's expiry.
fn verify(state: &AppState, token: &str, op: MediaOp, key: &str) -> Result<i64, AppError> {
    state
        .media_signer()
        .verify(token, op, key, now_unix())
        .map_err(|_| AppError::Forbidden)
}

/// `GET`/`HEAD /media/{*key}` and `/media/s/{token}/{*key}`.
///
/// Plain reads of restricted media (non-public videos, upload sources) are
/// `403`; signed reads need a valid `get` token covering the key and are
/// cached privately for at most the token's remaining lifetime.
pub async fn get_media(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(path): Path<String>,
) -> Response {
    let (token, key) = split_signed(&path);
    let cache = match token {
        Some(token) => match verify(&state, token, MediaOp::Get, key) {
            Ok(expires_at) => format!("private, max-age={}", (expires_at - now_unix()).max(0)),
            Err(err) => return err.into_response(),
        },
        None => {
            // Missing objects are 404 whatever their prefix; only existing
            // restricted ones are refused.
            match state.storage().stat(key).await {
                Ok(Some(_)) => {}
                Ok(None) => return StatusCode::NOT_FOUND.into_response(),
                Err(err) => return err.into_response(),
            }
            match media_access::requires_token(state.db(), key).await {
                Ok(false) => public_cache(key),
                Ok(true) => return AppError::Forbidden.into_response(),
                Err(err) => return err.into_response(),
            }
        }
    };
    serve(&state, &method, &headers, key, cache).await
}

/// Serve `key` honouring `Range`, `If-Range` and `If-None-Match`. Only the
/// requested slice is read from storage; `HEAD` reads nothing.
pub async fn serve(
    state: &AppState,
    method: &Method,
    headers: &HeaderMap,
    key: &str,
    cache_control: String,
) -> Response {
    let meta = match state.storage().stat(key).await {
        Ok(Some(meta)) => meta,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(err) => return err.into_response(),
    };
    let etag = format!("\"{}\"", meta.version);
    let base = |status: StatusCode| {
        let mut res = Response::builder()
            .status(status)
            .header(header::ACCEPT_RANGES, "bytes")
            .header(header::ETAG, &etag)
            .header(header::CACHE_CONTROL, &cache_control);
        if status != StatusCode::NOT_MODIFIED {
            res = res.header(header::CONTENT_TYPE, &meta.content_type);
        }
        res
    };

    if header_str(headers, header::IF_NONE_MATCH).is_some_and(|v| etag_matches(v, &etag)) {
        return base(StatusCode::NOT_MODIFIED)
            .body(Body::empty())
            .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
    }

    // A stale (or date) `If-Range` validator means "send it all".
    let range = header_str(headers, header::RANGE)
        .filter(|_| header_str(headers, header::IF_RANGE).is_none_or(|v| v.trim() == etag));

    let len = meta.len;
    let (status, slice) = match http_range::resolve(range, len) {
        RangeOutcome::Full => (StatusCode::OK, (len > 0).then(|| (0, len - 1))),
        RangeOutcome::Partial { start, end } => (StatusCode::PARTIAL_CONTENT, Some((start, end))),
        RangeOutcome::Unsatisfiable => {
            return base(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, http_range::unsatisfied_range(len))
                .header(header::CONTENT_LENGTH, 0)
                .body(Body::empty())
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response());
        }
    };

    let content_length = slice.map_or(0, |(s, e)| e - s + 1);
    let mut res = base(status).header(header::CONTENT_LENGTH, content_length);
    if let (StatusCode::PARTIAL_CONTENT, Some((s, e))) = (status, slice) {
        res = res.header(header::CONTENT_RANGE, http_range::content_range(s, e, len));
    }

    let body = match (method == Method::HEAD, slice) {
        (true, _) | (false, None) => Body::empty(),
        (false, Some((s, e))) => match state.storage().fetch_range(key, s, e).await {
            Ok(Some(bytes)) => Body::from(bytes),
            Ok(None) => return StatusCode::NOT_FOUND.into_response(),
            Err(err) => return err.into_response(),
        },
    };
    res.body(body)
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    headers
        .get(name)
        .and_then(|v: &HeaderValue| v.to_str().ok())
}

/// `If-None-Match` list against our strong ETag (weak comparison, `*`).
fn etag_matches(list: &str, etag: &str) -> bool {
    list.split(',')
        .map(|t| t.trim().trim_start_matches("W/"))
        .any(|t| t == "*" || t == etag)
}

/// `PUT /media/s/{token}/{*key}`: accept a client upload for the local-disk
/// backend (stands in for a presigned R2 PUT). The token is an exact-key
/// `put` token from `POST /videos/uploads` or `POST /posts/uploads`; plain
/// `PUT /media/{key}` is refused.
pub async fn put_media(
    State(state): State<AppState>,
    Path(path): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, AppError> {
    if !state.storage().serves_media() {
        return Err(AppError::NotFound("route"));
    }
    let (token, key) = split_signed(&path);
    verify(&state, token.ok_or(AppError::Forbidden)?, MediaOp::Put, key)?;
    let content_type = header_str(&headers, header::CONTENT_TYPE)
        .unwrap_or("application/octet-stream")
        .to_string();
    state
        .storage()
        .upload(key, &content_type, body.to_vec())
        .await?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_paths_split_into_token_and_key() {
        assert_eq!(
            split_signed("s/tok/videos/a/b.ts"),
            (Some("tok"), "videos/a/b.ts")
        );
        assert_eq!(split_signed("videos/a/b.ts"), (None, "videos/a/b.ts"));
        assert_eq!(split_signed("s/onlytoken"), (None, "s/onlytoken"));
        assert_eq!(split_signed("posts/s/x.jpg"), (None, "posts/s/x.jpg"));
    }

    #[test]
    fn if_none_match_accepts_lists_weak_tags_and_star() {
        assert!(etag_matches("\"a\"", "\"a\""));
        assert!(etag_matches("\"x\", W/\"a\"", "\"a\""));
        assert!(etag_matches("*", "\"a\""));
        assert!(!etag_matches("\"b\"", "\"a\""));
        assert!(!etag_matches("", "\"a\""));
    }
}
