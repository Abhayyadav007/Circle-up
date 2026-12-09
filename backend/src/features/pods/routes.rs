//! Route table for the `pods` slice.

use axum::{
    routing::{delete, get, patch, post, put},
    Router,
};

use crate::core::state::AppState;

use super::{handlers as h, ws};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/pods", post(h::create_pod))
        .route("/pods/mine", get(h::my_pods))
        .route("/pods/discover", get(h::discover))
        .route("/pods/join", post(h::join_by_invite))
        .route("/pods/ws", get(ws::connect))
        .route(
            "/pods/{id}",
            get(h::get_pod).patch(h::update_pod).delete(h::delete_pod),
        )
        .route("/pods/{id}/icon-upload", post(h::icon_upload))
        .route("/pods/{id}/invite/rotate", post(h::rotate_invite))
        .route("/pods/{id}/join", post(h::join_public))
        .route("/pods/{id}/leave", post(h::leave))
        .route("/pods/{id}/members", get(h::members))
        .route("/pods/{id}/members/{user_id}", patch(h::set_role))
        .route("/pods/{id}/members/{user_id}/kick", post(h::kick))
        .route(
            "/pods/{id}/members/{user_id}/mute",
            post(h::mute).delete(h::unmute),
        )
        .route("/pods/{id}/bans", get(h::list_bans).post(h::ban))
        .route("/pods/{id}/bans/{user_id}", delete(h::unban))
        .route(
            "/pods/{id}/channels",
            get(h::list_channels).post(h::create_channel),
        )
        .route(
            "/pods/channels/{cid}",
            patch(h::rename_channel).delete(h::delete_channel),
        )
        .route(
            "/pods/channels/{cid}/messages",
            get(h::history).post(h::send_message),
        )
        .route("/pods/channels/{cid}/changes", get(h::changes))
        .route("/pods/channels/{cid}/read", post(h::mark_read))
        .route(
            "/pods/messages/{mid}",
            patch(h::edit_message).delete(h::delete_message),
        )
        .route(
            "/pods/messages/{mid}/reactions/{emoji}",
            put(h::add_reaction).delete(h::remove_reaction),
        )
}
