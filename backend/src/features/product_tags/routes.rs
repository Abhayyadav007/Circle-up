//! Route table for the `product_tags` slice.

use axum::{routing::get, Router};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/videos/{id}/products",
            get(handlers::list_video).put(handlers::put_video),
        )
        .route(
            "/posts/{id}/products",
            get(handlers::list_post).put(handlers::put_post),
        )
}
