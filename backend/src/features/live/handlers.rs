//! HTTP handlers for `live`.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::CurrentUser;
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;

use super::converter::FfmpegLiveConverter;
use super::dto::{
    ChatMessageDto, ChatPage, ChatQuery, CreateStreamRequest, MuteRequest, ReportRequest,
    SendChatRequest, StreamDto, ViewerCount,
};
use super::repository as repo;
use super::rules::{validate_chat, validate_reason, validate_title};
use super::service::{self, SegmentOutcome, CHAT_BURST, CHAT_WINDOW_SECS};

async fn load(state: &AppState, id: Uuid) -> Result<StreamDto, AppError> {
    let row = repo::by_id(state.db(), id)
        .await?
        .ok_or(AppError::NotFound("live stream"))?;
    Ok(dto(state, row))
}

fn dto(state: &AppState, row: repo::StreamRow) -> StreamDto {
    StreamDto::from_row(row, |id| {
        state.storage().get_url(&service::playlist_key(id))
    })
}

/// A stream that must exist and still be live (chat, heartbeats).
async fn require_live(state: &AppState, id: Uuid) -> Result<Uuid, AppError> {
    match repo::status_of(state.db(), id).await? {
        None => Err(AppError::NotFound("live stream")),
        Some((status, _)) if status != "live" => Err(AppError::conflict("this stream has ended")),
        Some((_, owner)) => Ok(owner),
    }
}

pub async fn create_stream(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<CreateStreamRequest>,
) -> Result<(StatusCode, Json<StreamDto>), AppError> {
    let title = validate_title(&body.title)?;
    let id = service::create_stream(&state, user.id, &title).await?;
    Ok((StatusCode::CREATED, Json(load(&state, id).await?)))
}

pub async fn list_live(
    State(state): State<AppState>,
    Query(params): Query<PageParams>,
) -> Result<Json<Page<StreamDto>>, AppError> {
    let cursor = params.decode_cursor()?;
    let limit = params.limit();
    let rows = repo::list_live(state.db(), cursor.as_ref(), limit).await?;
    let page = Page::build(rows, limit, repo::StreamRow::cursor);
    Ok(Json(Page {
        items: page.items.into_iter().map(|r| dto(&state, r)).collect(),
        next_cursor: page.next_cursor,
    }))
}

pub async fn get_stream(
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<StreamDto>, AppError> {
    load(&state, id).await.map(Json)
}

pub async fn end_stream(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<StreamDto>, AppError> {
    if !service::end_stream(&state, user.id, id).await? {
        return Err(AppError::NotFound("live stream"));
    }
    load(&state, id).await.map(Json)
}

pub async fn put_segment(
    user: CurrentUser,
    Path((id, seq)): Path<(Uuid, i64)>,
    State(state): State<AppState>,
    body: Bytes,
) -> Result<(StatusCode, Json<SegmentOutcome>), AppError> {
    let converter = FfmpegLiveConverter::from_config(state.config());
    let outcome = service::ingest_segment(&state, &converter, user.id, id, seq, body).await?;
    let status = if outcome.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(outcome)))
}

pub async fn heartbeat(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ViewerCount>, AppError> {
    require_live(&state, id).await?;
    let viewer_count = repo::heartbeat(state.db(), id, user.id).await?;
    Ok(Json(ViewerCount { viewer_count }))
}

pub async fn list_chat(
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Query(query): Query<ChatQuery>,
) -> Result<Json<ChatPage>, AppError> {
    let after = query.after()?;
    if repo::status_of(state.db(), id).await?.is_none() {
        return Err(AppError::NotFound("live stream"));
    }
    let rows = repo::messages(state.db(), id, after, query.limit()).await?;
    let next_cursor = rows
        .last()
        .map(|m| m.id)
        .or(after)
        .map(|n| n.to_string());
    Ok(Json(ChatPage {
        items: rows.into_iter().map(ChatMessageDto::from).collect(),
        next_cursor,
    }))
}

pub async fn send_chat(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<SendChatRequest>,
) -> Result<(StatusCode, Json<ChatMessageDto>), AppError> {
    let text = validate_chat(&body.body)?;
    require_live(&state, id).await?;
    if repo::is_muted(state.db(), id, user.id).await? {
        return Err(AppError::Forbidden);
    }
    if repo::recent_messages_by(state.db(), id, user.id, CHAT_WINDOW_SECS).await? >= CHAT_BURST {
        return Err(AppError::TooManyRequests(format!(
            "slow down: up to {CHAT_BURST} messages per {CHAT_WINDOW_SECS} seconds"
        )));
    }
    let row = repo::insert_message(state.db(), id, user.id, &text).await?;
    Ok((StatusCode::CREATED, Json(row.into())))
}

pub async fn delete_chat(
    user: CurrentUser,
    Path((id, message_id)): Path<(Uuid, i64)>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    if !repo::delete_message(state.db(), id, message_id, user.id).await? {
        return Err(AppError::NotFound("chat message"));
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mute(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<MuteRequest>,
) -> Result<StatusCode, AppError> {
    match repo::status_of(state.db(), id).await? {
        Some((_, owner)) if owner == user.id => {}
        _ => return Err(AppError::NotFound("live stream")),
    }
    if body.user_id == user.id {
        return Err(AppError::bad_request("you can't mute yourself"));
    }
    if !repo::user_exists(state.db(), body.user_id).await? {
        return Err(AppError::NotFound("user"));
    }
    repo::mute(state.db(), id, body.user_id, user.id).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn report(
    user: CurrentUser,
    Path(message_id): Path<i64>,
    State(state): State<AppState>,
    body: Option<Json<ReportRequest>>,
) -> Result<StatusCode, AppError> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    let reason = validate_reason(body.reason.as_deref())?;
    if !repo::report(state.db(), message_id, user.id, &reason).await? {
        return Err(AppError::NotFound("chat message"));
    }
    Ok(StatusCode::NO_CONTENT)
}
