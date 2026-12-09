//! DB access for `search`.

use sqlx::PgPool;

use crate::core::error::AppError;
use uuid::Uuid;

/// A user search hit; mapped to `UserSummary` with its avatar resolved.
#[derive(Debug, sqlx::FromRow)]
pub struct UserHit {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_key: Option<String>,
}

/// Case-insensitive prefix + substring match on username / display name.
pub async fn users(db: &PgPool, term: &str, limit: i64) -> Result<Vec<UserHit>, AppError> {
    let like = format!("%{}%", term.replace('%', "\\%").replace('_', "\\_"));
    Ok(sqlx::query_as::<_, UserHit>(
        r#"
        SELECT id, username, display_name, avatar_url, avatar_key
          FROM users
         WHERE username ILIKE $1 OR display_name ILIKE $1
         ORDER BY (username ILIKE $2) DESC, username ASC
         LIMIT $3
        "#,
    )
    .bind(&like)
    .bind(format!("{term}%"))
    .bind(limit)
    .fetch_all(db)
    .await?)
}
