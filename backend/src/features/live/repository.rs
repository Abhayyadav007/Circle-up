//! SQL for the live slice.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

use super::playlist::{PlaylistSegment, WINDOW};

/// A stream counts as live (listed, joinable) while it had activity this recently.
pub const FRESH_SECS: i32 = 60;
/// A viewer counts while their last heartbeat is this recent.
pub const VIEWER_SECS: i32 = 30;

#[derive(Debug, sqlx::FromRow)]
pub struct StreamRow {
    pub id: Uuid,
    pub title: String,
    pub status: String,
    pub owner_id: Uuid,
    pub owner_username: String,
    pub owner_display_name: Option<String>,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    pub last_seq: Option<i32>,
    pub vod_video_id: Option<Uuid>,
    pub viewer_count: i64,
}

impl StreamRow {
    pub fn cursor(&self) -> Cursor {
        Cursor {
            created_at: self.started_at,
            id: self.id,
        }
    }
}

fn select_stream() -> String {
    format!(
        "SELECT s.id, s.title, s.status, s.owner_id,
                u.username AS owner_username, u.display_name AS owner_display_name,
                s.started_at, s.ended_at, s.last_seq, s.vod_video_id,
                CASE WHEN s.status = 'live' THEN
                    (SELECT count(*) FROM live_viewers v
                      WHERE v.stream_id = s.id
                        AND v.last_seen > now() - make_interval(secs => {VIEWER_SECS}))
                ELSE 0 END AS viewer_count
           FROM live_streams s
           JOIN users u ON u.id = s.owner_id"
    )
}

pub async fn by_id(db: &PgPool, id: Uuid) -> Result<Option<StreamRow>, AppError> {
    Ok(
        sqlx::query_as::<_, StreamRow>(&format!("{} WHERE s.id = $1", select_stream()))
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

/// Live-now streams, newest first (keyset on `started_at, id`); fetches
/// `limit + 1` so the caller can tell whether there is a next page.
pub async fn list_live(
    db: &PgPool,
    cursor: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<StreamRow>, AppError> {
    let sql = format!(
        "{} WHERE s.status = 'live'
              AND COALESCE(s.last_segment_at, s.started_at) > now() - make_interval(secs => {FRESH_SECS})
              AND ($1::timestamptz IS NULL OR (s.started_at, s.id) < ($1, $2))
            ORDER BY s.started_at DESC, s.id DESC
            LIMIT $3",
        select_stream()
    );
    Ok(sqlx::query_as::<_, StreamRow>(&sql)
        .bind(cursor.map(|c| c.created_at))
        .bind(cursor.map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// The facts ingest/end need, read with the row locked.
#[derive(Debug, sqlx::FromRow)]
pub struct LockedStream {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub title: String,
    pub status: String,
    pub last_seq: Option<i32>,
    pub fresh: bool,
    pub vod_video_id: Option<Uuid>,
}

const LOCKED_COLUMNS: &str = "id, owner_id, title, status, last_seq, vod_video_id,
    COALESCE(last_segment_at, started_at) > now() - make_interval(secs => 60) AS fresh";

/// Lock a stream owned by `owner` (`None`: missing or not theirs).
pub async fn lock_owned(
    conn: &mut PgConnection,
    id: Uuid,
    owner: Uuid,
) -> Result<Option<LockedStream>, AppError> {
    Ok(sqlx::query_as::<_, LockedStream>(&format!(
        "SELECT {LOCKED_COLUMNS} FROM live_streams WHERE id = $1 AND owner_id = $2 FOR UPDATE"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(conn)
    .await?)
}

/// Lock `owner`'s current live stream, if any.
pub async fn lock_current(
    conn: &mut PgConnection,
    owner: Uuid,
) -> Result<Option<LockedStream>, AppError> {
    Ok(sqlx::query_as::<_, LockedStream>(&format!(
        "SELECT {LOCKED_COLUMNS} FROM live_streams WHERE owner_id = $1 AND status = 'live' FOR UPDATE"
    ))
    .bind(owner)
    .fetch_optional(conn)
    .await?)
}

pub async fn insert_stream(
    conn: &mut PgConnection,
    owner: Uuid,
    title: &str,
) -> Result<Uuid, AppError> {
    let res = sqlx::query_scalar(
        "INSERT INTO live_streams (owner_id, title) VALUES ($1, $2) RETURNING id",
    )
    .bind(owner)
    .bind(title)
    .fetch_one(conn)
    .await;
    match res {
        Ok(id) => Ok(id),
        Err(sqlx::Error::Database(e)) if e.is_unique_violation() => {
            Err(AppError::conflict("you are already live"))
        }
        Err(e) => Err(e.into()),
    }
}

/// Mark ended; with `vod` set, also create the recording's video row (status
/// `uploaded`, source to be written by the VOD builder).
pub async fn mark_ended(
    conn: &mut PgConnection,
    stream: &LockedStream,
    vod: Option<(Uuid, &str)>,
) -> Result<(), AppError> {
    if let Some((video_id, source_key)) = vod {
        sqlx::query(
            "INSERT INTO videos (id, author_id, kind, title, visibility, source_key)
             VALUES ($1, $2, 'video', $3, 'public', $4)",
        )
        .bind(video_id)
        .bind(stream.owner_id)
        .bind(&stream.title)
        .bind(source_key)
        .execute(&mut *conn)
        .await?;
    }
    sqlx::query(
        "UPDATE live_streams SET status = 'ended', ended_at = now(), vod_video_id = $2 WHERE id = $1",
    )
    .bind(stream.id)
    .bind(vod.map(|(id, _)| id))
    .execute(conn)
    .await?;
    Ok(())
}

/// `(sha256, duration_ms)` of a stored segment.
pub async fn stored_segment(
    conn: &mut PgConnection,
    stream: Uuid,
    seq: i32,
) -> Result<Option<(String, i32)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT sha256, duration_ms FROM live_segments WHERE stream_id = $1 AND seq = $2",
    )
    .bind(stream)
    .bind(seq)
    .fetch_optional(conn)
    .await?)
}

pub async fn insert_segment(
    conn: &mut PgConnection,
    stream: Uuid,
    seq: i32,
    key: &str,
    duration_ms: i32,
    sha256: &str,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO live_segments (stream_id, seq, key, duration_ms, sha256) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(stream)
    .bind(seq)
    .bind(key)
    .bind(duration_ms)
    .bind(sha256)
    .execute(&mut *conn)
    .await?;
    sqlx::query("UPDATE live_streams SET last_seq = $2, last_segment_at = now() WHERE id = $1")
        .bind(stream)
        .bind(seq)
        .execute(conn)
        .await?;
    Ok(())
}

/// The last [`WINDOW`] segments, ascending.
pub async fn window(
    conn: &mut PgConnection,
    stream: Uuid,
) -> Result<Vec<PlaylistSegment>, AppError> {
    let mut rows: Vec<(i32, i32)> = sqlx::query_as(
        "SELECT seq, duration_ms FROM live_segments WHERE stream_id = $1 ORDER BY seq DESC LIMIT $2",
    )
    .bind(stream)
    .bind(WINDOW as i64)
    .fetch_all(conn)
    .await?;
    rows.reverse();
    Ok(rows
        .into_iter()
        .map(|(seq, duration_ms)| PlaylistSegment { seq, duration_ms })
        .collect())
}

/// Every segment key of a stream, in order (for the recording).
pub async fn all_segment_keys(db: &PgPool, stream: Uuid) -> Result<Vec<String>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT key FROM live_segments WHERE stream_id = $1 ORDER BY seq")
            .bind(stream)
            .fetch_all(db)
            .await?,
    )
}

// ------------------------------------------------------------- viewers --

/// `Some(status)` of a stream, `None` when missing.
pub async fn status_of(db: &PgPool, id: Uuid) -> Result<Option<(String, Uuid)>, AppError> {
    Ok(
        sqlx::query_as("SELECT status, owner_id FROM live_streams WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

pub async fn heartbeat(db: &PgPool, stream: Uuid, viewer: Uuid) -> Result<i64, AppError> {
    sqlx::query(
        "INSERT INTO live_viewers (stream_id, viewer_id) VALUES ($1, $2)
         ON CONFLICT (stream_id, viewer_id) DO UPDATE SET last_seen = now()",
    )
    .bind(stream)
    .bind(viewer)
    .execute(db)
    .await?;
    Ok(sqlx::query_scalar(&format!(
        "SELECT count(*) FROM live_viewers
          WHERE stream_id = $1 AND last_seen > now() - make_interval(secs => {VIEWER_SECS})"
    ))
    .bind(stream)
    .fetch_one(db)
    .await?)
}

// ----------------------------------------------------------------- chat --

#[derive(Debug, sqlx::FromRow)]
pub struct ChatRow {
    pub id: i64,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub author_id: Uuid,
    pub author_username: String,
    pub author_display_name: Option<String>,
}

const SELECT_CHAT: &str = "SELECT m.id, m.body, m.created_at, m.author_id,
        u.username AS author_username, u.display_name AS author_display_name
   FROM live_chat_messages m JOIN users u ON u.id = m.author_id";

pub async fn is_muted(db: &PgPool, stream: Uuid, user: Uuid) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM live_chat_mutes WHERE stream_id = $1 AND user_id = $2)",
    )
    .bind(stream)
    .bind(user)
    .fetch_one(db)
    .await?)
}

pub async fn recent_messages_by(
    db: &PgPool,
    stream: Uuid,
    author: Uuid,
    secs: i32,
) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM live_chat_messages
          WHERE stream_id = $1 AND author_id = $2 AND created_at > now() - make_interval(secs => $3)",
    )
    .bind(stream)
    .bind(author)
    .bind(f64::from(secs))
    .fetch_one(db)
    .await?)
}

pub async fn insert_message(
    db: &PgPool,
    stream: Uuid,
    author: Uuid,
    body: &str,
) -> Result<ChatRow, AppError> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO live_chat_messages (stream_id, author_id, body) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(stream)
    .bind(author)
    .bind(body)
    .fetch_one(db)
    .await?;
    Ok(
        sqlx::query_as::<_, ChatRow>(&format!("{SELECT_CHAT} WHERE m.id = $1"))
            .bind(id)
            .fetch_one(db)
            .await?,
    )
}

/// Visible messages after `after` (ascending), or the latest `limit` when
/// `after` is `None` (still returned ascending).
pub async fn messages(
    db: &PgPool,
    stream: Uuid,
    after: Option<i64>,
    limit: i64,
) -> Result<Vec<ChatRow>, AppError> {
    match after {
        Some(after) => Ok(sqlx::query_as::<_, ChatRow>(&format!(
            "{SELECT_CHAT} WHERE m.stream_id = $1 AND m.id > $2 AND m.deleted_at IS NULL
              ORDER BY m.id ASC LIMIT $3"
        ))
        .bind(stream)
        .bind(after)
        .bind(limit)
        .fetch_all(db)
        .await?),
        None => {
            let mut rows = sqlx::query_as::<_, ChatRow>(&format!(
                "{SELECT_CHAT} WHERE m.stream_id = $1 AND m.deleted_at IS NULL
                  ORDER BY m.id DESC LIMIT $2"
            ))
            .bind(stream)
            .bind(limit)
            .fetch_all(db)
            .await?;
            rows.reverse();
            Ok(rows)
        }
    }
}

/// Soft-delete a message if `user` wrote it or owns the stream.
pub async fn delete_message(
    db: &PgPool,
    stream: Uuid,
    message: i64,
    user: Uuid,
) -> Result<bool, AppError> {
    let res = sqlx::query(
        "UPDATE live_chat_messages m SET deleted_at = now()
           FROM live_streams s
          WHERE m.id = $1 AND m.stream_id = $2 AND s.id = m.stream_id
            AND m.deleted_at IS NULL AND (m.author_id = $3 OR s.owner_id = $3)",
    )
    .bind(message)
    .bind(stream)
    .bind(user)
    .execute(db)
    .await?;
    Ok(res.rows_affected() == 1)
}

pub async fn user_exists(db: &PgPool, id: Uuid) -> Result<bool, AppError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM users WHERE id = $1)")
            .bind(id)
            .fetch_one(db)
            .await?,
    )
}

pub async fn mute(db: &PgPool, stream: Uuid, user: Uuid, by: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO live_chat_mutes (stream_id, user_id, muted_by) VALUES ($1, $2, $3)
         ON CONFLICT (stream_id, user_id) DO NOTHING",
    )
    .bind(stream)
    .bind(user)
    .bind(by)
    .execute(db)
    .await?;
    Ok(())
}

/// Report a visible message; `false` when it is missing or deleted.
pub async fn report(
    db: &PgPool,
    message: i64,
    reporter: Uuid,
    reason: &str,
) -> Result<bool, AppError> {
    let visible: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM live_chat_messages WHERE id = $1 AND deleted_at IS NULL)",
    )
    .bind(message)
    .fetch_one(db)
    .await?;
    if !visible {
        return Ok(false);
    }
    sqlx::query(
        "INSERT INTO live_chat_reports (message_id, reporter_id, reason) VALUES ($1, $2, $3)
         ON CONFLICT (message_id, reporter_id) DO NOTHING",
    )
    .bind(message)
    .bind(reporter)
    .bind(reason)
    .execute(db)
    .await?;
    Ok(true)
}
