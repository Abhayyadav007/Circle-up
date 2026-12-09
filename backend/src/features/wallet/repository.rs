//! All SQL for the wallet slice: the ledger, idempotency rows, intents,
//! links, superlikes and payouts.
//!
//! **Money moves only through [`post_transfer`]**: it locks every involved
//! account (ordered by id, so concurrent movements cannot deadlock), refuses
//! to take any non-clearing balance below zero, and writes the transaction,
//! its entries and the new cached balances in the caller's DB transaction.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

use super::dto::{ContentEarnings, LedgerEntryDto, LinkedWalletDto, PayoutDto, SuperlikeSummary};
use super::model::CURRENCY;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccountKind {
    UserWallet,
    CreatorEarnings,
    PlatformFee,
    ExternalClearing,
    PayoutClearing,
}

impl AccountKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AccountKind::UserWallet => "user_wallet",
            AccountKind::CreatorEarnings => "creator_earnings",
            AccountKind::PlatformFee => "platform_fee",
            AccountKind::ExternalClearing => "external_clearing",
            AccountKind::PayoutClearing => "payout_clearing",
        }
    }
}

/// Postgres SQLSTATE of a database error, if any.
pub fn sqlstate(err: &sqlx::Error) -> Option<String> {
    err.as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned())
}

pub fn is_unique_violation(err: &sqlx::Error) -> bool {
    sqlstate(err).as_deref() == Some("23505")
}

// ----------------------------------------------------------------- ledger --

/// The caller's account of `kind`, created on first use.
pub async fn user_account(
    conn: &mut PgConnection,
    owner: Uuid,
    kind: AccountKind,
) -> Result<Uuid, AppError> {
    sqlx::query(
        "INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES ($1, $2, $3)
         ON CONFLICT (owner_id, kind, currency) WHERE owner_id IS NOT NULL DO NOTHING",
    )
    .bind(owner)
    .bind(kind.as_str())
    .bind(CURRENCY)
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar(
        "SELECT id FROM ledger_accounts WHERE owner_id = $1 AND kind = $2 AND currency = $3",
    )
    .bind(owner)
    .bind(kind.as_str())
    .bind(CURRENCY)
    .fetch_one(&mut *conn)
    .await?)
}

pub async fn system_account(conn: &mut PgConnection, kind: AccountKind) -> Result<Uuid, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM ledger_accounts WHERE owner_id IS NULL AND kind = $1 AND currency = $2",
    )
    .bind(kind.as_str())
    .bind(CURRENCY)
    .fetch_one(&mut *conn)
    .await?)
}

/// Balance of a user's account (0 if it was never created).
pub async fn balance(db: &PgPool, owner: Uuid, kind: AccountKind) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT balance_minor FROM ledger_accounts WHERE owner_id = $1 AND kind = $2 AND currency = $3",
    )
    .bind(owner)
    .bind(kind.as_str())
    .bind(CURRENCY)
    .fetch_optional(db)
    .await?
    .unwrap_or(0))
}

/// One side of a movement: `amount` is added to `account` (negative = debit).
#[derive(Debug, Clone, Copy)]
pub struct Leg {
    pub account: Uuid,
    pub amount: i64,
}

/// A committed-on-success movement.
#[derive(Debug)]
pub struct Posted {
    pub transaction_id: Uuid,
    /// New balance per account.
    pub balances: HashMap<Uuid, i64>,
}

/// Move money between accounts atomically (see the module docs).
pub async fn post_transfer(
    conn: &mut PgConnection,
    kind: &str,
    initiator: Uuid,
    reference_id: Uuid,
    memo: &str,
    legs: &[Leg],
) -> Result<Posted, AppError> {
    let legs: Vec<Leg> = legs.iter().copied().filter(|l| l.amount != 0).collect();
    let total: i128 = legs.iter().map(|l| l.amount as i128).sum();
    if total != 0 || legs.len() < 2 {
        return Err(AppError::Unexpected(anyhow::anyhow!(
            "unbalanced movement: {legs:?}"
        )));
    }
    let mut ids: Vec<Uuid> = legs.iter().map(|l| l.account).collect();
    ids.sort();
    ids.dedup();
    let locked: Vec<(Uuid, String, i64)> = sqlx::query_as(
        "SELECT id, kind, balance_minor FROM ledger_accounts WHERE id = ANY($1) ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    if locked.len() != ids.len() {
        return Err(AppError::Unexpected(anyhow::anyhow!(
            "unknown ledger account"
        )));
    }
    for (id, acct_kind, bal) in &locked {
        let delta: i64 = legs
            .iter()
            .filter(|l| l.account == *id)
            .map(|l| l.amount)
            .sum();
        let after = bal.checked_add(delta).ok_or(AppError::InsufficientFunds)?;
        if after < 0 && acct_kind != AccountKind::ExternalClearing.as_str() {
            return Err(AppError::InsufficientFunds);
        }
    }

    let transaction_id: Uuid = sqlx::query_scalar(
        "INSERT INTO ledger_transactions (kind, initiator_id, reference_id, memo)
         VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(kind)
    .bind(initiator)
    .bind(reference_id)
    .bind(memo)
    .fetch_one(&mut *conn)
    .await?;

    let mut balances = HashMap::new();
    for leg in &legs {
        let after: i64 = sqlx::query_scalar(
            "UPDATE ledger_accounts SET balance_minor = balance_minor + $2 WHERE id = $1
             RETURNING balance_minor",
        )
        .bind(leg.account)
        .bind(leg.amount)
        .fetch_one(&mut *conn)
        .await
        .map_err(|e| match sqlstate(&e).as_deref() {
            Some("23514") => AppError::InsufficientFunds,
            _ => AppError::Database(e),
        })?;
        sqlx::query(
            "INSERT INTO ledger_entries (transaction_id, account_id, amount_minor, balance_after)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(transaction_id)
        .bind(leg.account)
        .bind(leg.amount)
        .bind(after)
        .execute(&mut *conn)
        .await?;
        balances.insert(leg.account, after);
    }
    Ok(Posted {
        transaction_id,
        balances,
    })
}

#[derive(sqlx::FromRow)]
struct EntryRow {
    id: Uuid,
    kind: String,
    amount_minor: i64,
    balance_after: i64,
    currency: String,
    reference_id: Option<Uuid>,
    memo: String,
    created_at: DateTime<Utc>,
}

/// Newest-first entries of a user's account of `kind`; `limit + 1` rows.
pub async fn entries(
    db: &PgPool,
    owner: Uuid,
    kind: AccountKind,
    cursor: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<LedgerEntryDto>, AppError> {
    let rows: Vec<EntryRow> = sqlx::query_as(
        "SELECT e.id, t.kind, e.amount_minor, e.balance_after, a.currency, t.reference_id, t.memo, e.created_at
         FROM ledger_accounts a
         JOIN ledger_entries e ON e.account_id = a.id
         JOIN ledger_transactions t ON t.id = e.transaction_id
         WHERE a.owner_id = $1 AND a.kind = $2
           AND ($3::timestamptz IS NULL OR (e.created_at, e.id) < ($3, $4))
         ORDER BY e.created_at DESC, e.id DESC
         LIMIT $5",
    )
    .bind(owner)
    .bind(kind.as_str())
    .bind(cursor.map(|c| c.created_at))
    .bind(cursor.map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| LedgerEntryDto {
            id: r.id,
            kind: r.kind,
            amount_minor: r.amount_minor,
            balance_after_minor: r.balance_after,
            currency: r.currency.trim().to_string(),
            reference_id: r.reference_id,
            memo: r.memo,
            created_at: r.created_at,
        })
        .collect())
}

// ------------------------------------------------------------ idempotency --

/// A previously completed response for the same key.
pub struct Replay {
    pub status: u16,
    pub body: Value,
}

/// Claim `key` in the caller's DB transaction. `Some` = already completed
/// (replay it); an in-flight duplicate blocks here until the first finishes.
pub async fn claim_key(
    conn: &mut PgConnection,
    user: Uuid,
    scope: &str,
    key: &str,
    request_hash: &str,
) -> Result<Option<Replay>, AppError> {
    let inserted = sqlx::query(
        "INSERT INTO idempotency_keys (user_id, scope, key, request_hash) VALUES ($1, $2, $3, $4)
         ON CONFLICT DO NOTHING",
    )
    .bind(user)
    .bind(scope)
    .bind(key)
    .bind(request_hash)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    if inserted == 1 {
        return Ok(None);
    }
    let (hash, status, body): (String, Option<i32>, Option<Value>) = sqlx::query_as(
        "SELECT request_hash, status_code, response FROM idempotency_keys
         WHERE user_id = $1 AND scope = $2 AND key = $3",
    )
    .bind(user)
    .bind(scope)
    .bind(key)
    .fetch_one(&mut *conn)
    .await?;
    if hash != request_hash {
        return Err(AppError::conflict(
            "Idempotency-Key was already used for a different request",
        ));
    }
    match (status, body) {
        (Some(status), Some(body)) => Ok(Some(Replay {
            status: status as u16,
            body,
        })),
        _ => Err(AppError::conflict(
            "request with this Idempotency-Key is in progress",
        )),
    }
}

pub async fn complete_key(
    conn: &mut PgConnection,
    user: Uuid,
    scope: &str,
    key: &str,
    status: u16,
    body: &Value,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE idempotency_keys SET status_code = $4, response = $5
         WHERE user_id = $1 AND scope = $2 AND key = $3",
    )
    .bind(user)
    .bind(scope)
    .bind(key)
    .bind(status as i32)
    .bind(body)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------- top-ups --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct TopupRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub method: String,
    pub amount_minor: i64,
    pub currency: String,
    pub status: String,
    pub reference: String,
    pub crypto_amount_base_units: Option<String>,
    pub crypto_to: Option<String>,
    pub expires_at: DateTime<Utc>,
    pub confirmed_at: Option<DateTime<Utc>>,
}

const TOPUP_COLUMNS: &str = "id, user_id, method, amount_minor, currency, status, reference, \
    crypto_amount_base_units, crypto_to, expires_at, confirmed_at";

pub struct NewTopup<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub method: &'a str,
    pub amount_minor: i64,
    pub reference: &'a str,
    pub crypto_amount_base_units: Option<String>,
    pub crypto_to: Option<&'a str>,
    pub expires_at: DateTime<Utc>,
}

pub async fn insert_topup(conn: &mut PgConnection, t: NewTopup<'_>) -> Result<TopupRow, AppError> {
    Ok(sqlx::query_as(&format!(
        "INSERT INTO topup_intents (id, user_id, method, amount_minor, currency, reference,
                                    crypto_amount_base_units, crypto_to, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING {TOPUP_COLUMNS}"
    ))
    .bind(t.id)
    .bind(t.user_id)
    .bind(t.method)
    .bind(t.amount_minor)
    .bind(CURRENCY)
    .bind(t.reference)
    .bind(t.crypto_amount_base_units)
    .bind(t.crypto_to)
    .bind(t.expires_at)
    .fetch_one(&mut *conn)
    .await?)
}

/// The caller's intent (`None` if missing or someone else's).
pub async fn get_topup(db: &PgPool, id: Uuid, owner: Uuid) -> Result<Option<TopupRow>, AppError> {
    Ok(sqlx::query_as(&format!(
        "SELECT {TOPUP_COLUMNS} FROM topup_intents WHERE id = $1 AND user_id = $2"
    ))
    .bind(id)
    .bind(owner)
    .fetch_optional(db)
    .await?)
}

/// Lock an intent by id (optionally only the owner's) or by UPI reference.
pub async fn lock_topup(
    conn: &mut PgConnection,
    id: Option<Uuid>,
    owner: Option<Uuid>,
    reference: Option<&str>,
) -> Result<Option<TopupRow>, AppError> {
    Ok(sqlx::query_as(&format!(
        "SELECT {TOPUP_COLUMNS} FROM topup_intents
         WHERE ($1::uuid IS NULL OR id = $1)
           AND ($2::uuid IS NULL OR user_id = $2)
           AND ($3::text IS NULL OR reference = $3)
         FOR UPDATE"
    ))
    .bind(id)
    .bind(owner)
    .bind(reference)
    .fetch_optional(&mut *conn)
    .await?)
}

pub async fn mark_topup_confirmed(
    conn: &mut PgConnection,
    id: Uuid,
    ledger_tx: Uuid,
    tx_hash: Option<&str>,
) -> Result<TopupRow, AppError> {
    sqlx::query_as(&format!(
        "UPDATE topup_intents SET status = 'confirmed', confirmed_at = now(),
                ledger_tx_id = $2, chain_tx_hash = $3
         WHERE id = $1 RETURNING {TOPUP_COLUMNS}"
    ))
    .bind(id)
    .bind(ledger_tx)
    .bind(tx_hash)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            AppError::conflict("this transaction already paid another top-up")
        } else {
            AppError::Database(e)
        }
    })
}

pub async fn mark_topup_failed(conn: &mut PgConnection, id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE topup_intents SET status = 'failed' WHERE id = $1 AND status = 'pending'")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Is `hash` already recorded on any intent of this method?
pub async fn tx_hash_used(
    conn: &mut PgConnection,
    method: &str,
    hash: &str,
) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM topup_intents WHERE method = $1 AND chain_tx_hash = $2)",
    )
    .bind(method)
    .bind(hash)
    .fetch_one(&mut *conn)
    .await?)
}

// ------------------------------------------------------------------ links --

/// Unused, unexpired nonces a user holds (bounded to stop nonce spam).
pub async fn active_nonce_count(db: &PgPool, user: Uuid) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM wallet_link_nonces
         WHERE user_id = $1 AND used_at IS NULL AND expires_at > now()",
    )
    .bind(user)
    .fetch_one(db)
    .await?)
}

pub async fn insert_nonce(
    db: &PgPool,
    user: Uuid,
    chain: &str,
    address: &str,
    nonce: &str,
    expires_at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO wallet_link_nonces (user_id, chain, address, nonce, expires_at)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(user)
    .bind(chain)
    .bind(address)
    .bind(nonce)
    .bind(expires_at)
    .execute(db)
    .await?;
    Ok(())
}

/// The newest usable nonces for (user, chain, address), locked.
pub async fn lock_nonces(
    conn: &mut PgConnection,
    user: Uuid,
    chain: &str,
    address: &str,
) -> Result<Vec<(Uuid, String)>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, nonce FROM wallet_link_nonces
         WHERE user_id = $1 AND chain = $2 AND address = $3
           AND used_at IS NULL AND expires_at > now()
         ORDER BY created_at DESC LIMIT 5
         FOR UPDATE",
    )
    .bind(user)
    .bind(chain)
    .bind(address)
    .fetch_all(&mut *conn)
    .await?)
}

pub async fn use_nonce(conn: &mut PgConnection, id: Uuid) -> Result<(), AppError> {
    sqlx::query("UPDATE wallet_link_nonces SET used_at = now() WHERE id = $1")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

pub async fn count_links(conn: &mut PgConnection, user: Uuid) -> Result<i64, AppError> {
    Ok(
        sqlx::query_scalar("SELECT count(*) FROM linked_wallets WHERE user_id = $1")
            .bind(user)
            .fetch_one(&mut *conn)
            .await?,
    )
}

pub async fn insert_link(
    conn: &mut PgConnection,
    user: Uuid,
    chain: &str,
    address: &str,
) -> Result<LinkedWalletDto, AppError> {
    sqlx::query_as(
        "INSERT INTO linked_wallets (user_id, chain, address) VALUES ($1, $2, $3)
         RETURNING id, chain, address, created_at",
    )
    .bind(user)
    .bind(chain)
    .bind(address)
    .fetch_one(&mut *conn)
    .await
    .map_err(|e| {
        if is_unique_violation(&e) {
            AppError::conflict("this address is already linked")
        } else {
            AppError::Database(e)
        }
    })
}

pub async fn list_links(db: &PgPool, user: Uuid) -> Result<Vec<LinkedWalletDto>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, chain, address, created_at FROM linked_wallets
         WHERE user_id = $1 ORDER BY created_at DESC, id DESC",
    )
    .bind(user)
    .fetch_all(db)
    .await?)
}

/// Linked addresses of a user on one chain.
pub async fn linked_addresses(
    conn: &mut PgConnection,
    user: Uuid,
    chain: &str,
) -> Result<Vec<String>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT address FROM linked_wallets WHERE user_id = $1 AND chain = $2")
            .bind(user)
            .bind(chain)
            .fetch_all(&mut *conn)
            .await?,
    )
}

pub async fn delete_link(db: &PgPool, id: Uuid, user: Uuid) -> Result<bool, AppError> {
    Ok(
        sqlx::query("DELETE FROM linked_wallets WHERE id = $1 AND user_id = $2")
            .bind(id)
            .bind(user)
            .execute(db)
            .await?
            .rows_affected()
            == 1,
    )
}

// ------------------------------------------------------------- superlikes --

/// Post author, if the post exists.
pub async fn post_author(conn: &mut PgConnection, id: Uuid) -> Result<Option<Uuid>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT author_id FROM posts WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

/// `(author, visibility, status)` of a video, if it exists.
pub async fn video_access(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<Option<(Uuid, String, String)>, AppError> {
    Ok(
        sqlx::query_as("SELECT author_id, visibility, status FROM videos WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?,
    )
}

pub struct NewSuperlike<'a> {
    pub id: Uuid,
    pub sender: Uuid,
    pub creator: Uuid,
    pub content_type: &'a str,
    pub content_id: Uuid,
    pub tier: i64,
    pub amount_minor: i64,
    pub fee_minor: i64,
    pub ledger_tx: Uuid,
}

pub async fn insert_superlike(
    conn: &mut PgConnection,
    s: NewSuperlike<'_>,
) -> Result<DateTime<Utc>, AppError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO superlikes (id, sender_id, creator_id, content_type, content_id, tier,
                                 amount_minor, fee_minor, ledger_tx_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9) RETURNING created_at",
    )
    .bind(s.id)
    .bind(s.sender)
    .bind(s.creator)
    .bind(s.content_type)
    .bind(s.content_id)
    .bind(s.tier as i16)
    .bind(s.amount_minor)
    .bind(s.fee_minor)
    .bind(s.ledger_tx)
    .fetch_one(&mut *conn)
    .await?)
}

pub async fn superlike_summary(
    db: &PgPool,
    content_type: &str,
    content_id: Uuid,
    viewer: Option<Uuid>,
) -> Result<SuperlikeSummary, AppError> {
    Ok(sqlx::query_as(
        "SELECT count(*) AS count,
                COALESCE(SUM(tier), 0)::bigint AS total_units,
                count(*) FILTER (WHERE sender_id = $3) AS viewer_count
         FROM superlikes WHERE content_type = $1 AND content_id = $2",
    )
    .bind(content_type)
    .bind(content_id)
    .bind(viewer)
    .fetch_one(db)
    .await?)
}

// --------------------------------------------------------------- earnings --

/// `(lifetime earned, superlike count)` of a creator.
pub async fn creator_totals(db: &PgPool, creator: Uuid) -> Result<(i64, i64), AppError> {
    Ok(sqlx::query_as(
        "SELECT COALESCE(SUM(amount_minor - fee_minor), 0)::bigint, count(*)
         FROM superlikes WHERE creator_id = $1",
    )
    .bind(creator)
    .fetch_one(db)
    .await?)
}

pub async fn pending_payouts(db: &PgPool, user: Uuid) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_minor), 0)::bigint FROM payout_requests
         WHERE user_id = $1 AND status = 'pending'",
    )
    .bind(user)
    .fetch_one(db)
    .await?)
}

/// Per-content earnings, most recently superliked first; `limit + 1` rows.
/// Cursor = (last superlike time, content id).
pub async fn content_earnings(
    db: &PgPool,
    creator: Uuid,
    cursor: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<ContentEarnings>, AppError> {
    Ok(sqlx::query_as(
        "SELECT s.content_type, s.content_id,
                CASE s.content_type
                    WHEN 'post' THEN (SELECT p.caption FROM posts p WHERE p.id = s.content_id)
                    ELSE (SELECT v.title FROM videos v WHERE v.id = s.content_id)
                END AS title,
                count(*) AS superlike_count,
                SUM(s.amount_minor - s.fee_minor)::bigint AS earned_minor,
                MAX(s.created_at) AS last_superlike_at
         FROM superlikes s
         WHERE s.creator_id = $1
         GROUP BY s.content_type, s.content_id
         HAVING ($2::timestamptz IS NULL OR (MAX(s.created_at), s.content_id) < ($2, $3))
         ORDER BY last_superlike_at DESC, s.content_id DESC
         LIMIT $4",
    )
    .bind(creator)
    .bind(cursor.map(|c| c.created_at))
    .bind(cursor.map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?)
}

// ---------------------------------------------------------------- payouts --

pub struct NewPayout<'a> {
    pub id: Uuid,
    pub user: Uuid,
    pub amount_minor: i64,
    pub method: &'a str,
    pub destination: &'a str,
    pub ledger_tx: Uuid,
}

pub async fn insert_payout(
    conn: &mut PgConnection,
    p: NewPayout<'_>,
) -> Result<PayoutDto, AppError> {
    Ok(sqlx::query_as(
        "INSERT INTO payout_requests (id, user_id, amount_minor, currency, method, destination, ledger_tx_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7)
         RETURNING id, amount_minor, trim(currency) AS currency, method, destination, status, created_at",
    )
    .bind(p.id)
    .bind(p.user)
    .bind(p.amount_minor)
    .bind(CURRENCY)
    .bind(p.method)
    .bind(p.destination)
    .bind(p.ledger_tx)
    .fetch_one(&mut *conn)
    .await?)
}

pub async fn list_payouts(
    db: &PgPool,
    user: Uuid,
    cursor: Option<&Cursor>,
    limit: i64,
) -> Result<Vec<PayoutDto>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, amount_minor, trim(currency) AS currency, method, destination, status, created_at
         FROM payout_requests
         WHERE user_id = $1 AND ($2::timestamptz IS NULL OR (created_at, id) < ($2, $3))
         ORDER BY created_at DESC, id DESC
         LIMIT $4",
    )
    .bind(user)
    .bind(cursor.map(|c| c.created_at))
    .bind(cursor.map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?)
}
