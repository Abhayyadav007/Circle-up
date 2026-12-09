//! DB access for `video_feeds`. Every query filters with
//! `videos::repository::visible_to(.., Scope::Listed)`: only `ready` + `public`
//! videos ever appear in a feed or search result.

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;
use crate::features::videos::repository::{visible_to, Scope, VideoRow, SELECT_VIDEO};

/// `ILIKE` pattern matching `term` anywhere, with `%`, `_` and `\` taken
/// literally (Postgres' default `LIKE` escape character is `\`).
pub fn like_pattern(term: &str) -> String {
    let escaped = term
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

/// Listed videos, newest published first, keyset-paginated on
/// `(published_at, id)`. `kind` and a title search `q` are optional.
pub async fn list(
    db: &PgPool,
    viewer: Option<Uuid>,
    kind: Option<&str>,
    q: Option<&str>,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<VideoRow>, AppError> {
    let sql = format!(
        "{SELECT_VIDEO}
         WHERE {}
           AND ($2::text IS NULL OR v.kind = $2)
           AND ($3::text IS NULL OR v.title ILIKE $3)
           AND ($4::timestamptz IS NULL OR (v.published_at, v.id) < ($4::timestamptz, $5::uuid))
         ORDER BY v.published_at DESC, v.id DESC
         LIMIT $6",
        visible_to("v", "$1", Scope::Listed)
    );
    Ok(sqlx::query_as::<_, VideoRow>(&sql)
        .bind(viewer)
        .bind(kind)
        .bind(q.map(like_pattern))
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Listed videos with the given ids, in no particular order (used to hydrate
/// the mixed home feed).
pub async fn listed_by_ids(
    db: &PgPool,
    viewer: Option<Uuid>,
    ids: &[Uuid],
) -> Result<Vec<VideoRow>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "{SELECT_VIDEO} WHERE v.id = ANY($2) AND {}",
        visible_to("v", "$1", Scope::Listed)
    );
    Ok(sqlx::query_as::<_, VideoRow>(&sql)
        .bind(viewer)
        .bind(ids)
        .fetch_all(db)
        .await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_pattern_wraps_term_for_substring_match() {
        assert_eq!(like_pattern("cat"), "%cat%");
    }

    #[test]
    fn like_pattern_escapes_wildcards_and_backslash() {
        assert_eq!(like_pattern("100%"), "%100\\%%");
        assert_eq!(like_pattern("a_b"), "%a\\_b%");
        assert_eq!(like_pattern("c:\\x"), "%c:\\\\x%");
    }
}
