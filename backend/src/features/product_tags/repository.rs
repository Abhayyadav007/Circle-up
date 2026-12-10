//! DB access for `product_tags`.

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::features::stores::repository::{ProductRow, PRODUCT_VISIBLE, SELECT_PRODUCT};
use crate::features::videos::repository::{visible_to, Scope};

use super::policy::TagInput;

/// Tagged content: a video/reel or a post.
#[derive(Debug, Clone, Copy)]
pub enum Content {
    Video(Uuid),
    Post(Uuid),
}

impl Content {
    fn column(self) -> &'static str {
        match self {
            Content::Video(_) => "video_id",
            Content::Post(_) => "post_id",
        }
    }
    fn id(self) -> Uuid {
        match self {
            Content::Video(id) | Content::Post(id) => id,
        }
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct TagRow {
    #[sqlx(flatten)]
    pub product: ProductRow,
    pub timecode_ms: Option<i32>,
    pub position: i16,
}

/// Can `viewer` open the content (videos: the direct-link rule; posts are
/// public)? `false` also for missing content.
pub async fn content_visible(
    db: &PgPool,
    viewer: Option<Uuid>,
    content: Content,
) -> Result<bool, AppError> {
    let query = match content {
        Content::Video(id) => {
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM videos v WHERE v.id = $2 AND {})",
                visible_to("v", "$1", Scope::Direct)
            );
            sqlx::query_scalar(&sql)
                .bind(viewer)
                .bind(id)
                .fetch_one(db)
                .await?
        }
        Content::Post(id) => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM posts WHERE id = $1)")
                .bind(id)
                .fetch_one(db)
                .await?
        }
    };
    Ok(query)
}

/// Tags the viewer can see, in display order.
pub async fn list(
    db: &PgPool,
    viewer: Option<Uuid>,
    content: Content,
) -> Result<Vec<TagRow>, AppError> {
    let select = SELECT_PRODUCT.replacen("SELECT ", "SELECT pt.timecode_ms, pt.position, ", 1);
    let sql = format!(
        "{select}
         JOIN product_tags pt ON pt.product_id = pr.id
         WHERE pt.{col} = $2 AND {PRODUCT_VISIBLE}
         ORDER BY pt.position",
        col = content.column()
    );
    Ok(sqlx::query_as::<_, TagRow>(&sql)
        .bind(viewer)
        .bind(content.id())
        .fetch_all(db)
        .await?)
}

/// Replace the whole tag set of content owned by `owner`, atomically. The
/// caller validates the set first (`policy::validate_tags`).
/// `NotFound("video"|"post")` for content the caller does not own;
/// `NotFound("product")` if any product is not in one of the caller's
/// non-archived stores.
pub async fn replace(
    db: &PgPool,
    owner: Uuid,
    content: Content,
    tags: &[TagInput],
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    // Lock the content row: concurrent PUTs on one item apply one at a time,
    // so a set is always replaced whole.
    let lock = match content {
        Content::Video(_) => "SELECT id FROM videos WHERE id = $1 AND author_id = $2 FOR UPDATE",
        Content::Post(_) => "SELECT id FROM posts WHERE id = $1 AND author_id = $2 FOR UPDATE",
    };
    sqlx::query_scalar::<_, Uuid>(lock)
        .bind(content.id())
        .bind(owner)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or(AppError::NotFound(match content {
            Content::Video(_) => "video",
            Content::Post(_) => "post",
        }))?;

    let ids: Vec<Uuid> = tags.iter().map(|t| t.product_id).collect();
    let owned: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM products pr JOIN stores s ON s.id = pr.store_id
          WHERE pr.id = ANY($1) AND s.owner_id = $2 AND s.status <> 'archived'",
    )
    .bind(&ids)
    .bind(owner)
    .fetch_one(&mut *tx)
    .await?;
    if owned != ids.len() as i64 {
        return Err(AppError::NotFound("product"));
    }

    let col = content.column();
    sqlx::query(&format!("DELETE FROM product_tags WHERE {col} = $1"))
        .bind(content.id())
        .execute(&mut *tx)
        .await?;
    let timecodes: Vec<Option<i32>> = tags
        .iter()
        .map(|t| t.timecode_ms.map(|tc| tc as i32))
        .collect();
    sqlx::query(&format!(
        "INSERT INTO product_tags (product_id, {col}, timecode_ms, position)
         SELECT p, $2, tc, (ord - 1)::smallint
           FROM unnest($1::uuid[], $3::int[]) WITH ORDINALITY AS t(p, tc, ord)"
    ))
    .bind(&ids)
    .bind(content.id())
    .bind(&timecodes)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// `duration_ms` of a video owned by `owner` (`None` while unknown), or
/// `NotFound`.
pub async fn owned_video_duration(
    db: &PgPool,
    owner: Uuid,
    video: Uuid,
) -> Result<Option<i32>, AppError> {
    sqlx::query_scalar::<_, Option<i32>>(
        "SELECT duration_ms FROM videos WHERE id = $1 AND author_id = $2",
    )
    .bind(video)
    .bind(owner)
    .fetch_optional(db)
    .await?
    .ok_or(AppError::NotFound("video"))
}
