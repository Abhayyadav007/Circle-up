//! Handlers for `product_tags`.

use axum::{
    extract::{Path, State},
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::{CurrentUser, MaybeUser};
use crate::core::error::AppError;
use crate::core::state::AppState;
use crate::features::stores::handlers::product_view;

use super::dto::{PutTagsRequest, TagDto, TagList};
use super::policy::{validate_tags, Target};
use super::repository::{self as repo, Content};

pub async fn list_video(
    viewer: MaybeUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<TagList>, AppError> {
    list(&state, viewer, Content::Video(id)).await
}

pub async fn list_post(
    viewer: MaybeUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<TagList>, AppError> {
    list(&state, viewer, Content::Post(id)).await
}

pub async fn put_video(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<PutTagsRequest>,
) -> Result<Json<TagList>, AppError> {
    let duration_ms = repo::owned_video_duration(state.db(), user.id, id).await?;
    validate_tags(&body.tags, Target::Video { duration_ms })?;
    replace(&state, user, Content::Video(id), &body).await
}

pub async fn put_post(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<PutTagsRequest>,
) -> Result<Json<TagList>, AppError> {
    validate_tags(&body.tags, Target::Post)?;
    replace(&state, user, Content::Post(id), &body).await
}

async fn replace(
    state: &AppState,
    user: CurrentUser,
    content: Content,
    body: &PutTagsRequest,
) -> Result<Json<TagList>, AppError> {
    repo::replace(state.db(), user.id, content, &body.tags).await?;
    list(state, MaybeUser(Some(user)), content).await
}

async fn list(
    state: &AppState,
    MaybeUser(viewer): MaybeUser,
    content: Content,
) -> Result<Json<TagList>, AppError> {
    let viewer = viewer.map(|v| v.id);
    if !repo::content_visible(state.db(), viewer, content).await? {
        return Err(AppError::NotFound(match content {
            Content::Video(_) => "video",
            Content::Post(_) => "post",
        }));
    }
    let rows = repo::list(state.db(), viewer, content).await?;
    Ok(Json(TagList {
        items: rows
            .into_iter()
            .map(|r| TagDto {
                timecode_ms: r.timecode_ms,
                position: r.position,
                product: product_view(state, r.product),
            })
            .collect(),
    }))
}
