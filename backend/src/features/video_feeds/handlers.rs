//! Handlers for `video_feeds`.

use axum::{
    extract::{Query, State},
    Json,
};

use crate::core::auth::current_user::MaybeUser;
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;
use crate::features::ads::{dto::WithSponsor, policy::Placement, serving};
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
) -> Result<Json<Page<WithSponsor<VideoDto>>>, AppError> {
    page(&state, viewer.map(|v| v.id), "reel", None, &params).await
}

/// `GET /videos`: the long-video grid, optionally searched by title.
pub async fn videos(
    MaybeUser(viewer): MaybeUser,
    Query(query): Query<VideosQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<WithSponsor<VideoDto>>>, AppError> {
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
) -> Result<Json<Page<WithSponsor<VideoDto>>>, AppError> {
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
    let items: Vec<VideoDto> = rows.items.into_iter().map(|r| view(state, r)).collect();
    // Sponsored item (signed-in viewers, never in search). See `ads::serving`.
    let placement = if kind == "reel" {
        Placement::Reels
    } else {
        Placement::Videos
    };
    let ad = match q {
        None => {
            let ids: Vec<uuid::Uuid> = items.iter().map(|v| v.id).collect();
            serving::video_ad(state, viewer, placement, &ids).await
        }
        Some(_) => None,
    };
    Ok(Json(Page {
        items: serving::mix(items, ad),
        next_cursor: rows.next_cursor,
    }))
}
