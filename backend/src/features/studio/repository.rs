//! DB access for `studio`. Every query is filtered by the creator's id.
//!
//! Analytics days are UTC calendar days; a range of N days is today plus the
//! N-1 days before it.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

/// Start of the range: midnight UTC, `days - 1` days before today. `$n` is the
/// placeholder holding the day count.
fn range_start(n: u8) -> String {
    format!("(((now() AT TIME ZONE 'UTC')::date - (${n}::int - 1))::timestamp AT TIME ZONE 'UTC')")
}

#[derive(Debug, sqlx::FromRow)]
pub struct ContentRow {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub status: Option<String>,
    pub visibility: Option<String>,
    pub media_key: Option<String>,
    /// Post image variants; always NULL for videos.
    pub image_thumb_key: Option<String>,
    pub image_medium_key: Option<String>,
    pub created_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
    pub duration_ms: Option<i32>,
    pub view_count: Option<i64>,
    pub like_count: i64,
    pub comment_count: i64,
    pub failure_reason: Option<String>,
}

pub struct ContentQuery<'a> {
    pub kinds: &'a [&'a str],
    pub visibility: Option<&'a str>,
    pub include_posts: bool,
    pub after: Option<Cursor>,
    pub limit: i64,
}

/// The creator's videos and (optionally) posts, newest first; fetches
/// `limit + 1` rows for [`crate::core::pagination::Page::build`].
pub async fn list_content(
    db: &PgPool,
    author_id: Uuid,
    q: ContentQuery<'_>,
) -> Result<Vec<ContentRow>, AppError> {
    let kinds: Vec<String> = q.kinds.iter().map(|k| k.to_string()).collect();
    Ok(sqlx::query_as::<_, ContentRow>(
        r#"
        SELECT * FROM (
            SELECT v.id, v.kind, v.title, v.status, v.visibility,
                   v.thumbnail_key AS media_key,
                   NULL::text AS image_thumb_key, NULL::text AS image_medium_key,
                   v.created_at, v.published_at, v.duration_ms,
                   (SELECT count(*) FROM video_views vv WHERE vv.video_id = v.id) AS view_count,
                   (SELECT count(*) FROM likes l WHERE l.video_id = v.id)          AS like_count,
                   (SELECT count(*) FROM comments c WHERE c.video_id = v.id)       AS comment_count,
                   CASE WHEN v.status = 'failed'
                        THEN (SELECT j.last_error FROM video_jobs j WHERE j.video_id = v.id)
                   END AS failure_reason
              FROM videos v
             WHERE v.author_id = $1
               AND v.kind = ANY($2)
               AND ($3::text IS NULL OR v.visibility = $3)
            UNION ALL
            SELECT p.id, 'post', p.caption, NULL, NULL,
                   p.image_key, p.image_thumb_key, p.image_medium_key,
                   p.created_at, NULL, NULL,
                   NULL,
                   (SELECT count(*) FROM likes l WHERE l.post_id = p.id),
                   (SELECT count(*) FROM comments c WHERE c.post_id = p.id),
                   NULL
              FROM posts p
             WHERE $4 AND p.author_id = $1
        ) content
        WHERE ($5::timestamptz IS NULL OR (content.created_at, content.id) < ($5::timestamptz, $6::uuid))
        ORDER BY content.created_at DESC, content.id DESC
        LIMIT $7
        "#,
    )
    .bind(author_id)
    .bind(&kinds)
    .bind(q.visibility)
    .bind(q.include_posts)
    .bind(q.after.as_ref().map(|c| c.created_at))
    .bind(q.after.as_ref().map(|c| c.id))
    .bind(q.limit + 1)
    .fetch_all(db)
    .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct ChannelCounts {
    pub subscribers: i64,
    pub videos: i64,
    pub posts: i64,
    pub views: i64,
    pub watch_time_ms: i64,
}

/// Lifetime numbers for the dashboard.
pub async fn channel_counts(db: &PgPool, author_id: Uuid) -> Result<ChannelCounts, AppError> {
    Ok(sqlx::query_as::<_, ChannelCounts>(
        r#"
        SELECT (SELECT count(*) FROM follows f WHERE f.followee_id = $1) AS subscribers,
               (SELECT count(*) FROM videos v WHERE v.author_id = $1)    AS videos,
               (SELECT count(*) FROM posts p WHERE p.author_id = $1)     AS posts,
               count(vv.id)                                              AS views,
               COALESCE(sum(vv.watched_ms), 0)::bigint                   AS watch_time_ms
          FROM video_views vv
          JOIN videos v ON v.id = vv.video_id
         WHERE v.author_id = $1
        "#,
    )
    .bind(author_id)
    .fetch_one(db)
    .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct RangeTotalsRow {
    pub views: i64,
    pub watch_time_ms: i64,
    pub subscribers_gained: i64,
}

/// Views, watch time and new subscribers over the last `days` days.
pub async fn range_totals(
    db: &PgPool,
    author_id: Uuid,
    days: i32,
) -> Result<RangeTotalsRow, AppError> {
    let start = range_start(2);
    let sql = format!(
        r#"
        SELECT count(vv.id)                            AS views,
               COALESCE(sum(vv.watched_ms), 0)::bigint AS watch_time_ms,
               (SELECT count(*) FROM follows f
                 WHERE f.followee_id = $1 AND f.created_at >= {start}) AS subscribers_gained
          FROM video_views vv
          JOIN videos v ON v.id = vv.video_id
         WHERE v.author_id = $1 AND vv.created_at >= {start}
        "#
    );
    Ok(sqlx::query_as::<_, RangeTotalsRow>(&sql)
        .bind(author_id)
        .bind(days)
        .fetch_one(db)
        .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct SeriesRow {
    pub date: String,
    pub views: i64,
    pub watch_time_ms: i64,
}

/// One row per UTC day of the range (gaps filled by `generate_series`).
pub async fn daily_series(
    db: &PgPool,
    author_id: Uuid,
    days: i32,
) -> Result<Vec<SeriesRow>, AppError> {
    let start = range_start(2);
    let sql = format!(
        r#"
        SELECT to_char(d.day AT TIME ZONE 'UTC', 'YYYY-MM-DD') AS date,
               count(vv.id)                                     AS views,
               COALESCE(sum(vv.watched_ms), 0)::bigint          AS watch_time_ms
          FROM generate_series({start}, {start} + make_interval(days => $2 - 1),
                               interval '1 day') AS d(day)
          LEFT JOIN (video_views vv JOIN videos v ON v.id = vv.video_id AND v.author_id = $1)
                 ON vv.created_at >= d.day AND vv.created_at < d.day + interval '1 day'
         GROUP BY d.day
         ORDER BY d.day
        "#
    );
    Ok(sqlx::query_as::<_, SeriesRow>(&sql)
        .bind(author_id)
        .bind(days)
        .fetch_all(db)
        .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct TopContentRow {
    pub id: Uuid,
    pub kind: String,
    pub title: String,
    pub thumbnail_key: Option<String>,
    pub visibility: String,
    pub status: String,
    pub views: i64,
    pub watch_time_ms: i64,
}

/// Up to `limit` videos with the most views in the range (posts have no views).
pub async fn top_content(
    db: &PgPool,
    author_id: Uuid,
    days: i32,
    limit: i64,
) -> Result<Vec<TopContentRow>, AppError> {
    let start = range_start(2);
    let sql = format!(
        r#"
        SELECT v.id, v.kind, v.title, v.thumbnail_key, v.visibility, v.status,
               count(*)                       AS views,
               sum(vv.watched_ms)::bigint     AS watch_time_ms
          FROM video_views vv
          JOIN videos v ON v.id = vv.video_id
         WHERE v.author_id = $1 AND vv.created_at >= {start}
         GROUP BY v.id
         ORDER BY views DESC, watch_time_ms DESC, v.id
         LIMIT $3
        "#
    );
    Ok(sqlx::query_as::<_, TopContentRow>(&sql)
        .bind(author_id)
        .bind(days)
        .bind(limit)
        .fetch_all(db)
        .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct CommentRow {
    pub id: Uuid,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub parent_id: Option<Uuid>,
    pub author_id: Uuid,
    pub author_username: String,
    pub author_avatar_key: Option<String>,
    pub author_avatar_url: Option<String>,
    pub target_kind: String,
    pub target_id: Uuid,
    pub target_title: String,
}

/// Comments on any of the creator's posts or videos, newest first; fetches
/// `limit + 1` rows.
pub async fn list_comments(
    db: &PgPool,
    author_id: Uuid,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<CommentRow>, AppError> {
    Ok(sqlx::query_as::<_, CommentRow>(
        r#"
        SELECT c.id, c.body, c.created_at, c.parent_id,
               u.id         AS author_id,
               u.username   AS author_username,
               u.avatar_key AS author_avatar_key,
               u.avatar_url AS author_avatar_url,
               COALESCE(v.kind, 'post')       AS target_kind,
               COALESCE(c.video_id, c.post_id) AS target_id,
               COALESCE(v.title, p.caption)    AS target_title
          FROM comments c
          JOIN users u ON u.id = c.author_id
          LEFT JOIN videos v ON v.id = c.video_id
          LEFT JOIN posts p  ON p.id = c.post_id
         WHERE (v.author_id = $1 OR p.author_id = $1)
           AND ($2::timestamptz IS NULL OR (c.created_at, c.id) < ($2::timestamptz, $3::uuid))
         ORDER BY c.created_at DESC, c.id DESC
         LIMIT $4
        "#,
    )
    .bind(author_id)
    .bind(after.as_ref().map(|c| c.created_at))
    .bind(after.as_ref().map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?)
}

#[derive(Debug, sqlx::FromRow)]
pub struct SettingsRow {
    pub display_name: Option<String>,
    pub bio: String,
    pub avatar_key: Option<String>,
    /// Legacy column (e.g. a Google picture URL) used when no key is set.
    pub avatar_url: Option<String>,
    pub banner_key: Option<String>,
    pub default_visibility: String,
}

pub async fn settings(db: &PgPool, user_id: Uuid) -> Result<SettingsRow, AppError> {
    sqlx::query_as::<_, SettingsRow>(
        "SELECT display_name, bio, avatar_key, avatar_url, banner_key, default_visibility
           FROM users WHERE id = $1",
    )
    .bind(user_id)
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("user"))
}

/// `None` = leave as is; `Some(None)` = clear (nullable fields only).
pub struct SettingsPatch<'a> {
    pub display_name: Option<Option<&'a str>>,
    pub bio: Option<&'a str>,
    pub avatar_key: Option<Option<&'a str>>,
    pub banner_key: Option<Option<&'a str>>,
    pub default_visibility: Option<&'a str>,
}

pub async fn update_settings(
    db: &PgPool,
    user_id: Uuid,
    patch: SettingsPatch<'_>,
) -> Result<SettingsRow, AppError> {
    sqlx::query(
        r#"
        UPDATE users SET
            display_name       = CASE WHEN $2 THEN $3 ELSE display_name END,
            bio                = COALESCE($4, bio),
            avatar_key         = CASE WHEN $5 THEN $6 ELSE avatar_key END,
            banner_key         = CASE WHEN $7 THEN $8 ELSE banner_key END,
            default_visibility = COALESCE($9, default_visibility)
        WHERE id = $1
        "#,
    )
    .bind(user_id)
    .bind(patch.display_name.is_some())
    .bind(patch.display_name.flatten())
    .bind(patch.bio)
    .bind(patch.avatar_key.is_some())
    .bind(patch.avatar_key.flatten())
    .bind(patch.banner_key.is_some())
    .bind(patch.banner_key.flatten())
    .bind(patch.default_visibility)
    .execute(db)
    .await?;
    settings(db, user_id).await
}
