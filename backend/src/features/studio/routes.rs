//! Route table for the `studio` slice.

use axum::{routing::get, Router};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/studio/dashboard", get(handlers::dashboard))
        .route("/studio/content", get(handlers::content))
        .route("/studio/analytics", get(handlers::analytics))
        .route("/studio/comments", get(handlers::comments))
        .route(
            "/studio/settings",
            get(handlers::get_settings).patch(handlers::update_settings),
        )
}
