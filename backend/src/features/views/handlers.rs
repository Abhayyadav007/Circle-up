//! Handlers for `views`.

use axum::{
    extract::{Path, State},
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::MaybeUser;
use crate::core::error::AppError;
use crate::core::state::AppState;

use super::dto::{RecordViewRequest, RecordViewResponse};
use super::{policy, repository};

pub async fn record(
    MaybeUser(viewer): MaybeUser,
    Path(video_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<RecordViewRequest>,
) -> Result<Json<RecordViewResponse>, AppError> {
    let watched_ms = policy::validate_watched_ms(body.watched_ms)?;
    let counted =
        repository::record(state.db(), video_id, viewer.map(|v| v.id), watched_ms).await?;
    Ok(Json(RecordViewResponse { counted }))
}
