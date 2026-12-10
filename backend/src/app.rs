//! Router assembly.
//!
//! This is the one place that knows about every feature slice. Adding a feature
//! is a one-line change here plus a new `features/<name>` folder.

use std::time::Duration;

use axum::{http::StatusCode, routing::get, Json, Router};
use serde_json::json;
use tower_http::{
    cors::{Any, CorsLayer},
    timeout::TimeoutLayer,
    trace::TraceLayer,
};

use crate::core::state::AppState;
use crate::features;

/// Build the complete application router.
pub fn router(state: AppState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let api = Router::new()
        .route("/health", get(health))
        .merge(features::auth::routes::router())
        .merge(features::profiles::routes::router())
        .merge(features::posts::routes::router())
        .merge(features::likes::routes::router())
        .merge(features::comments::routes::router())
        .merge(features::follows::routes::router())
        .merge(features::feed::routes::router())
        .merge(features::search::routes::router())
        .merge(features::videos::routes::router())
        .merge(features::video_feeds::routes::router())
        .merge(features::views::routes::router())
        .merge(features::studio::routes::router())
        .merge(features::pods::routes::router())
        .merge(features::wallet::routes::router())
        .merge(features::stores::routes::router())
        .merge(features::product_tags::routes::router())
        .merge(features::ads::routes::router())
        .merge(features::live::routes::router());

    Router::new()
        .route("/", get(root))
        .nest("/api/v1", api)
        // Local-disk media (dev); with R2 objects are served by Cloudflare.
        .merge(features::media::routes::router())
        .layer(TraceLayer::new_for_http())
        .layer(cors)
        .layer(TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .with_state(state)
}

async fn root() -> Json<serde_json::Value> {
    Json(json!({ "service": "circleup-api", "docs": "/api/v1/health" }))
}

/// Liveness/readiness probe. Returns 200 with build + db status.
async fn health(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Json<serde_json::Value> {
    let db_ok = sqlx::query_scalar::<_, i32>("SELECT 1")
        .fetch_one(state.db())
        .await
        .is_ok();

    Json(json!({
        "status": if db_ok { "ok" } else { "degraded" },
        "version": env!("CARGO_PKG_VERSION"),
        "db": db_ok,
    }))
}
