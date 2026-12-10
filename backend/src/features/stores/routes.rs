//! Route table for the `stores` slice.

use axum::{
    routing::{get, post},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/stores/uploads", post(handlers::upload_url))
        .route("/stores", post(handlers::create_store))
        .route("/me/stores", get(handlers::my_stores))
        .route("/profiles/{username}/stores", get(handlers::user_stores))
        .route(
            "/stores/{id}",
            get(handlers::get_store)
                .patch(handlers::update_store)
                .delete(handlers::archive_store),
        )
        .route(
            "/stores/{id}/products",
            get(handlers::list_products).post(handlers::create_product),
        )
        .route(
            "/products/{id}",
            get(handlers::get_product)
                .patch(handlers::update_product)
                .delete(handlers::delete_product),
        )
}
