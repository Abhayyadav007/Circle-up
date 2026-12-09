//! Route table for the `views` slice.

use axum::{routing::post, Router};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new().route("/videos/{id}/views", post(handlers::record))
}
