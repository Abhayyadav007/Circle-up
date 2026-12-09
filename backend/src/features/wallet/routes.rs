//! Route table for the `wallet` slice (wallet, superlikes, Studio earnings).

use axum::{
    routing::{delete, get, post},
    Router,
};

use crate::core::state::AppState;

use super::handlers;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/wallet", get(handlers::get_wallet))
        .route("/wallet/transactions", get(handlers::transactions))
        .route("/wallet/topups", post(handlers::create_topup))
        .route("/wallet/topups/{id}", get(handlers::get_topup))
        .route("/wallet/topups/{id}/verify", post(handlers::verify_topup))
        .route(
            "/wallet/topups/{id}/mock-confirm",
            post(handlers::mock_confirm),
        )
        .route("/wallet/webhooks/upi", post(handlers::upi_webhook))
        .route("/wallet/links/nonce", post(handlers::link_nonce))
        .route(
            "/wallet/links",
            get(handlers::list_links).post(handlers::link_wallet),
        )
        .route("/wallet/links/{id}", delete(handlers::delete_link))
        .route("/superlikes", post(handlers::create_superlike))
        .route(
            "/superlikes/{content_type}/{content_id}/summary",
            get(handlers::superlike_summary),
        )
        .route("/studio/earnings", get(handlers::earnings))
        .route("/studio/earnings/content", get(handlers::earnings_content))
        .route("/studio/earnings/history", get(handlers::earnings_history))
        .route(
            "/studio/earnings/payouts",
            get(handlers::list_payouts).post(handlers::create_payout),
        )
}
