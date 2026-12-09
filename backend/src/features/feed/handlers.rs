//! Handlers for `feed`.

use axum::{
    extract::{Query, State},
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::MaybeUser;
use crate::core::error::AppError;
use crate::core::pagination::{Cursor, Page, PageParams};
use crate::core::state::AppState;
use crate::features::ads::{dto::WithSponsor, serving};
use crate::features::posts::handlers::view as post_view;
use crate::features::video_feeds;
use crate::features::videos::handlers::view as video_view;

use super::dto::{order_by_ids, FeedItem, PostView};
use super::repository;

pub async fn home(
    MaybeUser(viewer): MaybeUser,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<WithSponsor<FeedItem>>>, AppError> {
    let limit = params.limit();
    let viewer = viewer.map(|v| v.id);
    let refs = repository::home_refs(state.db(), viewer, params.decode_cursor()?, limit).await?;
    let refs = Page::build(refs, limit, |r| Cursor {
        created_at: r.sort_at,
        id: r.id,
    });

    let (post_ids, video_ids): (Vec<_>, Vec<_>) = refs.items.iter().partition(|r| r.is_post);
    let post_ids: Vec<Uuid> = post_ids.iter().map(|r| r.id).collect();
    let video_ids: Vec<Uuid> = video_ids.iter().map(|r| r.id).collect();
    let posts = repository::posts_by_ids(state.db(), viewer, &post_ids).await?;
    let videos = video_feeds::repository::listed_by_ids(state.db(), viewer, &video_ids).await?;

    let items = posts
        .into_iter()
        .map(|r| FeedItem::post(post_view(&state, r)))
        .chain(
            videos
                .into_iter()
                .map(|r| FeedItem::Video(video_view(&state, r))),
        )
        .collect();
    let ids: Vec<Uuid> = refs.items.iter().map(|r| r.id).collect();
    let items = order_by_ids(&ids, items, |item| match item {
        FeedItem::Post(card) => card.post.id,
        FeedItem::Video(video) => video.id,
    });
    // Sponsored item for signed-in viewers. See `ads::serving`.
    let ad = serving::feed_ad(&state, viewer, &ids).await;
    Ok(Json(Page {
        items: serving::mix(items, ad),
        next_cursor: refs.next_cursor,
    }))
}

pub async fn explore(
    MaybeUser(viewer): MaybeUser,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<PostView>>, AppError> {
    let limit = params.limit();
    let rows = repository::explore(
        state.db(),
        viewer.as_ref().map(|v| v.id),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    Ok(Json(page_of(&state, rows, limit)))
}

fn page_of(
    state: &AppState,
    rows: Vec<crate::features::posts::repository::PostRow>,
    limit: i64,
) -> Page<PostView> {
    let views: Vec<PostView> = rows.into_iter().map(|r| post_view(state, r)).collect();
    Page::build(views, limit, |v| Cursor {
        created_at: v.created_at,
        id: v.id,
    })
}
