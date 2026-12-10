//! DB access for `stores`.
//!
//! Visibility rule (the only one): a store is visible to its owner always and
//! to everyone else only while `active`; a product additionally needs
//! `active = true` for non-owners. [`STORE_VISIBLE`] / [`PRODUCT_VISIBLE`]
//! are the SQL fragments, reused by `product_tags` and `ads`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

use super::policy::{PRODUCTS_PER_STORE_MAX, STORES_PER_USER_MAX};

/// `s` = stores alias, `$1` = viewer id (may be NULL).
pub const STORE_VISIBLE: &str = "(s.status = 'active' OR s.owner_id = $1)";
/// `pr` = products alias, `s` = its store, `$1` = viewer id.
pub const PRODUCT_VISIBLE: &str = "((s.status = 'active' AND pr.active) OR s.owner_id = $1)";

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct StoreRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub owner_username: String,
    pub owner_display_name: Option<String>,
    pub name: String,
    pub description: String,
    pub logo_key: Option<String>,
    pub status: String,
    pub product_count: i64,
    pub created_at: DateTime<Utc>,
}

impl StoreRow {
    pub fn cursor(&self) -> Cursor {
        Cursor {
            created_at: self.created_at,
            id: self.id,
        }
    }
}

const SELECT_STORE: &str = r#"
    SELECT s.id, s.owner_id, u.username AS owner_username, u.display_name AS owner_display_name,
           s.name, s.description, s.logo_key, s.status, s.created_at,
           (SELECT count(*) FROM products pr
             WHERE pr.store_id = s.id AND (pr.active OR s.owner_id = $1)) AS product_count
      FROM stores s
      JOIN users u ON u.id = s.owner_id
"#;

pub async fn create_store(
    db: &PgPool,
    owner: Uuid,
    name: &str,
    description: &str,
    logo_key: Option<&str>,
) -> Result<StoreRow, AppError> {
    let mut tx = db.begin().await?;
    // Serialize creates per owner so two racing requests cannot pass the cap.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('stores:' || $1::text, 0))")
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM stores WHERE owner_id = $1")
        .bind(owner)
        .fetch_one(&mut *tx)
        .await?;
    if count >= STORES_PER_USER_MAX {
        return Err(AppError::conflict(
            "you already own the maximum of 10 stores",
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO stores (owner_id, name, description, logo_key) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(owner)
    .bind(name)
    .bind(description)
    .bind(logo_key)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    store_by_id(db, Some(owner), id)
        .await?
        .ok_or(AppError::NotFound("store"))
}

/// The store if `viewer` may see it.
pub async fn store_by_id(
    db: &PgPool,
    viewer: Option<Uuid>,
    id: Uuid,
) -> Result<Option<StoreRow>, AppError> {
    let sql = format!("{SELECT_STORE} WHERE s.id = $2 AND {STORE_VISIBLE}");
    Ok(sqlx::query_as::<_, StoreRow>(&sql)
        .bind(viewer)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// The owner's stores, every status, newest first.
pub async fn list_owned(
    db: &PgPool,
    owner: Uuid,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<StoreRow>, AppError> {
    let sql = format!(
        "{SELECT_STORE}
         WHERE s.owner_id = $1
           AND ($2::timestamptz IS NULL OR (s.created_at, s.id) < ($2::timestamptz, $3::uuid))
         ORDER BY s.created_at DESC, s.id DESC
         LIMIT $4"
    );
    Ok(sqlx::query_as::<_, StoreRow>(&sql)
        .bind(owner)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// A user's active stores (what anyone may see on a profile).
pub async fn list_public(
    db: &PgPool,
    viewer: Option<Uuid>,
    username: &str,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<StoreRow>, AppError> {
    let sql = format!(
        "{SELECT_STORE}
         WHERE u.username = $2 AND s.status = 'active'
           AND ($3::timestamptz IS NULL OR (s.created_at, s.id) < ($3::timestamptz, $4::uuid))
         ORDER BY s.created_at DESC, s.id DESC
         LIMIT $5"
    );
    Ok(sqlx::query_as::<_, StoreRow>(&sql)
        .bind(viewer)
        .bind(username)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

pub struct StorePatch<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub logo_key: Option<Option<&'a str>>,
    pub status: Option<&'a str>,
}

/// Update an owned store. `NotFound` for others' stores; `Conflict` when the
/// store is archived (read-only).
pub async fn update_store(
    db: &PgPool,
    owner: Uuid,
    id: Uuid,
    patch: StorePatch<'_>,
) -> Result<StoreRow, AppError> {
    let status = owned_store_status(db, owner, id).await?;
    if status == "archived" {
        return Err(AppError::conflict("archived stores cannot be changed"));
    }
    sqlx::query(
        r#"
        UPDATE stores SET
            name        = COALESCE($3, name),
            description = COALESCE($4, description),
            logo_key    = CASE WHEN $5 THEN $6 ELSE logo_key END,
            status      = COALESCE($7, status)
        WHERE id = $1 AND owner_id = $2 AND status <> 'archived'
        "#,
    )
    .bind(id)
    .bind(owner)
    .bind(patch.name)
    .bind(patch.description)
    .bind(patch.logo_key.is_some())
    .bind(patch.logo_key.flatten())
    .bind(patch.status)
    .execute(db)
    .await?;
    store_by_id(db, Some(owner), id)
        .await?
        .ok_or(AppError::NotFound("store"))
}

/// Status of a store owned by `owner`, or `NotFound`.
pub async fn owned_store_status(db: &PgPool, owner: Uuid, id: Uuid) -> Result<String, AppError> {
    sqlx::query_scalar("SELECT status FROM stores WHERE id = $1 AND owner_id = $2")
        .bind(id)
        .bind(owner)
        .fetch_optional(db)
        .await?
        .ok_or(AppError::NotFound("store"))
}

/// Archive an owned store inside `tx` (idempotent). Returns `false` when the
/// caller does not own it. Its campaigns are archived by the caller.
pub async fn archive_store_tx(
    tx: &mut Transaction<'_, Postgres>,
    owner: Uuid,
    id: Uuid,
) -> Result<bool, AppError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "UPDATE stores SET status = 'archived' WHERE id = $1 AND owner_id = $2 RETURNING id",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(found.is_some())
}

// ------------------------------------------------------------- products --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ProductRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub store_name: String,
    pub store_logo_key: Option<String>,
    pub store_owner_id: Uuid,
    pub title: String,
    pub description: String,
    pub price_minor: i64,
    pub currency: String,
    pub image_keys: Vec<String>,
    /// Originals in `image_keys` whose variants exist.
    pub variant_ready: Vec<String>,
    pub external_url: String,
    pub stock: Option<i32>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

impl ProductRow {
    pub fn cursor(&self) -> Cursor {
        Cursor {
            created_at: self.created_at,
            id: self.id,
        }
    }
}

/// `$1` = viewer. Append `WHERE` including [`PRODUCT_VISIBLE`].
pub const SELECT_PRODUCT: &str = r#"
    SELECT pr.id, pr.store_id, s.name AS store_name, s.logo_key AS store_logo_key,
           s.owner_id AS store_owner_id, pr.title, pr.description, pr.price_minor,
           pr.currency, pr.image_keys, pr.variant_ready, pr.external_url, pr.stock, pr.active, pr.created_at
      FROM products pr
      JOIN stores s ON s.id = pr.store_id
"#;

pub struct NewProduct<'a> {
    pub title: &'a str,
    pub description: &'a str,
    pub price_minor: i64,
    pub currency: &'a str,
    pub image_keys: &'a [String],
    pub external_url: &'a str,
    pub stock: Option<i32>,
    pub active: bool,
}

pub async fn create_product(
    db: &PgPool,
    owner: Uuid,
    store_id: Uuid,
    p: NewProduct<'_>,
) -> Result<ProductRow, AppError> {
    let mut tx = db.begin().await?;
    // Lock the store row: ownership check + cap check are race-free.
    let status: String =
        sqlx::query_scalar("SELECT status FROM stores WHERE id = $1 AND owner_id = $2 FOR UPDATE")
            .bind(store_id)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(AppError::NotFound("store"))?;
    if status == "archived" {
        return Err(AppError::conflict(
            "archived stores cannot get new products",
        ));
    }
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM products WHERE store_id = $1")
        .bind(store_id)
        .fetch_one(&mut *tx)
        .await?;
    if count >= PRODUCTS_PER_STORE_MAX {
        return Err(AppError::conflict("a store can have at most 500 products"));
    }
    let id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO products (store_id, title, description, price_minor, currency, image_keys,
                                 external_url, stock, active)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING id"#,
    )
    .bind(store_id)
    .bind(p.title)
    .bind(p.description)
    .bind(p.price_minor)
    .bind(p.currency)
    .bind(p.image_keys)
    .bind(p.external_url)
    .bind(p.stock)
    .bind(p.active)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    product_by_id(db, Some(owner), id)
        .await?
        .ok_or(AppError::NotFound("product"))
}

pub async fn product_by_id(
    db: &PgPool,
    viewer: Option<Uuid>,
    id: Uuid,
) -> Result<Option<ProductRow>, AppError> {
    let sql = format!("{SELECT_PRODUCT} WHERE pr.id = $2 AND {PRODUCT_VISIBLE}");
    Ok(sqlx::query_as::<_, ProductRow>(&sql)
        .bind(viewer)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// Products of a store the viewer can see, newest first. The caller checks
/// the store itself is visible first.
pub async fn list_products(
    db: &PgPool,
    viewer: Option<Uuid>,
    store_id: Uuid,
    after: Option<Cursor>,
    limit: i64,
) -> Result<Vec<ProductRow>, AppError> {
    let sql = format!(
        "{SELECT_PRODUCT}
         WHERE pr.store_id = $2 AND {PRODUCT_VISIBLE}
           AND ($3::timestamptz IS NULL OR (pr.created_at, pr.id) < ($3::timestamptz, $4::uuid))
         ORDER BY pr.created_at DESC, pr.id DESC
         LIMIT $5"
    );
    Ok(sqlx::query_as::<_, ProductRow>(&sql)
        .bind(viewer)
        .bind(store_id)
        .bind(after.as_ref().map(|c| c.created_at))
        .bind(after.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

pub struct ProductPatch<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub price_minor: Option<i64>,
    pub currency: Option<&'a str>,
    pub image_keys: Option<&'a [String]>,
    pub external_url: Option<&'a str>,
    pub stock: Option<Option<i32>>,
    pub active: Option<bool>,
}

/// Update a product in a store owned by `owner`; `NotFound` otherwise.
pub async fn update_product(
    db: &PgPool,
    owner: Uuid,
    id: Uuid,
    p: ProductPatch<'_>,
) -> Result<ProductRow, AppError> {
    let updated: Option<Uuid> = sqlx::query_scalar(
        r#"
        UPDATE products pr SET
            title        = COALESCE($3, pr.title),
            description  = COALESCE($4, pr.description),
            price_minor  = COALESCE($5, pr.price_minor),
            currency     = COALESCE($6, pr.currency),
            image_keys   = COALESCE($7, pr.image_keys),
            external_url = COALESCE($8, pr.external_url),
            stock        = CASE WHEN $9 THEN $10 ELSE pr.stock END,
            active       = COALESCE($11, pr.active)
          FROM stores s
         WHERE pr.id = $1 AND s.id = pr.store_id AND s.owner_id = $2
        RETURNING pr.id
        "#,
    )
    .bind(id)
    .bind(owner)
    .bind(p.title)
    .bind(p.description)
    .bind(p.price_minor)
    .bind(p.currency)
    .bind(p.image_keys)
    .bind(p.external_url)
    .bind(p.stock.is_some())
    .bind(p.stock.flatten())
    .bind(p.active)
    .fetch_optional(db)
    .await?;
    updated.ok_or(AppError::NotFound("product"))?;
    product_by_id(db, Some(owner), id)
        .await?
        .ok_or(AppError::NotFound("product"))
}

/// Delete a product in a store owned by `owner`. Tags cascade; creatives keep
/// running without a product link.
pub async fn delete_product(db: &PgPool, owner: Uuid, id: Uuid) -> Result<bool, AppError> {
    let affected = sqlx::query(
        "DELETE FROM products pr USING stores s
          WHERE pr.id = $1 AND s.id = pr.store_id AND s.owner_id = $2",
    )
    .bind(id)
    .bind(owner)
    .execute(db)
    .await?
    .rows_affected();
    Ok(affected > 0)
}

/// Record which originals of a product have variants, keeping only keys the
/// product still uses.
pub async fn set_variant_ready(db: &PgPool, id: Uuid, ready: &[String]) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE products
            SET variant_ready = ARRAY(SELECT k FROM unnest($2::text[]) k WHERE k = ANY(image_keys))
          WHERE id = $1",
    )
    .bind(id)
    .bind(ready)
    .execute(db)
    .await?;
    Ok(())
}
