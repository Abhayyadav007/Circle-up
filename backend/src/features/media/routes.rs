//! Route table for `media` (mounted at the root, not under `/api/v1`).

use axum::{extract::DefaultBodyLimit, routing::get, Router};

use crate::core::state::AppState;

use super::handlers;

/// Max bytes accepted by the local-dev `PUT /media` route.
pub const MAX_UPLOAD_BYTES: usize = 15 * 1024 * 1024;

pub fn router() -> Router<AppState> {
    Router::new().route(
        "/media/{*key}",
        get(handlers::get_media)
            .put(handlers::put_media)
            .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
    )
}
