//! DB access for `feed`. Builds on `posts::repository::SELECT_POST` and
//! `videos::repository::SELECT_VIDEO` so cards are identical to what the
//! `posts` and `videos` slices return.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;
use crate::features::posts::repository::{PostRow, SELECT_POST};
use crate::features::videos::repository::{visible_to, Scope};

/// One slot of the mixed home feed, before hydration.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FeedRef {
    pub is_post: bool,
    pub id: Uuid,
    /// Post `created_at` or video `published_at`; the keyset is `(sort_at, id)`.
    pub sort_at: DateTime<Utc>,
}

/// Home timeline: posts and listed videos (reels + long videos) by users the
/// viewer follows plus the viewer's own, newest first, keyset-paginated.
/// Signed out (`viewer` NULL) → the same mix from everyone.
///
/// Videos are filtered with `visible_to(.., Scope::Listed)`, so only `ready` +
/// `public` ones appear, the viewer's own included.
pub async fn home_refs(
    db: &PgPool,
    viewer: Option<Uuid>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<FeedRef>, AppError> {
    let by_followed = |alias: &str| {
        format!(
            "($1::uuid IS NULL
              OR {alias}.author_id = $1
              OR {alias}.author_id IN (SELECT followee_id FROM follows WHERE follower_id = $1))"
        )
    };
    let sql = format!(
        "SELECT is_post, id, sort_at FROM (
             SELECT true AS is_post, p.id, p.created_at AS sort_at
               FROM posts p
              WHERE {posts}
             UNION ALL
             SELECT false, v.id, v.published_at
               FROM videos v
              WHERE {videos} AND {listed}
         ) f
         WHERE ($2::timestamptz IS NULL OR (sort_at, id) < ($2::timestamptz, $3::uuid))
         ORDER BY sort_at DESC, id DESC
         LIMIT $4",
        posts = by_followed("p"),
        videos = by_followed("v"),
        listed = visible_to("v", "$1", Scope::Listed),
    );
    Ok(sqlx::query_as::<_, FeedRef>(&sql)
        .bind(viewer)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Posts with the given ids, in no particular order (hydrates [`home_refs`]).
pub async fn posts_by_ids(
    db: &PgPool,
    viewer: Option<Uuid>,
    ids: &[Uuid],
) -> Result<Vec<PostRow>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!("{SELECT_POST} WHERE p.id = ANY($2)");
    Ok(sqlx::query_as::<_, PostRow>(&sql)
        .bind(viewer)
        .bind(ids)
        .fetch_all(db)
        .await?)
}

/// Explore / global recent feed. `viewer` may be `None` (anonymous).
pub async fn explore(
    db: &PgPool,
    viewer: Option<Uuid>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<PostRow>, AppError> {
    let sql = format!(
        "{SELECT_POST}
         WHERE ($2::timestamptz IS NULL OR (p.created_at, p.id) < ($2::timestamptz, $3::uuid))
         ORDER BY p.created_at DESC, p.id DESC
         LIMIT $4"
    );
    Ok(sqlx::query_as::<_, PostRow>(&sql)
        .bind(viewer)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}
