//! Handlers for `search`.

use axum::{
    extract::{Query, State},
    Json,
};
use serde::Deserialize;

use crate::core::auth::current_user::MaybeUser;
use crate::core::error::AppError;
use crate::core::state::AppState;
use crate::core::storage::avatar_url;
use crate::features::follows::dto::UserSummary;
use crate::features::video_feeds;
use crate::features::videos::dto::VideoDto;
use crate::features::videos::handlers::view as video_view;

use super::repository;

#[derive(Debug, Deserialize)]
pub struct SearchQuery {
    pub q: String,
}

pub async fn search_users(
    Query(params): Query<SearchQuery>,
    State(state): State<AppState>,
) -> Result<Json<Vec<UserSummary>>, AppError> {
    let term = params.q.trim();
    if term.len() < 2 {
        return Ok(Json(Vec::new()));
    }
    let storage = state.storage().as_ref();
    let results = repository::users(state.db(), term, 20)
        .await?
        .into_iter()
        .map(|u| UserSummary {
            id: u.id,
            username: u.username,
            display_name: u.display_name,
            avatar_url: avatar_url(storage, u.avatar_key.as_deref(), u.avatar_url),
        })
        .collect();
    Ok(Json(results))
}

/// `GET /search/videos?q=`: listed reels and videos whose title matches.
pub async fn search_videos(
    MaybeUser(viewer): MaybeUser,
    Query(params): Query<SearchQuery>,
    State(state): State<AppState>,
) -> Result<Json<Vec<VideoDto>>, AppError> {
    let term = params.q.trim();
    if term.chars().count() < 2 {
        return Ok(Json(Vec::new()));
    }
    let rows =
        video_feeds::repository::list(state.db(), viewer.map(|v| v.id), None, Some(term), None, 20)
            .await?;
    Ok(Json(
        rows.into_iter()
            .take(20)
            .map(|r| video_view(&state, r))
            .collect(),
    ))
}
