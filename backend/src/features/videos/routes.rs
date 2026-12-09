//! Route table for the `videos` slice.

use axum::{
    routing::{get, post},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/videos/uploads", post(handlers::create_upload))
        .route("/videos/{id}/finalize", post(handlers::finalize))
        .route(
            "/videos/{id}",
            get(handlers::get_video)
                .patch(handlers::update_video)
                .delete(handlers::delete_video),
        )
        .route(
            "/profiles/{username}/videos",
            get(handlers::list_user_videos),
        )
}
