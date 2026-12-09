//! All SQL for the transcoding queue (`video_jobs`) and the `videos` columns
//! the worker owns (`status`, `hls_manifest_key`, `thumbnail_key`,
//! `duration_ms`, `width`, `height`, `source_key`, `published_at`).
//!
//! Ownership of a running job is proven by its attempt number: every claim
//! bumps `attempts`, so a worker whose lock expired and was reclaimed can no
//! longer heartbeat, complete or fail the job (its updates match zero rows).

use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

/// A job this worker holds.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ClaimedJob {
    pub job_id: Uuid,
    pub video_id: Uuid,
    /// Attempt number of this claim (1-based); the ownership token.
    pub attempt: i32,
    pub source_key: Option<String>,
    /// `reel` or `video`; decides which duration limit applies.
    pub kind: String,
}

/// What to write on the video when a transcode succeeds.
#[derive(Debug, Clone)]
pub struct Published {
    pub hls_manifest_key: String,
    pub thumbnail_key: String,
    pub duration_ms: i32,
    pub width: i32,
    pub height: i32,
}

/// Claim the oldest claimable job: queued, or running with a lock older than
/// `lock_timeout` (its worker died), and with attempts left. Marks the video
/// `processing`.
pub async fn claim(
    db: &PgPool,
    max_attempts: i32,
    lock_timeout: Duration,
) -> Result<Option<ClaimedJob>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let claimed: Option<(Uuid, Uuid, i32)> = sqlx::query_as(
        "WITH next AS (
             SELECT id FROM video_jobs
             WHERE attempts < $1
               AND (state = 'queued'
                    OR (state = 'running' AND locked_at < now() - make_interval(secs => $2)))
             ORDER BY created_at, id
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         UPDATE video_jobs j
            SET state = 'running', attempts = j.attempts + 1, locked_at = now()
           FROM next
          WHERE j.id = next.id
         RETURNING j.id, j.video_id, j.attempts",
    )
    .bind(max_attempts)
    .bind(lock_timeout.as_secs_f64())
    .fetch_optional(&mut *tx)
    .await?;

    let Some((job_id, video_id, attempt)) = claimed else {
        return Ok(None);
    };
    let (source_key, kind): (Option<String>, String) = sqlx::query_as(
        "UPDATE videos SET status = 'processing' WHERE id = $1 RETURNING source_key, kind",
    )
    .bind(video_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;

    Ok(Some(ClaimedJob {
        job_id,
        video_id,
        attempt,
        source_key,
        kind,
    }))
}

/// A running job whose worker died on its last allowed attempt can never be
/// claimed again; fail it (and its video) so it does not sit in `processing`
/// forever. Returns the video id of one such job, if any.
pub async fn fail_abandoned(
    db: &PgPool,
    max_attempts: i32,
    lock_timeout: Duration,
    reason: &str,
) -> Result<Option<Uuid>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let video_id: Option<Uuid> = sqlx::query_scalar(
        "WITH dead AS (
             SELECT id FROM video_jobs
             WHERE state = 'running' AND attempts >= $1
               AND locked_at < now() - make_interval(secs => $2)
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         UPDATE video_jobs j
            SET state = 'failed', last_error = $3, locked_at = NULL
           FROM dead
          WHERE j.id = dead.id
         RETURNING j.video_id",
    )
    .bind(max_attempts)
    .bind(lock_timeout.as_secs_f64())
    .bind(reason)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(id) = video_id {
        mark_video_failed(&mut tx, id).await?;
    }
    tx.commit().await?;
    Ok(video_id)
}

/// Refresh the lock of a job we still own. `false` means it was reclaimed or
/// deleted and the caller should stop.
pub async fn heartbeat(db: &PgPool, job: &ClaimedJob) -> Result<bool, sqlx::Error> {
    let res = sqlx::query(
        "UPDATE video_jobs SET locked_at = now()
          WHERE id = $1 AND attempts = $2 AND state = 'running'",
    )
    .bind(job.job_id)
    .bind(job.attempt)
    .execute(db)
    .await?;
    Ok(res.rows_affected() == 1)
}

/// Mark the job done and the video ready. `false` (nothing written) if this
/// worker no longer owns the job.
pub async fn complete(
    db: &PgPool,
    job: &ClaimedJob,
    published: &Published,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let owned = sqlx::query(
        "UPDATE video_jobs SET state = 'done', locked_at = NULL, last_error = NULL
          WHERE id = $1 AND attempts = $2 AND state = 'running'",
    )
    .bind(job.job_id)
    .bind(job.attempt)
    .execute(&mut *tx)
    .await?
    .rows_affected()
        == 1;
    if !owned {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE videos
            SET status = 'ready', hls_manifest_key = $2, thumbnail_key = $3,
                duration_ms = $4, width = $5, height = $6, source_key = NULL,
                published_at = COALESCE(published_at, now())
          WHERE id = $1",
    )
    .bind(job.video_id)
    .bind(&published.hls_manifest_key)
    .bind(&published.thumbnail_key)
    .bind(published.duration_ms)
    .bind(published.width)
    .bind(published.height)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(true)
}

/// Record a failed attempt: back to `queued` while attempts remain, else
/// `failed` (and the video too). `None` if this worker no longer owns the job;
/// `Some(true)` if the failure was final.
pub async fn record_failure(
    db: &PgPool,
    job: &ClaimedJob,
    error: &str,
    max_attempts: i32,
) -> Result<Option<bool>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let state: Option<String> = sqlx::query_scalar(
        "UPDATE video_jobs
            SET state = CASE WHEN attempts >= $3 THEN 'failed' ELSE 'queued' END,
                last_error = $4, locked_at = NULL
          WHERE id = $1 AND attempts = $2 AND state = 'running'
         RETURNING state",
    )
    .bind(job.job_id)
    .bind(job.attempt)
    .bind(max_attempts)
    .bind(error)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(state) = state else {
        return Ok(None);
    };
    let terminal = state == "failed";
    if terminal {
        mark_video_failed(&mut tx, job.video_id).await?;
    }
    tx.commit().await?;
    Ok(Some(terminal))
}

/// Whether the job row still exists (it is cascaded away when its video is
/// deleted mid-transcode).
pub async fn job_exists(db: &PgPool, job_id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM video_jobs WHERE id = $1)")
        .bind(job_id)
        .fetch_one(db)
        .await
}

async fn mark_video_failed(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    video_id: Uuid,
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE videos SET status = 'failed' WHERE id = $1")
        .bind(video_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
