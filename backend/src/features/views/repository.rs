//! DB access for `views`.

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;

use super::policy::{self, DEDUPE_WINDOW_MINUTES};

#[derive(sqlx::FromRow)]
struct VideoGate {
    author_id: Uuid,
    visibility: String,
    status: String,
    duration_ms: Option<i32>,
}

/// Record a view. Returns whether a new view was counted; `NotFound` when the
/// video is missing or not viewable by `viewer` (private videos never leak).
///
/// A signed-in viewer counts once per video per window: a repeat report only
/// raises that view's `watched_ms`. Signed-out viewers cannot be told apart,
/// so each of their reports counts.
pub async fn record(
    db: &PgPool,
    video_id: Uuid,
    viewer: Option<Uuid>,
    watched_ms: i32,
) -> Result<bool, AppError> {
    let mut tx = db.begin().await?;

    let video = sqlx::query_as::<_, VideoGate>(
        "SELECT author_id, visibility, status, duration_ms FROM videos WHERE id = $1",
    )
    .bind(video_id)
    .fetch_optional(&mut *tx)
    .await?
    .filter(|v| policy::can_view(&v.visibility, &v.status, v.author_id, viewer))
    .ok_or(AppError::NotFound("video"))?;

    let watched_ms = video.duration_ms.map_or(watched_ms, |d| watched_ms.min(d));

    if let Some(viewer_id) = viewer {
        // Serialize concurrent reports from one viewer for one video so two
        // racing requests cannot both count.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1::text || $2::text, 0))")
            .bind(video_id)
            .bind(viewer_id)
            .execute(&mut *tx)
            .await?;

        let existing = sqlx::query_scalar::<_, Uuid>(
            r#"
            UPDATE video_views SET watched_ms = GREATEST(watched_ms, $3)
             WHERE id = (SELECT id FROM video_views
                          WHERE video_id = $1 AND viewer_id = $2
                            AND created_at > now() - make_interval(mins => $4)
                          ORDER BY created_at DESC
                          LIMIT 1)
            RETURNING id
            "#,
        )
        .bind(video_id)
        .bind(viewer_id)
        .bind(watched_ms)
        .bind(DEDUPE_WINDOW_MINUTES)
        .fetch_optional(&mut *tx)
        .await?;

        if existing.is_some() {
            tx.commit().await?;
            return Ok(false);
        }
    }

    sqlx::query("INSERT INTO video_views (video_id, viewer_id, watched_ms) VALUES ($1, $2, $3)")
        .bind(video_id)
        .bind(viewer)
        .bind(watched_ms)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}
