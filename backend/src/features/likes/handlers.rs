//! Handlers for `likes`.

use axum::{
    extract::{Path, State},
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::CurrentUser;
use crate::core::error::AppError;
use crate::core::state::AppState;

use crate::features::videos::repository as videos;

use super::dto::LikeResponse;
use super::repository;

pub async fn like(
    user: CurrentUser,
    Path(post_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<LikeResponse>, AppError> {
    if !repository::post_exists(state.db(), post_id).await? {
        return Err(AppError::NotFound("post"));
    }
    let like_count = repository::like(state.db(), user.id, post_id).await?;
    Ok(Json(LikeResponse {
        liked: true,
        like_count,
    }))
}

pub async fn unlike(
    user: CurrentUser,
    Path(post_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<LikeResponse>, AppError> {
    let like_count = repository::unlike(state.db(), user.id, post_id).await?;
    Ok(Json(LikeResponse {
        liked: false,
        like_count,
    }))
}

/// Like a video the caller can see (private/unfinished → 404 unless owner).
pub async fn like_video(
    user: CurrentUser,
    Path(video_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<LikeResponse>, AppError> {
    ensure_visible(&state, &user, video_id).await?;
    let like_count = repository::like_video(state.db(), user.id, video_id).await?;
    Ok(Json(LikeResponse {
        liked: true,
        like_count,
    }))
}

pub async fn unlike_video(
    user: CurrentUser,
    Path(video_id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<LikeResponse>, AppError> {
    ensure_visible(&state, &user, video_id).await?;
    let like_count = repository::unlike_video(state.db(), user.id, video_id).await?;
    Ok(Json(LikeResponse {
        liked: false,
        like_count,
    }))
}

async fn ensure_visible(state: &AppState, user: &CurrentUser, id: Uuid) -> Result<(), AppError> {
    if videos::is_visible(state.db(), Some(user.id), id).await? {
        Ok(())
    } else {
        Err(AppError::NotFound("video"))
    }
}
