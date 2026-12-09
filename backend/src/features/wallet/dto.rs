//! Wire contract for the wallet slice. All amounts are integer minor units
//! (`*_minor`) of `currency` (always `INR`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::payments::{CryptoInstructions, UpiInstructions};

#[derive(Debug, Serialize)]
pub struct WalletResponse {
    pub balance_minor: i64,
    pub currency: &'static str,
    pub earnings_balance_minor: i64,
    pub pending_payout_minor: i64,
}

/// One ledger entry on the caller's account (signed amount).
#[derive(Debug, Serialize)]
pub struct LedgerEntryDto {
    pub id: Uuid,
    pub kind: String,
    pub amount_minor: i64,
    pub balance_after_minor: i64,
    pub currency: String,
    pub reference_id: Option<Uuid>,
    pub memo: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct CreateTopupRequest {
    pub amount_minor: i64,
    pub method: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct VerifyTopupRequest {
    pub tx_hash: String,
}

#[derive(Debug, Serialize)]
pub struct TopupIntentDto {
    pub id: Uuid,
    pub method: String,
    pub amount_minor: i64,
    pub currency: String,
    /// `pending` | `confirmed` | `expired` | `failed`.
    pub status: String,
    pub expires_at: DateTime<Utc>,
    pub confirmed_at: Option<DateTime<Utc>>,
    pub upi: Option<UpiInstructions>,
    pub crypto: Option<CryptoInstructions>,
}

#[derive(Debug, Deserialize)]
pub struct UpiWebhookBody {
    pub upi_ref: String,
    /// `SUCCESS` | `FAILURE`.
    pub status: String,
    pub amount_minor: i64,
}

#[derive(Debug, Deserialize)]
pub struct NonceRequest {
    pub chain: String,
    pub address: String,
}

#[derive(Debug, Serialize)]
pub struct NonceResponse {
    pub nonce: String,
    /// Sign exactly this text (`personal_sign` / `signMessage`).
    pub message: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct LinkRequest {
    pub chain: String,
    pub address: String,
    pub signature: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct LinkedWalletDto {
    pub id: Uuid,
    pub chain: String,
    pub address: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct LinkedWalletList {
    pub items: Vec<LinkedWalletDto>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct SuperlikeRequest {
    pub content_type: String,
    pub content_id: Uuid,
    pub tier: i64,
}

#[derive(Debug, Serialize)]
pub struct SuperlikeResponse {
    pub id: Uuid,
    pub content_type: String,
    pub content_id: Uuid,
    pub tier: i64,
    pub amount_minor: i64,
    pub fee_minor: i64,
    pub creator_amount_minor: i64,
    pub wallet_balance_minor: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct SuperlikeSummary {
    pub count: i64,
    pub total_units: i64,
    pub viewer_count: i64,
}

#[derive(Debug, Serialize)]
pub struct EarningsResponse {
    pub balance_minor: i64,
    pub lifetime_minor: i64,
    pub pending_payout_minor: i64,
    pub superlike_count: i64,
    pub currency: &'static str,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct ContentEarnings {
    pub content_type: String,
    pub content_id: Uuid,
    /// Post caption or video title; `null` once the content is deleted.
    pub title: Option<String>,
    pub superlike_count: i64,
    pub earned_minor: i64,
    pub last_superlike_at: DateTime<Utc>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct PayoutRequestBody {
    pub amount_minor: i64,
    pub method: String,
    /// UPI VPA, or the address of one of the caller's linked wallets.
    pub destination: String,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct PayoutDto {
    pub id: Uuid,
    pub amount_minor: i64,
    pub currency: String,
    pub method: String,
    pub destination: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

