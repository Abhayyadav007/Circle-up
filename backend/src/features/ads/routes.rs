//! Route table for the `ads` slice.

use axum::{
    routing::{delete, get, post},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/ads/credits", get(handlers::credits))
        .route("/ads/credits/grant", post(handlers::grant))
        .route(
            "/ads/campaigns",
            get(handlers::list_campaigns).post(handlers::create_campaign),
        )
        .route(
            "/ads/campaigns/{id}",
            get(handlers::get_campaign)
                .patch(handlers::update_campaign)
                .delete(handlers::archive_campaign),
        )
        .route(
            "/ads/campaigns/{id}/creatives",
            post(handlers::add_creative),
        )
        .route("/ads/creatives/{id}", delete(handlers::deactivate_creative))
        .route("/ads/campaigns/{id}/stats", get(handlers::campaign_stats))
        .route("/ads/serves/{id}/impression", post(handlers::impression))
        .route("/ads/serves/{id}/click", post(handlers::click))
}
