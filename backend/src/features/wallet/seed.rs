//! Seed data for the wallet slice (TEST MODE ONLY — test credits), used by
//! the `seed` bin and its tests.
//!
//! Every seeded balance is a real ledger movement made through the same
//! repository calls the API uses: a confirmed UPI top-up per user, one linked
//! mock wallet per user (keys from [`super::mock`]), superlikes on other
//! people's content and one pending payout. [`purge`] undoes all of it so
//! the users can be deleted (ledger accounts otherwise protect their owners).

use chrono::{Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::mock::{EvmTestKey, SolanaTestKey};
use super::model::{split_fee, Chain, ContentType, Tier, MIN_PAYOUT_MINOR};
use super::payments::upi_reference;
use super::repository::{self as repo, AccountKind, Leg, NewPayout, NewSuperlike, NewTopup};
use crate::core::error::AppError;

/// Test credits each seeded user tops up (₹500.00).
pub const TOPUP_MINOR: i64 = 50_000;
/// The one seeded payout request (the minimum, ₹100.00).
pub const PAYOUT_MINOR: i64 = MIN_PAYOUT_MINOR;
/// Superlike tiers each user sends, in order.
const TIERS: [i64; 3] = [10, 5, 1];
const PAYOUT_VPA: &str = "seed.creator@upi";

/// A piece of content seeded users may superlike.
#[derive(Debug, Clone, Copy)]
pub struct SeedContent {
    pub content_type: ContentType,
    pub id: Uuid,
    pub creator: Uuid,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SeedSummary {
    pub topups: usize,
    pub links: usize,
    pub superlikes: usize,
    pub payouts: usize,
}

impl std::fmt::Display for SeedSummary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} top-ups, {} linked wallets, {} superlikes, {} pending payouts",
            self.topups, self.links, self.superlikes, self.payouts
        )
    }
}

/// Seed wallets for `users` (deterministic, in one DB transaction). User `i`
/// links EVM key `10 + i` when `i` is even, else Solana key `50 + i`, and
/// superlikes `content[(i + k) % n]` with tiers 10x/5x/1x, skipping their own.
/// The first creator whose earnings reach [`PAYOUT_MINOR`] requests a payout.
pub async fn seed(
    db: &PgPool,
    users: &[Uuid],
    content: &[SeedContent],
) -> Result<SeedSummary, AppError> {
    let mut tx = db.begin().await?;
    let mut summary = SeedSummary::default();
    let external = repo::system_account(&mut tx, AccountKind::ExternalClearing).await?;
    let platform = repo::system_account(&mut tx, AccountKind::PlatformFee).await?;
    let hold = repo::system_account(&mut tx, AccountKind::PayoutClearing).await?;

    for (i, user) in users.iter().enumerate() {
        // Test credits via a confirmed UPI intent.
        let wallet = repo::user_account(&mut tx, *user, AccountKind::UserWallet).await?;
        let intent = Uuid::new_v4();
        let reference = upi_reference(intent);
        repo::insert_topup(
            &mut tx,
            NewTopup {
                id: intent,
                user_id: *user,
                method: "upi",
                amount_minor: TOPUP_MINOR,
                reference: &reference,
                crypto_amount_base_units: None,
                crypto_to: None,
                expires_at: Utc::now() + Duration::minutes(30),
            },
        )
        .await?;
        let posted = repo::post_transfer(
            &mut tx,
            "topup",
            *user,
            intent,
            "top-up via upi (seed)",
            &[
                Leg {
                    account: external,
                    amount: -TOPUP_MINOR,
                },
                Leg {
                    account: wallet,
                    amount: TOPUP_MINOR,
                },
            ],
        )
        .await?;
        repo::mark_topup_confirmed(&mut tx, intent, posted.transaction_id, None).await?;
        summary.topups += 1;

        // One linked mock wallet.
        let seed = (i % 100) as u8;
        let (chain, address) = if i % 2 == 0 {
            (Chain::Evm, EvmTestKey::new(10 + seed).address())
        } else {
            (Chain::Solana, SolanaTestKey::new(50 + seed).address())
        };
        repo::insert_link(&mut tx, *user, chain.as_str(), &address).await?;
        summary.links += 1;

        // Superlikes on other people's content.
        if content.is_empty() {
            continue;
        }
        for (k, units) in TIERS.iter().enumerate() {
            let target = content[(i + k) % content.len()];
            if target.creator == *user {
                continue;
            }
            let amount = Tier::new(*units)?.amount_minor();
            let (fee, share) = split_fee(amount);
            let earnings =
                repo::user_account(&mut tx, target.creator, AccountKind::CreatorEarnings).await?;
            let id = Uuid::new_v4();
            let posted = repo::post_transfer(
                &mut tx,
                "superlike",
                *user,
                id,
                &format!(
                    "superlike {units}x on {} (seed)",
                    target.content_type.as_str()
                ),
                &[
                    Leg {
                        account: wallet,
                        amount: -amount,
                    },
                    Leg {
                        account: earnings,
                        amount: share,
                    },
                    Leg {
                        account: platform,
                        amount: fee,
                    },
                ],
            )
            .await?;
            repo::insert_superlike(
                &mut tx,
                NewSuperlike {
                    id,
                    sender: *user,
                    creator: target.creator,
                    content_type: target.content_type.as_str(),
                    content_id: target.id,
                    tier: *units,
                    amount_minor: amount,
                    fee_minor: fee,
                    ledger_tx: posted.transaction_id,
                },
            )
            .await?;
            summary.superlikes += 1;
        }
    }

    // One pending payout, held in payout clearing.
    let mut creators: Vec<Uuid> = content.iter().map(|c| c.creator).collect();
    creators.dedup();
    for creator in creators {
        let earned: Option<(Uuid, i64)> = sqlx::query_as(
            "SELECT id, balance_minor FROM ledger_accounts WHERE owner_id = $1 AND kind = 'creator_earnings'",
        )
        .bind(creator)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((earnings, balance)) = earned else {
            continue;
        };
        if balance < PAYOUT_MINOR {
            continue;
        }
        let id = Uuid::new_v4();
        let posted = repo::post_transfer(
            &mut tx,
            "payout_request",
            creator,
            id,
            "payout request via upi (seed)",
            &[
                Leg {
                    account: earnings,
                    amount: -PAYOUT_MINOR,
                },
                Leg {
                    account: hold,
                    amount: PAYOUT_MINOR,
                },
            ],
        )
        .await?;
        repo::insert_payout(
            &mut tx,
            NewPayout {
                id,
                user: creator,
                amount_minor: PAYOUT_MINOR,
                method: "upi",
                destination: PAYOUT_VPA,
                ledger_tx: posted.transaction_id,
            },
        )
        .await?;
        summary.payouts += 1;
        break;
    }

    tx.commit().await?;
    Ok(summary)
}

/// Remove every ledger transaction that touched an account owned by `users`
/// (whole transactions, so the ledger stays balanced), the business rows that
/// point at them, and those users' accounts; then recompute the cached
/// balance of every other account those transactions touched. Returns the
/// number of ledger transactions removed.
///
/// DEV/SEED ONLY: it briefly disables the append-only trigger inside its own
/// DB transaction (needs table ownership) and re-enables it before commit.
/// A non-mock user who superliked purged content gets that money back.
pub async fn purge(db: &PgPool, users: &[Uuid]) -> Result<u64, AppError> {
    if users.is_empty() {
        return Ok(0);
    }
    let mut tx = db.begin().await?;
    let txs: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT e.transaction_id FROM ledger_entries e
         JOIN ledger_accounts a ON a.id = e.account_id WHERE a.owner_id = ANY($1)",
    )
    .bind(users)
    .fetch_all(&mut *tx)
    .await?;
    let touched: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT account_id FROM ledger_entries WHERE transaction_id = ANY($1)",
    )
    .bind(&txs)
    .fetch_all(&mut *tx)
    .await?;
    for table in ["superlikes", "topup_intents", "payout_requests"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE ledger_tx_id = ANY($1)"))
            .bind(&txs)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("ALTER TABLE ledger_entries DISABLE TRIGGER ledger_entries_no_update_delete")
        .execute(&mut *tx)
        .await?;
    sqlx::query("DELETE FROM ledger_entries WHERE transaction_id = ANY($1)")
        .bind(&txs)
        .execute(&mut *tx)
        .await?;
    sqlx::query("ALTER TABLE ledger_entries ENABLE TRIGGER ledger_entries_no_update_delete")
        .execute(&mut *tx)
        .await?;
    let removed = sqlx::query("DELETE FROM ledger_transactions WHERE id = ANY($1)")
        .bind(&txs)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    sqlx::query("DELETE FROM ledger_accounts WHERE owner_id = ANY($1)")
        .bind(users)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "UPDATE ledger_accounts a
            SET balance_minor = COALESCE((SELECT SUM(amount_minor) FROM ledger_entries e
                                          WHERE e.account_id = a.id), 0)
          WHERE a.id = ANY($1)",
    )
    .bind(&touched)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(removed)
}
