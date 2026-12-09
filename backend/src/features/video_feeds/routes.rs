//! Route table for the `video_feeds` slice.

use axum::{routing::get, Router};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/reels", get(handlers::reels))
        .route("/videos", get(handlers::videos))
}
