//! Handlers for `media`.

use axum::{
    body::{Body, Bytes},
    extract::{Path, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    response::{IntoResponse, Response},
};

use crate::core::error::AppError;
use crate::core::http_range::{self, RangeOutcome};
use crate::core::state::AppState;

/// Cache policy for public, immutable objects (segments, thumbnails, images).
pub const PUBLIC_CACHE: &str = "public, max-age=31536000, immutable";

/// `GET`/`HEAD /media/{*key}`.
pub async fn get_media(
    State(state): State<AppState>,
    method: Method,
    headers: HeaderMap,
    Path(key): Path<String>,
) -> Response {
    serve(&state, &method, &headers, &key, PUBLIC_CACHE.to_string()).await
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

/// `PUT /media/{*key}`: accept a client upload for the local-disk backend
/// (stands in for a presigned R2 PUT).
pub async fn put_media(
    State(state): State<AppState>,
    Path(key): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, AppError> {
    if !state.storage().serves_media() {
        return Err(AppError::NotFound("route"));
    }
    let content_type = header_str(&headers, header::CONTENT_TYPE)
        .unwrap_or("application/octet-stream")
        .to_string();
    state
        .storage()
        .upload(&key, &content_type, body.to_vec())
        .await?;
    Ok(StatusCode::OK)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn if_none_match_accepts_lists_weak_tags_and_star() {
        assert!(etag_matches("\"a\"", "\"a\""));
        assert!(etag_matches("\"x\", W/\"a\"", "\"a\""));
        assert!(etag_matches("*", "\"a\""));
        assert!(!etag_matches("\"b\"", "\"a\""));
        assert!(!etag_matches("", "\"a\""));
    }
}
