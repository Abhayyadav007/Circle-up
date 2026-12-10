//! Handlers for `videos`.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::{CurrentUser, MaybeUser};
use crate::core::error::AppError;
use crate::core::media_access;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;

use super::dto::{
    validate_description, validate_title, CreateUploadRequest, CreateUploadResponse,
    ListVideosQuery, UpdateVideoRequest, VideoAuthor, VideoDto, VideoKind,
};
use super::repository::{self, NewVideo, VideoPatch, VideoRow};

pub async fn create_upload(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<CreateUploadRequest>,
) -> Result<(StatusCode, Json<CreateUploadResponse>), AppError> {
    let upload = body.validate(&state.config().video)?;

    let video_id = Uuid::new_v4();
    // Everything for one video lives under one prefix; the transcoder writes
    // its renditions and thumbnail next to the source.
    let source_key = format!("videos/{}/{video_id}/source.{}", user.id, upload.extension);
    let presigned = state
        .presign_upload(&source_key, &upload.content_type)
        .await?;

    repository::create_uploaded(
        state.db(),
        NewVideo {
            id: video_id,
            author_id: user.id,
            kind: upload.kind.as_str(),
            title: &upload.title,
            description: &upload.description,
            visibility: upload.visibility.map(|v| v.as_str()),
            source_key: &source_key,
        },
    )
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(CreateUploadResponse {
            video_id,
            source_key,
            upload_url: presigned.url,
            upload_method: presigned.method,
            upload_headers: presigned.headers,
            expires_in: presigned.expires_in,
        }),
    ))
}

pub async fn finalize(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<VideoDto>, AppError> {
    if !repository::finalize_owned(state.db(), id, user.id).await? {
        return Err(AppError::NotFound("video"));
    }
    load(&state, Some(user.id), id).await.map(Json)
}

pub async fn get_video(
    MaybeUser(viewer): MaybeUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<VideoDto>, AppError> {
    load(&state, viewer.map(|v| v.id), id).await.map(Json)
}

pub async fn update_video(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateVideoRequest>,
) -> Result<Json<VideoDto>, AppError> {
    let row = owned(&state, user.id, id).await?;
    let kind = if row.kind == "reel" {
        VideoKind::Reel
    } else {
        VideoKind::Video
    };
    let title = body
        .title
        .as_deref()
        .map(|t| validate_title(kind, t))
        .transpose()?;
    if let Some(d) = &body.description {
        validate_description(d)?;
    }

    repository::update_owned(
        state.db(),
        id,
        user.id,
        VideoPatch {
            title: title.as_deref(),
            description: body.description.as_deref(),
            visibility: body.visibility.map(|v| v.as_str()),
        },
    )
    .await?;
    load(&state, Some(user.id), id).await.map(Json)
}

pub async fn delete_video(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    owned(&state, user.id, id).await?;
    let keys = repository::delete_owned(state.db(), id, user.id)
        .await?
        .ok_or(AppError::NotFound("video"))?;
    // Best-effort cleanup; a storage hiccup must not fail the delete.
    for key in keys {
        if let Err(err) = state.storage().delete(&key).await {
            tracing::warn!(%key, %err, "failed to delete stored object for video");
        }
    }
    // The transcoder writes every rendition segment under `videos/<id>/`
    // (see `video_pipeline::worker::output_key`); only the manifest and
    // thumbnail keys are on the row, so clear the whole prefix.
    let prefix = format!("videos/{id}/");
    if let Err(err) = state.storage().delete_prefix(&prefix).await {
        tracing::warn!(%prefix, %err, "failed to delete renditions for video");
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_user_videos(
    MaybeUser(viewer): MaybeUser,
    Path(username): Path<String>,
    Query(query): Query<ListVideosQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<VideoDto>>, AppError> {
    let params = PageParams {
        cursor: query.cursor,
        limit: query.limit,
    };
    let limit = params.limit();
    let rows = repository::list_by_username(
        state.db(),
        viewer.map(|v| v.id),
        &username.to_lowercase(),
        query.kind.map(|k| k.as_str()),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    let rows = Page::build(rows, limit, VideoRow::published_cursor);
    Ok(Json(Page {
        items: rows.items.into_iter().map(|r| view(&state, r)).collect(),
        next_cursor: rows.next_cursor,
    }))
}

async fn load(state: &AppState, viewer: Option<Uuid>, id: Uuid) -> Result<VideoDto, AppError> {
    repository::by_id(state.db(), viewer, id)
        .await?
        .map(|row| view(state, row))
        .ok_or(AppError::NotFound("video"))
}

/// The video if `user` owns it; 404 if they cannot see it, 403 if they can
/// see it but it is someone else's.
async fn owned(state: &AppState, user: Uuid, id: Uuid) -> Result<VideoRow, AppError> {
    let row = repository::by_id(state.db(), Some(user), id)
        .await?
        .ok_or(AppError::NotFound("video"))?;
    if row.author_id != user {
        return Err(AppError::Forbidden);
    }
    Ok(row)
}

/// Map a DB row to the wire type, resolving storage keys to URLs.
pub(crate) fn view(state: &AppState, row: VideoRow) -> VideoDto {
    let storage = state.storage();
    // Only called for viewers who passed `visible_to`, so issuing signed
    // URLs for unlisted/private media here never reaches anyone else.
    let access = media_access::for_video(row.id, Some(&row.visibility), Some(&row.status));
    VideoDto {
        id: row.id,
        author: VideoAuthor {
            id: row.author_id,
            username: row.author_username,
            display_name: row.author_display_name,
            avatar_url: row
                .author_avatar_key
                .map(|k| storage.get_url(&k))
                .or(row.author_avatar_url),
        },
        kind: row.kind,
        title: row.title,
        description: row.description,
        status: row.status,
        visibility: row.visibility,
        thumbnail_url: row.thumbnail_key.map(|k| state.media_url(&k, &access)),
        hls_url: row.hls_manifest_key.map(|k| state.media_url(&k, &access)),
        duration_ms: row.duration_ms,
        width: row.width,
        height: row.height,
        published_at: row.published_at,
        like_count: row.like_count,
        comment_count: row.comment_count,
        view_count: row.view_count,
        viewer_has_liked: row.viewer_has_liked,
    }
}
