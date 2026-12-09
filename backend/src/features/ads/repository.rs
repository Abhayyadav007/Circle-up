//! DB access for `ads`: test-credit accounts, campaigns (with escrow and
//! one-time refunds) and creatives. Serving/events live in `serving.rs`.
//!
//! Money invariant: a campaign's `total_budget` is debited from the owner's
//! balance when it is created; on archive the unspent remainder
//! (`total_budget - spent_total`) is credited back exactly once (`refunded`).
//! Every movement is mirrored in `ad_credit_entries`.

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;
use crate::features::videos::repository::{visible_to, Scope};

use super::policy::{CleanCampaign, CreativeInput, CREATIVES_MAX};

type Tx<'a> = Transaction<'a, Postgres>;

// -------------------------------------------------------------- credits --

pub async fn credits(pool: &PgPool, user: Uuid) -> Result<(i64, i64), AppError> {
    let row: Option<(i64, i64)> =
        sqlx::query_as("SELECT balance, granted_total FROM ad_credit_accounts WHERE user_id = $1")
            .bind(user)
            .fetch_optional(pool)
            .await?;
    Ok(row.unwrap_or((0, 0)))
}

async fn ensure_account(tx: &mut Tx<'_>, user: Uuid) -> Result<(), AppError> {
    sqlx::query("INSERT INTO ad_credit_accounts (user_id) VALUES ($1) ON CONFLICT DO NOTHING")
        .bind(user)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Free test credits, capped per user over their lifetime.
pub async fn grant(
    pool: &PgPool,
    user: Uuid,
    amount: i64,
    lifetime_max: i64,
) -> Result<(i64, i64), AppError> {
    let mut tx = pool.begin().await?;
    ensure_account(&mut tx, user).await?;
    let row: Option<(i64, i64)> = sqlx::query_as(
        r#"UPDATE ad_credit_accounts
              SET balance = balance + $2, granted_total = granted_total + $2, updated_at = now()
            WHERE user_id = $1 AND granted_total + $2 <= $3
        RETURNING balance, granted_total"#,
    )
    .bind(user)
    .bind(amount)
    .bind(lifetime_max)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(row) = row else {
        return Err(AppError::Conflict(
            "lifetime test-credit grant limit reached".into(),
        ));
    };
    entry(&mut tx, user, amount, "grant", None).await?;
    tx.commit().await?;
    Ok(row)
}

async fn entry(
    tx: &mut Tx<'_>,
    user: Uuid,
    amount: i64,
    reason: &str,
    campaign: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO ad_credit_entries (user_id, amount, reason, campaign_id) VALUES ($1, $2, $3, $4)",
    )
    .bind(user)
    .bind(amount)
    .bind(reason)
    .bind(campaign)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

// ------------------------------------------------------------ campaigns --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CampaignRow {
    pub id: Uuid,
    pub store_id: Uuid,
    pub store_name: String,
    pub owner_id: Uuid,
    pub name: String,
    pub objective: String,
    pub daily_budget: i64,
    pub total_budget: i64,
    pub spent_total: i64,
    pub spent_today: i64,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub status: String,
    pub placements: Vec<String>,
    pub keywords: Vec<String>,
    pub active_creatives: i64,
    pub created_at: DateTime<Utc>,
}

impl CampaignRow {
    pub fn cursor(&self) -> Cursor {
        Cursor {
            created_at: self.created_at,
            id: self.id,
        }
    }
}

/// `c` = campaigns. "Today" is the UTC day.
const SELECT_CAMPAIGN: &str = r#"
    SELECT c.id, c.store_id, s.name AS store_name, c.owner_id, c.name, c.objective,
           c.daily_budget, c.total_budget, c.spent_total,
           COALESCE(d.spend, 0) AS spent_today,
           c.starts_at, c.ends_at, c.status, c.placements, c.keywords,
           (SELECT count(*) FROM creatives cr WHERE cr.campaign_id = c.id AND cr.active) AS active_creatives,
           c.created_at
      FROM campaigns c
      JOIN stores s ON s.id = c.store_id
      LEFT JOIN campaign_daily_stats d
             ON d.campaign_id = c.id AND d.day = (now() AT TIME ZONE 'UTC')::date
"#;

/// Rejects content the owner does not own or that is not publicly listed,
/// and products outside the campaign's store. Returns nothing on success.
async fn check_creative(
    tx: &mut Tx<'_>,
    owner: Uuid,
    store: Uuid,
    c: &CreativeInput,
) -> Result<(), AppError> {
    let ok = match (c.video_id, c.post_id) {
        (Some(v), _) => sqlx::query_scalar::<_, i32>(&format!(
            "SELECT 1 FROM videos v WHERE v.id = $1 AND v.author_id = $2 AND {}",
            visible_to("v", "$2", Scope::Listed)
        ))
        .bind(v)
        .bind(owner)
        .fetch_optional(&mut **tx)
        .await?
        .is_some(),
        (None, Some(p)) => {
            sqlx::query_scalar::<_, i32>("SELECT 1 FROM posts WHERE id = $1 AND author_id = $2")
                .bind(p)
                .bind(owner)
                .fetch_optional(&mut **tx)
                .await?
                .is_some()
        }
        (None, None) => false,
    };
    if !ok {
        return Err(AppError::bad_request(
            "a creative must promote your own public video, reel or post",
        ));
    }
    if let Some(product) = c.product_id {
        let found: Option<i32> =
            sqlx::query_scalar("SELECT 1 FROM products WHERE id = $1 AND store_id = $2")
                .bind(product)
                .bind(store)
                .fetch_optional(&mut **tx)
                .await?;
        if found.is_none() {
            return Err(AppError::bad_request(
                "product_id must be a product of the campaign's store",
            ));
        }
    }
    Ok(())
}

async fn insert_creative(
    tx: &mut Tx<'_>,
    campaign: Uuid,
    c: &CreativeInput,
) -> Result<Uuid, AppError> {
    Ok(sqlx::query_scalar(
        r#"INSERT INTO creatives (campaign_id, video_id, post_id, headline, cta, product_id)
           VALUES ($1, $2, $3, $4, $5, $6) RETURNING id"#,
    )
    .bind(campaign)
    .bind(c.video_id)
    .bind(c.post_id)
    .bind(&c.headline)
    .bind(&c.cta)
    .bind(c.product_id)
    .fetch_one(&mut **tx)
    .await?)
}

/// Creates the campaign and its creatives and escrows `total_budget`, all or
/// nothing. The balance check is a guarded `UPDATE`, so concurrent creates
/// cannot overdraw.
pub async fn create_campaign(
    pool: &PgPool,
    owner: Uuid,
    store: Uuid,
    c: &CleanCampaign,
    creatives: &[CreativeInput],
) -> Result<Uuid, AppError> {
    let mut tx = pool.begin().await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM stores WHERE id = $1 AND owner_id = $2 FOR SHARE")
            .bind(store)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?;
    if status.as_deref().is_none_or(|s| s == "archived") {
        return Err(AppError::NotFound("store"));
    }
    for cr in creatives {
        check_creative(&mut tx, owner, store, cr).await?;
    }
    ensure_account(&mut tx, owner).await?;
    let debited: Option<i64> = sqlx::query_scalar(
        r#"UPDATE ad_credit_accounts SET balance = balance - $2, updated_at = now()
            WHERE user_id = $1 AND balance >= $2 RETURNING balance"#,
    )
    .bind(owner)
    .bind(c.total_budget)
    .fetch_optional(&mut *tx)
    .await?;
    if debited.is_none() {
        return Err(AppError::Conflict(
            "not enough test credits for total_budget".into(),
        ));
    }
    let id: Uuid = sqlx::query_scalar(
        r#"INSERT INTO campaigns (store_id, owner_id, name, objective, daily_budget, total_budget,
                                  starts_at, ends_at, placements, keywords)
           VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id"#,
    )
    .bind(store)
    .bind(owner)
    .bind(&c.name)
    .bind(c.objective.as_str())
    .bind(c.daily_budget)
    .bind(c.total_budget)
    .bind(c.starts_at)
    .bind(c.ends_at)
    .bind(&c.placements)
    .bind(&c.keywords)
    .fetch_one(&mut *tx)
    .await?;
    for cr in creatives {
        insert_creative(&mut tx, id, cr).await?;
    }
    entry(&mut tx, owner, -c.total_budget, "escrow", Some(id)).await?;
    tx.commit().await?;
    Ok(id)
}

pub async fn campaign_by_id(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
) -> Result<Option<CampaignRow>, AppError> {
    Ok(sqlx::query_as::<_, CampaignRow>(&format!(
        "{SELECT_CAMPAIGN} WHERE c.id = $1 AND c.owner_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?)
}

pub async fn list_campaigns(
    pool: &PgPool,
    owner: Uuid,
    cursor: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<CampaignRow>, AppError> {
    Ok(sqlx::query_as::<_, CampaignRow>(&format!(
        r#"{SELECT_CAMPAIGN}
            WHERE c.owner_id = $1
              AND ($2::timestamptz IS NULL OR (c.created_at, c.id) < ($2, $3))
            ORDER BY c.created_at DESC, c.id DESC
            LIMIT $4"#
    ))
    .bind(owner)
    .bind(cursor.map(|c| c.created_at))
    .bind(cursor.map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(pool)
    .await?)
}

pub struct CampaignPatch<'a> {
    pub name: Option<&'a str>,
    pub status: Option<&'a str>,
    pub daily_budget: Option<i64>,
    pub ends_at: Option<DateTime<Utc>>,
}

pub async fn update_campaign(
    pool: &PgPool,
    owner: Uuid,
    id: Uuid,
    p: CampaignPatch<'_>,
    now: DateTime<Utc>,
) -> Result<(), AppError> {
    let mut tx = pool.begin().await?;
    let row: Option<(String, i64, DateTime<Utc>)> = sqlx::query_as(
        "SELECT status, total_budget, starts_at FROM campaigns WHERE id = $1 AND owner_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((status, total, starts_at)) = row else {
        return Err(AppError::NotFound("campaign"));
    };
    if status == "archived" {
        return Err(AppError::Conflict(
            "archived campaigns cannot change".into(),
        ));
    }
    if p.daily_budget.is_some_and(|d| d > total) {
        return Err(AppError::bad_request(
            "daily_budget cannot exceed total_budget",
        ));
    }
    if p.ends_at.is_some_and(|e| e <= starts_at.max(now)) {
        return Err(AppError::bad_request(
            "ends_at must be after starts_at and in the future",
        ));
    }
    sqlx::query(
        r#"UPDATE campaigns
              SET name = COALESCE($2, name),
                  status = COALESCE($3, status),
                  daily_budget = COALESCE($4, daily_budget),
                  ends_at = COALESCE($5, ends_at)
            WHERE id = $1"#,
    )
    .bind(id)
    .bind(p.name)
    .bind(p.status)
    .bind(p.daily_budget)
    .bind(p.ends_at)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Archives matching, not-yet-refunded campaigns of `owner` and credits back
/// their unspent escrow in one statement. Row locks taken by the `UPDATE`
/// serialize this against concurrent charges (which skip archived rows).
async fn archive_and_refund(
    tx: &mut Tx<'_>,
    owner: Uuid,
    campaign: Option<Uuid>,
    store: Option<Uuid>,
) -> Result<(), AppError> {
    sqlx::query(
        r#"WITH a AS (
               UPDATE campaigns SET status = 'archived', refunded = true
                WHERE owner_id = $1 AND NOT refunded
                  AND ($2::uuid IS NULL OR id = $2)
                  AND ($3::uuid IS NULL OR store_id = $3)
            RETURNING id, total_budget - spent_total AS refund
           ), e AS (
               INSERT INTO ad_credit_entries (user_id, amount, reason, campaign_id)
               SELECT $1, refund, 'refund', id FROM a WHERE refund > 0
           )
           UPDATE ad_credit_accounts
              SET balance = balance + (SELECT COALESCE(sum(refund), 0) FROM a), updated_at = now()
            WHERE user_id = $1 AND EXISTS (SELECT 1 FROM a)"#,
    )
    .bind(owner)
    .bind(campaign)
    .bind(store)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Idempotent: archiving twice refunds once. `false` if not the owner's.
pub async fn archive_campaign(pool: &PgPool, owner: Uuid, id: Uuid) -> Result<bool, AppError> {
    let mut tx = pool.begin().await?;
    let found: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM campaigns WHERE id = $1 AND owner_id = $2")
            .bind(id)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?;
    if found.is_none() {
        return Ok(false);
    }
    archive_and_refund(&mut tx, owner, Some(id), None).await?;
    tx.commit().await?;
    Ok(true)
}

/// Store-archive hook: archive and refund every campaign of the store.
pub async fn archive_store_campaigns_tx(
    tx: &mut Tx<'_>,
    owner: Uuid,
    store: Uuid,
) -> Result<(), AppError> {
    archive_and_refund(tx, owner, None, Some(store)).await
}

// ------------------------------------------------------------ creatives --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CreativeRow {
    pub id: Uuid,
    pub campaign_id: Uuid,
    pub video_id: Option<Uuid>,
    pub post_id: Option<Uuid>,
    pub video_kind: Option<String>,
    pub headline: String,
    pub cta: String,
    pub product_id: Option<Uuid>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

const SELECT_CREATIVE: &str = r#"
    SELECT cr.id, cr.campaign_id, cr.video_id, cr.post_id, v.kind AS video_kind,
           cr.headline, cr.cta, cr.product_id, cr.active, cr.created_at
      FROM creatives cr
      LEFT JOIN videos v ON v.id = cr.video_id
"#;

/// Creatives of many campaigns in one query (no N+1 on lists).
pub async fn creatives_of(pool: &PgPool, campaigns: &[Uuid]) -> Result<Vec<CreativeRow>, AppError> {
    Ok(sqlx::query_as::<_, CreativeRow>(&format!(
        "{SELECT_CREATIVE} WHERE cr.campaign_id = ANY($1) ORDER BY cr.created_at, cr.id"
    ))
    .bind(campaigns)
    .fetch_all(pool)
    .await?)
}

pub async fn add_creative(
    pool: &PgPool,
    owner: Uuid,
    campaign: Uuid,
    c: &CreativeInput,
) -> Result<CreativeRow, AppError> {
    let mut tx = pool.begin().await?;
    let row: Option<(String, Uuid)> = sqlx::query_as(
        "SELECT status, store_id FROM campaigns WHERE id = $1 AND owner_id = $2 FOR UPDATE",
    )
    .bind(campaign)
    .bind(owner)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((status, store)) = row else {
        return Err(AppError::NotFound("campaign"));
    };
    if status == "archived" {
        return Err(AppError::Conflict(
            "archived campaigns cannot change".into(),
        ));
    }
    let active: i64 =
        sqlx::query_scalar("SELECT count(*) FROM creatives WHERE campaign_id = $1 AND active")
            .bind(campaign)
            .fetch_one(&mut *tx)
            .await?;
    if active >= CREATIVES_MAX as i64 {
        return Err(AppError::Conflict(format!(
            "a campaign has at most {CREATIVES_MAX} active creatives"
        )));
    }
    check_creative(&mut tx, owner, store, c).await?;
    let id = insert_creative(&mut tx, campaign, c).await?;
    let row = sqlx::query_as::<_, CreativeRow>(&format!("{SELECT_CREATIVE} WHERE cr.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(row)
}

/// Soft delete (serves/events keep pointing at it). `false` if not found.
pub async fn deactivate_creative(pool: &PgPool, owner: Uuid, id: Uuid) -> Result<bool, AppError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        r#"UPDATE creatives cr SET active = false
             FROM campaigns c
            WHERE cr.id = $1 AND c.id = cr.campaign_id AND c.owner_id = $2
        RETURNING cr.id"#,
    )
    .bind(id)
    .bind(owner)
    .fetch_optional(pool)
    .await?;
    Ok(found.is_some())
}

// ---------------------------------------------------------------- stats --

/// One row per UTC day for the last `days` days (zeros included), oldest
/// first. `None` if the campaign is not `owner`'s.
pub async fn daily_stats(
    pool: &PgPool,
    owner: Uuid,
    campaign: Uuid,
    days: i32,
) -> Result<Option<Vec<super::dto::DayStats>>, AppError> {
    let found: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM campaigns WHERE id = $1 AND owner_id = $2")
            .bind(campaign)
            .bind(owner)
            .fetch_optional(pool)
            .await?;
    if found.is_none() {
        return Ok(None);
    }
    let rows = sqlx::query_as::<_, super::dto::DayStats>(
        r#"SELECT g.day::date AS day,
                  COALESCE(s.impressions, 0) AS impressions,
                  COALESCE(s.clicks, 0) AS clicks,
                  COALESCE(s.spend, 0) AS spend
             FROM generate_series((now() AT TIME ZONE 'UTC')::date - ($2 - 1),
                                  (now() AT TIME ZONE 'UTC')::date,
                                  interval '1 day') AS g(day)
             LEFT JOIN campaign_daily_stats s ON s.campaign_id = $1 AND s.day = g.day::date
            ORDER BY g.day"#,
    )
    .bind(campaign)
    .bind(days)
    .fetch_all(pool)
    .await?;
    Ok(Some(rows))
}
