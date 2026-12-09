//! Route table for the `comments` slice.

use axum::{
    routing::{delete, get},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/posts/{id}/comments",
            get(handlers::list).post(handlers::create),
        )
        .route(
            "/videos/{id}/comments",
            get(handlers::list_on_video).post(handlers::create_on_video),
        )
        .route(
            "/comments/{id}/replies",
            get(handlers::list_replies).post(handlers::reply),
        )
        .route("/comments/{id}", delete(handlers::remove))
}
