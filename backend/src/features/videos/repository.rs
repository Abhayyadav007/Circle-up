//! DB access for `videos`.
//!
//! **The visibility rule lives here and only here.** [`visible_to`] is the SQL
//! fragment every query that returns videos must use (feeds, search, Studio);
//! [`can_view`] is the same rule in Rust, and an integration test checks the two
//! agree for every visibility × status × viewer combination.
//!
//! - [`Scope::Direct`] (open by id): the owner sees everything; anyone else
//!   sees `ready` videos that are `public` or `unlisted`. Private → 404.
//! - [`Scope::Listed`] (feeds, channel pages, search, counts): only `ready` +
//!   `public`, for everyone, owner included. Owners manage the rest in Studio.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

/// Where a video is being shown; decides which visibility rule applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Opened directly by id (watch page, deep link).
    Direct,
    /// Appears in a list: feeds, channel page, search, counts.
    Listed,
}

/// SQL boolean expression: can `viewer` see the video row aliased `alias`?
///
/// `viewer` is a SQL expression for the viewer's user id, usually a bind
/// parameter such as `"$1"`; it may be NULL (signed out).
///
/// ```ignore
/// let sql = format!("{SELECT_VIDEO} WHERE v.id = $2 AND {}", visible_to("v", "$1", Scope::Direct));
/// ```
pub fn visible_to(alias: &str, viewer: &str, scope: Scope) -> String {
    match scope {
        Scope::Direct => format!(
            "(({alias}.author_id = {viewer}) IS TRUE \
              OR ({alias}.status = 'ready' AND {alias}.visibility IN ('public', 'unlisted')))"
        ),
        Scope::Listed => {
            format!("({alias}.status = 'ready' AND {alias}.visibility = 'public')")
        }
    }
}

/// The facts the visibility rule looks at.
#[derive(Debug, Clone)]
pub struct AccessFacts {
    pub author_id: Uuid,
    pub visibility: String,
    pub status: String,
}

/// [`visible_to`] in Rust, for pure unit tests and in-memory checks.
pub fn can_view(video: &AccessFacts, viewer: Option<Uuid>, scope: Scope) -> bool {
    let ready = video.status == "ready";
    match scope {
        Scope::Direct => {
            viewer == Some(video.author_id)
                || (ready && matches!(video.visibility.as_str(), "public" | "unlisted"))
        }
        Scope::Listed => ready && video.visibility == "public",
    }
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct VideoRow {
    pub id: Uuid,
    pub author_id: Uuid,
    pub kind: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub visibility: String,
    pub source_key: Option<String>,
    pub hls_manifest_key: Option<String>,
    pub thumbnail_key: Option<String>,
    pub duration_ms: Option<i32>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub created_at: DateTime<Utc>,
    pub published_at: Option<DateTime<Utc>>,
    pub author_username: String,
    pub author_display_name: Option<String>,
    pub author_avatar_url: Option<String>,
    pub author_avatar_key: Option<String>,
    pub like_count: i64,
    pub comment_count: i64,
    pub view_count: i64,
    pub viewer_has_liked: bool,
}

impl VideoRow {
    pub fn access(&self) -> AccessFacts {
        AccessFacts {
            author_id: self.author_id,
            visibility: self.visibility.clone(),
            status: self.status.clone(),
        }
    }

    /// Keyset position for lists ordered by `(published_at, id)`. Listed
    /// videos are always `ready`, so `published_at` is set; fall back to
    /// `created_at` defensively.
    pub fn published_cursor(&self) -> Cursor {
        Cursor {
            created_at: self.published_at.unwrap_or(self.created_at),
            id: self.id,
        }
    }
}

/// `$1` is the viewer's user id (or NULL) for `viewer_has_liked`. Append your
/// own `WHERE` (always including [`visible_to`]) / `ORDER BY` / `LIMIT`.
pub const SELECT_VIDEO: &str = r#"
    SELECT v.id, v.author_id, v.kind, v.title, v.description, v.status, v.visibility,
           v.source_key, v.hls_manifest_key, v.thumbnail_key,
           v.duration_ms, v.width, v.height, v.created_at, v.published_at,
           u.username      AS author_username,
           u.display_name  AS author_display_name,
           u.avatar_url    AS author_avatar_url,
           u.avatar_key    AS author_avatar_key,
           (SELECT count(*) FROM likes       l  WHERE l.video_id  = v.id) AS like_count,
           (SELECT count(*) FROM comments    c  WHERE c.video_id  = v.id) AS comment_count,
           (SELECT count(*) FROM video_views vv WHERE vv.video_id = v.id) AS view_count,
           EXISTS(SELECT 1 FROM likes l WHERE l.video_id = v.id AND l.user_id = $1) AS viewer_has_liked
      FROM videos v
      JOIN users u ON u.id = v.author_id
"#;

/// Fields of a new upload row.
pub struct NewVideo<'a> {
    pub id: Uuid,
    pub author_id: Uuid,
    pub kind: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    /// `None` → the author's `default_visibility`.
    pub visibility: Option<&'a str>,
    pub source_key: &'a str,
}

pub async fn create_uploaded(db: &PgPool, new: NewVideo<'_>) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO videos (id, author_id, kind, title, description, visibility, source_key)
         SELECT $1, u.id, $3, $4, $5, COALESCE($6, u.default_visibility), $7
           FROM users u WHERE u.id = $2",
    )
    .bind(new.id)
    .bind(new.author_id)
    .bind(new.kind)
    .bind(new.title)
    .bind(new.description)
    .bind(new.visibility)
    .bind(new.source_key)
    .execute(db)
    .await?;
    Ok(())
}

/// A video `viewer` may open directly, or `None` (missing or not visible).
pub async fn by_id(
    db: &PgPool,
    viewer: Option<Uuid>,
    id: Uuid,
) -> Result<Option<VideoRow>, AppError> {
    let sql = format!(
        "{SELECT_VIDEO} WHERE v.id = $2 AND {}",
        visible_to("v", "$1", Scope::Direct)
    );
    Ok(sqlx::query_as::<_, VideoRow>(&sql)
        .bind(viewer)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// Whether `viewer` may open video `id` directly (likes, comments and views
/// on a video use this). Missing videos are simply not visible.
pub async fn is_visible(db: &PgPool, viewer: Option<Uuid>, id: Uuid) -> Result<bool, AppError> {
    let sql = format!(
        "SELECT EXISTS(SELECT 1 FROM videos v WHERE v.id = $2 AND {})",
        visible_to("v", "$1", Scope::Direct)
    );
    Ok(sqlx::query_scalar::<_, bool>(&sql)
        .bind(viewer)
        .bind(id)
        .fetch_one(db)
        .await?)
}

/// Enqueue the transcode for an owner's upload. Idempotent: only an
/// `uploaded` video gets a job (and moves to `processing`); calling again, or
/// on a video that is already processing/ready/failed, changes nothing.
/// Returns `false` when the video does not exist or is not the owner's.
pub async fn finalize_owned(db: &PgPool, id: Uuid, owner: Uuid) -> Result<bool, AppError> {
    let mut tx = db.begin().await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM videos WHERE id = $1 AND author_id = $2 FOR UPDATE")
            .bind(id)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(status) = status else {
        return Ok(false);
    };
    if status == "uploaded" {
        sqlx::query(
            "INSERT INTO video_jobs (video_id) VALUES ($1) ON CONFLICT (video_id) DO NOTHING",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE videos SET status = 'processing' WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Metadata change; `None` fields are left as they are.
pub struct VideoPatch<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub visibility: Option<&'a str>,
}

pub async fn update_owned(
    db: &PgPool,
    id: Uuid,
    owner: Uuid,
    patch: VideoPatch<'_>,
) -> Result<bool, AppError> {
    let res = sqlx::query(
        "UPDATE videos
            SET title       = COALESCE($3, title),
                description = COALESCE($4, description),
                visibility  = COALESCE($5, visibility)
          WHERE id = $1 AND author_id = $2",
    )
    .bind(id)
    .bind(owner)
    .bind(patch.title)
    .bind(patch.description)
    .bind(patch.visibility)
    .execute(db)
    .await?;
    Ok(res.rows_affected() > 0)
}

/// Delete an owner's video. Returns the storage keys it referenced so the
/// caller can remove the objects, or `None` if nothing was deleted.
pub async fn delete_owned(
    db: &PgPool,
    id: Uuid,
    owner: Uuid,
) -> Result<Option<Vec<String>>, AppError> {
    let keys: Option<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "DELETE FROM videos WHERE id = $1 AND author_id = $2
         RETURNING source_key, hls_manifest_key, thumbnail_key",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?;
    Ok(keys.map(|(a, b, c)| [a, b, c].into_iter().flatten().collect()))
}

/// A channel page: the user's listed videos, newest published first.
pub async fn list_by_username(
    db: &PgPool,
    viewer: Option<Uuid>,
    username: &str,
    kind: Option<&str>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<VideoRow>, AppError> {
    let sql = format!(
        "{SELECT_VIDEO}
         WHERE u.username = $2
           AND {}
           AND ($3::text IS NULL OR v.kind = $3)
           AND ($4::timestamptz IS NULL OR (v.published_at, v.id) < ($4::timestamptz, $5::uuid))
         ORDER BY v.published_at DESC, v.id DESC
         LIMIT $6",
        visible_to("v", "$1", Scope::Listed)
    );
    Ok(sqlx::query_as::<_, VideoRow>(&sql)
        .bind(viewer)
        .bind(username)
        .bind(kind)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: Uuid = Uuid::from_u128(1);
    const OTHER: Uuid = Uuid::from_u128(2);

    fn facts(visibility: &str, status: &str) -> AccessFacts {
        AccessFacts {
            author_id: ME,
            visibility: visibility.into(),
            status: status.into(),
        }
    }

    #[test]
    fn owner_sees_everything_directly() {
        for vis in ["public", "unlisted", "private"] {
            for st in ["uploaded", "processing", "ready", "failed"] {
                assert!(
                    can_view(&facts(vis, st), Some(ME), Scope::Direct),
                    "{vis}/{st}"
                );
            }
        }
    }

    #[test]
    fn others_see_ready_public_and_unlisted_directly_but_never_private() {
        for viewer in [Some(OTHER), None] {
            assert!(can_view(&facts("public", "ready"), viewer, Scope::Direct));
            assert!(can_view(&facts("unlisted", "ready"), viewer, Scope::Direct));
            assert!(!can_view(&facts("private", "ready"), viewer, Scope::Direct));
            assert!(!can_view(
                &facts("public", "processing"),
                viewer,
                Scope::Direct
            ));
            assert!(!can_view(&facts("public", "failed"), viewer, Scope::Direct));
        }
    }

    #[test]
    fn listings_show_only_ready_public_even_to_the_owner() {
        for viewer in [Some(ME), Some(OTHER), None] {
            assert!(can_view(&facts("public", "ready"), viewer, Scope::Listed));
            assert!(!can_view(
                &facts("unlisted", "ready"),
                viewer,
                Scope::Listed
            ));
            assert!(!can_view(&facts("private", "ready"), viewer, Scope::Listed));
            assert!(!can_view(
                &facts("public", "uploaded"),
                viewer,
                Scope::Listed
            ));
        }
    }

    #[test]
    fn sql_fragment_uses_the_given_alias_and_viewer_param() {
        let direct = visible_to("w", "$7", Scope::Direct);
        assert!(direct.contains("w.author_id = $7"), "{direct}");
        assert!(!direct.contains("v."), "{direct}");
        let listed = visible_to("v", "$1", Scope::Listed);
        assert!(listed.contains("v.visibility = 'public'"), "{listed}");
        assert!(listed.contains("v.status = 'ready'"), "{listed}");
    }
}
