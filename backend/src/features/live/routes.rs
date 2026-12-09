use axum::{
    extract::DefaultBodyLimit,
    routing::{delete, get, post, put},
    Router,
};

use crate::core::state::AppState;

use super::handlers;
use super::service::MAX_SEGMENT_BYTES;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/live/streams",
            get(handlers::list_live).post(handlers::create_stream),
        )
        .route("/live/streams/{id}", get(handlers::get_stream))
        .route("/live/streams/{id}/end", post(handlers::end_stream))
        .route(
            "/live/streams/{id}/segments/{seq}",
            put(handlers::put_segment).layer(DefaultBodyLimit::max(MAX_SEGMENT_BYTES)),
        )
        .route("/live/streams/{id}/heartbeat", post(handlers::heartbeat))
        .route(
            "/live/streams/{id}/chat",
            get(handlers::list_chat).post(handlers::send_chat),
        )
        .route(
            "/live/streams/{id}/chat/{message_id}",
            delete(handlers::delete_chat),
        )
        .route("/live/streams/{id}/mutes", post(handlers::mute))
        .route("/live/chat/{message_id}/report", post(handlers::report))
}
