//! Handlers for `video_feeds`.

use axum::{
    extract::{Query, State},
    Json,
};

use crate::core::auth::current_user::MaybeUser;
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;
use crate::features::videos::dto::VideoDto;
use crate::features::videos::handlers::view;
use crate::features::videos::repository::VideoRow;

use super::dto::VideosQuery;
use super::repository;

/// `GET /reels`: the reels pager.
pub async fn reels(
    MaybeUser(viewer): MaybeUser,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<VideoDto>>, AppError> {
    page(&state, viewer.map(|v| v.id), "reel", None, &params).await
}

/// `GET /videos`: the long-video grid, optionally searched by title.
pub async fn videos(
    MaybeUser(viewer): MaybeUser,
    Query(query): Query<VideosQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<VideoDto>>, AppError> {
    let q = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(str::to_string);
    let params = PageParams {
        cursor: query.cursor,
        limit: query.limit,
    };
    page(&state, viewer.map(|v| v.id), "video", q.as_deref(), &params).await
}

async fn page(
    state: &AppState,
    viewer: Option<uuid::Uuid>,
    kind: &str,
    q: Option<&str>,
    params: &PageParams,
) -> Result<Json<Page<VideoDto>>, AppError> {
    let limit = params.limit();
    let rows = repository::list(
        state.db(),
        viewer,
        Some(kind),
        q,
        params.decode_cursor()?,
        limit,
    )
    .await?;
    let rows = Page::build(rows, limit, VideoRow::published_cursor);
    Ok(Json(Page {
        items: rows.items.into_iter().map(|r| view(state, r)).collect(),
        next_cursor: rows.next_cursor,
    }))
}
