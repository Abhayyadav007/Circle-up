//! Route table for the `likes` slice.

use axum::{
    routing::{post, put},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/posts/{id}/like",
            put(handlers::like).delete(handlers::unlike),
        )
        .route(
            "/videos/{id}/like",
            post(handlers::like_video).delete(handlers::unlike_video),
        )
}
