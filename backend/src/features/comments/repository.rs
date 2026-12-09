//! DB access for `comments`. A comment targets a post **or** a video (the
//! table's CHECK guarantees exactly one) and may have a top-level `parent_id`.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

/// What a comment is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Post(Uuid),
    Video(Uuid),
}

impl Target {
    fn ids(self) -> (Option<Uuid>, Option<Uuid>) {
        match self {
            Target::Post(id) => (Some(id), None),
            Target::Video(id) => (None, Some(id)),
        }
    }

    fn not_found(self) -> AppError {
        match self {
            Target::Post(_) => AppError::NotFound("post"),
            Target::Video(_) => AppError::NotFound("video"),
        }
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CommentRow {
    pub id: Uuid,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub parent_id: Option<Uuid>,
    pub post_id: Option<Uuid>,
    pub video_id: Option<Uuid>,
    pub author_id: Uuid,
    pub author_username: String,
    pub author_avatar_url: Option<String>,
    pub author_avatar_key: Option<String>,
    /// Author of the post/video this comment is on (for delete permission).
    pub target_author_id: Uuid,
    pub reply_count: i64,
}

impl CommentRow {
    pub fn cursor(&self) -> Cursor {
        Cursor {
            created_at: self.created_at,
            id: self.id,
        }
    }

    pub fn target(&self) -> Target {
        match (self.post_id, self.video_id) {
            (Some(p), _) => Target::Post(p),
            (None, Some(v)) => Target::Video(v),
            // Unreachable: comments_one_target CHECK.
            (None, None) => Target::Post(Uuid::nil()),
        }
    }
}

const SELECT_COMMENT: &str = r#"
    SELECT c.id, c.body, c.created_at, c.parent_id, c.post_id, c.video_id,
           u.id          AS author_id,
           u.username    AS author_username,
           u.avatar_url  AS author_avatar_url,
           u.avatar_key  AS author_avatar_key,
           COALESCE(p.author_id, v.author_id) AS target_author_id,
           (SELECT count(*) FROM comments r WHERE r.parent_id = c.id) AS reply_count
      FROM comments c
      JOIN users u ON u.id = c.author_id
      LEFT JOIN posts  p ON p.id = c.post_id
      LEFT JOIN videos v ON v.id = c.video_id
"#;

/// Insert a comment (or a reply when `parent_id` is set; the caller passes
/// the top-level parent). A missing target maps to 404.
pub async fn create(
    db: &PgPool,
    target: Target,
    author_id: Uuid,
    body: &str,
    parent_id: Option<Uuid>,
) -> Result<CommentRow, AppError> {
    let (post_id, video_id) = target.ids();
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO comments (post_id, video_id, author_id, body, parent_id)
         VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(post_id)
    .bind(video_id)
    .bind(author_id)
    .bind(body)
    .bind(parent_id)
    .fetch_one(db)
    .await
    .map_err(|e| match &e {
        sqlx::Error::Database(d) if d.is_foreign_key_violation() => target.not_found(),
        _ => AppError::Database(e),
    })?;

    by_id(db, id).await?.ok_or(AppError::NotFound("comment"))
}

pub async fn by_id(db: &PgPool, id: Uuid) -> Result<Option<CommentRow>, AppError> {
    let sql = format!("{SELECT_COMMENT} WHERE c.id = $1");
    Ok(sqlx::query_as::<_, CommentRow>(&sql)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// Top-level comments on a post or video, oldest first.
pub async fn list(
    db: &PgPool,
    target: Target,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<CommentRow>, AppError> {
    let (post_id, video_id) = target.ids();
    let sql = format!(
        "{SELECT_COMMENT}
         WHERE c.post_id IS NOT DISTINCT FROM $1
           AND c.video_id IS NOT DISTINCT FROM $2
           AND c.parent_id IS NULL
           AND ($3::timestamptz IS NULL OR (c.created_at, c.id) > ($3::timestamptz, $4::uuid))
         ORDER BY c.created_at ASC, c.id ASC
         LIMIT $5"
    );
    Ok(sqlx::query_as::<_, CommentRow>(&sql)
        .bind(post_id)
        .bind(video_id)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Replies to a comment, oldest first.
pub async fn replies(
    db: &PgPool,
    parent_id: Uuid,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<CommentRow>, AppError> {
    let sql = format!(
        "{SELECT_COMMENT}
         WHERE c.parent_id = $1
           AND ($2::timestamptz IS NULL OR (c.created_at, c.id) > ($2::timestamptz, $3::uuid))
         ORDER BY c.created_at ASC, c.id ASC
         LIMIT $4"
    );
    Ok(sqlx::query_as::<_, CommentRow>(&sql)
        .bind(parent_id)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Delete if `actor` is the comment author or the owner of the post/video it
/// is on. Replies go with it (`ON DELETE CASCADE`). Returns whether a row was
/// removed.
pub async fn delete_permitted(db: &PgPool, id: Uuid, actor: Uuid) -> Result<bool, AppError> {
    let affected = sqlx::query(
        r#"
        DELETE FROM comments c
         WHERE c.id = $1
           AND (   c.author_id = $2
                OR EXISTS(SELECT 1 FROM posts  p WHERE p.id = c.post_id  AND p.author_id = $2)
                OR EXISTS(SELECT 1 FROM videos v WHERE v.id = c.video_id AND v.author_id = $2))
        "#,
    )
    .bind(id)
    .bind(actor)
    .execute(db)
    .await?
    .rows_affected();
    Ok(affected > 0)
}
