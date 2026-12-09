//! Handlers for `studio`. All require sign-in and act on the caller only.

use axum::{
    extract::{Query, State},
    Json,
};

use crate::core::auth::current_user::CurrentUser;
use crate::core::error::AppError;
use crate::core::media_access::{self, MediaAccess};
use crate::core::pagination::{Cursor, Page, PageParams};
use crate::core::state::AppState;
use crate::core::storage::StorageService;
use crate::features::posts::dto::ImageVariants;

use super::dto::{
    AnalyticsQuery, AnalyticsResponse, CommentAuthor, CommentTarget, ContentItem, ContentQuery,
    DashboardResponse, LifetimeTotals, RangeTotals, SeriesPoint, SettingsResponse, StudioComment,
    TopContent, UpdateSettingsRequest,
};
use super::policy::{self, AnalyticsRange, ContentFilter};
use super::repository::{self, CommentRow, ContentRow, SettingsPatch, SettingsRow};

const DASHBOARD_ITEMS: i64 = 5;
const DASHBOARD_RANGE_DAYS: i32 = 28;
const TOP_CONTENT_ITEMS: i64 = 5;

pub async fn dashboard(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<DashboardResponse>, AppError> {
    let db = state.db();
    let counts = repository::channel_counts(db, user.id).await?;
    let recent = repository::list_content(
        db,
        user.id,
        repository::ContentQuery {
            kinds: &["reel", "video"],
            visibility: None,
            include_posts: false,
            after: None,
            limit: DASHBOARD_ITEMS,
        },
    )
    .await?;
    let comments = repository::list_comments(db, user.id, None, DASHBOARD_ITEMS).await?;
    let last_28 = repository::range_totals(db, user.id, DASHBOARD_RANGE_DAYS).await?;

    let storage = state.storage().as_ref();
    Ok(Json(DashboardResponse {
        subscribers: counts.subscribers,
        totals: LifetimeTotals {
            views: counts.views,
            watch_time_ms: counts.watch_time_ms,
            videos: counts.videos,
            posts: counts.posts,
        },
        last_28_days: RangeTotals {
            views: last_28.views,
            watch_time_ms: last_28.watch_time_ms,
            subscribers_gained: last_28.subscribers_gained,
        },
        recent_content: recent
            .into_iter()
            .take(DASHBOARD_ITEMS as usize)
            .map(|r| content_item(r, &state))
            .collect(),
        latest_comments: comments
            .into_iter()
            .take(DASHBOARD_ITEMS as usize)
            .map(|r| comment(r, storage))
            .collect(),
    }))
}

pub async fn content(
    user: CurrentUser,
    Query(q): Query<ContentQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<ContentItem>>, AppError> {
    let filter = ContentFilter::parse(q.kind.as_deref(), q.visibility.as_deref())?;
    let page = PageParams {
        cursor: q.cursor,
        limit: q.limit,
    };
    let limit = page.limit();
    let kinds = filter.video_kinds();
    let rows = repository::list_content(
        state.db(),
        user.id,
        repository::ContentQuery {
            kinds: &kinds,
            visibility: filter.visibility(),
            include_posts: filter.includes_posts(),
            after: page.decode_cursor()?,
            limit,
        },
    )
    .await?;

    let items: Vec<ContentItem> = rows.into_iter().map(|r| content_item(r, &state)).collect();
    Ok(Json(Page::build(items, limit, |i| Cursor {
        created_at: i.created_at,
        id: i.id,
    })))
}

pub async fn analytics(
    user: CurrentUser,
    Query(q): Query<AnalyticsQuery>,
    State(state): State<AppState>,
) -> Result<Json<AnalyticsResponse>, AppError> {
    let days = AnalyticsRange::parse(q.range.as_deref())?.days();
    let db = state.db();
    let totals = repository::range_totals(db, user.id, days).await?;
    let series = repository::daily_series(db, user.id, days).await?;
    let top = repository::top_content(db, user.id, days, TOP_CONTENT_ITEMS).await?;

    Ok(Json(AnalyticsResponse {
        totals: RangeTotals {
            views: totals.views,
            watch_time_ms: totals.watch_time_ms,
            subscribers_gained: totals.subscribers_gained,
        },
        series: series
            .into_iter()
            .map(|s| SeriesPoint {
                date: s.date,
                views: s.views,
                watch_time_ms: s.watch_time_ms,
            })
            .collect(),
        top_content: top
            .into_iter()
            .map(|t| TopContent {
                id: t.id,
                kind: t.kind,
                title: t.title,
                thumbnail_url: t.thumbnail_key.map(|k| {
                    let access =
                        media_access::for_video(t.id, Some(&t.visibility), Some(&t.status));
                    state.media_url(&k, &access)
                }),
                views: t.views,
                watch_time_ms: t.watch_time_ms,
            })
            .collect(),
    }))
}

pub async fn comments(
    user: CurrentUser,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<StudioComment>>, AppError> {
    let limit = params.limit();
    let rows =
        repository::list_comments(state.db(), user.id, params.decode_cursor()?, limit).await?;
    let storage = state.storage().as_ref();
    let items: Vec<StudioComment> = rows.into_iter().map(|r| comment(r, storage)).collect();
    Ok(Json(Page::build(items, limit, |c| Cursor {
        created_at: c.created_at,
        id: c.id,
    })))
}

pub async fn get_settings(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<SettingsResponse>, AppError> {
    let row = repository::settings(state.db(), user.id).await?;
    Ok(Json(settings(row, state.storage().as_ref())))
}

pub async fn update_settings(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<UpdateSettingsRequest>,
) -> Result<Json<SettingsResponse>, AppError> {
    let display_name = body
        .display_name
        .as_ref()
        .map(|o| o.as_deref().map(str::trim));
    let avatar_key = body.avatar_key.as_ref().map(|o| o.as_deref());
    let banner_key = body.banner_key.as_ref().map(|o| o.as_deref());
    policy::validate_settings(
        display_name.flatten(),
        body.bio.as_deref(),
        body.default_visibility.as_deref(),
        &[avatar_key.flatten(), banner_key.flatten()],
    )?;

    let row = repository::update_settings(
        state.db(),
        user.id,
        SettingsPatch {
            display_name,
            bio: body.bio.as_deref(),
            avatar_key,
            banner_key,
            default_visibility: body.default_visibility.as_deref(),
        },
    )
    .await?;
    Ok(Json(settings(row, state.storage().as_ref())))
}

// ---------------------------------------------------------------- mapping --

/// Studio rows are the signed-in creator's own content, so restricted
/// thumbnails are signed for them.
fn content_item(row: ContentRow, state: &AppState) -> ContentItem {
    let is_video = row.kind != "post";
    let access = if is_video {
        media_access::for_video(row.id, row.visibility.as_deref(), row.status.as_deref())
    } else {
        MediaAccess::Public
    };
    ContentItem {
        id: row.id,
        kind: row.kind,
        title: row.title,
        status: row.status,
        visibility: row.visibility,
        thumbnail_url: row.media_key.map(|k| state.media_url(&k, &access)),
        // Post images are public (posts have no visibility).
        image_variants: ImageVariants::from_keys(
            row.image_thumb_key.as_deref(),
            row.image_medium_key.as_deref(),
            |k| state.storage().get_url(k),
        ),
        created_at: row.created_at,
        published_at: row.published_at,
        duration_ms: row.duration_ms,
        view_count: row.view_count,
        like_count: row.like_count,
        comment_count: row.comment_count,
        failure_reason: row.failure_reason,
        can_edit: is_video,
        can_delete: true,
    }
}

fn comment(row: CommentRow, storage: &dyn StorageService) -> StudioComment {
    StudioComment {
        id: row.id,
        body: row.body,
        created_at: row.created_at,
        parent_id: row.parent_id,
        author: CommentAuthor {
            id: row.author_id,
            username: row.author_username,
            avatar_url: avatar_url(storage, row.author_avatar_key, row.author_avatar_url),
        },
        target: CommentTarget {
            kind: row.target_kind,
            id: row.target_id,
            title: row.target_title,
        },
    }
}

fn settings(row: SettingsRow, storage: &dyn StorageService) -> SettingsResponse {
    SettingsResponse {
        display_name: row.display_name,
        bio: row.bio,
        avatar_url: avatar_url(storage, row.avatar_key.clone(), row.avatar_url),
        avatar_key: row.avatar_key,
        banner_url: row.banner_key.as_deref().map(|k| storage.get_url(k)),
        banner_key: row.banner_key,
        default_visibility: row.default_visibility,
    }
}

/// Prefer our stored avatar object; fall back to the legacy URL column (e.g. a
/// Google profile picture) while it still exists.
fn avatar_url(
    storage: &dyn StorageService,
    key: Option<String>,
    legacy_url: Option<String>,
) -> Option<String> {
    key.map(|k| storage.get_url(&k)).or(legacy_url)
}
