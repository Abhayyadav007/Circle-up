//! HTTP handlers for the wallet slice (TEST MODE ONLY).
//!
//! Every money-moving handler follows the same shape, in ONE DB transaction:
//! validate → claim the `Idempotency-Key` (replay if already done) → move
//! money via `repository::post_transfer` → store the response on the key →
//! commit. Any error rolls everything back, key included.
//!
//! Inside that transaction, every query runs on the transaction's own
//! connection — never `state.db()` — or concurrent requests can exhaust the
//! pool while each holds one connection and waits for a second.

use axum::{
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::{Duration, Utc};
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::core::auth::current_user::{CurrentUser, MaybeUser};
use crate::core::error::AppError;
use crate::core::pagination::{Cursor, Page, PageParams};
use crate::core::state::AppState;
use crate::features::videos::repository::{can_view, AccessFacts, Scope};

use super::dto::*;
use super::idempotency;
use super::model::{
    split_fee, validate_topup_amount, Chain, ContentType, PaymentMethod, Tier, CURRENCY,
    MIN_PAYOUT_MINOR,
};
use super::payments::{upi_reference, Instructions, IntentFacts, Proof};
use super::repository::{self as repo, AccountKind, Leg, TopupRow};
use super::signature;
use super::webhook;

const TOPUP_TTL_MINUTES: i64 = 30;
const NONCE_TTL_MINUTES: i64 = 10;
const MAX_ACTIVE_NONCES: i64 = 20;
const MAX_LINKED_WALLETS: i64 = 5;

// ------------------------------------------------------------ idempotency --

/// An `Idempotency-Key` claimed inside the caller's DB transaction.
struct Idem {
    user: Uuid,
    scope: &'static str,
    key: String,
}

/// What [`Idem::begin`] found.
enum Begun {
    Fresh(Idem),
    Replay(Response),
}

impl Idem {
    async fn begin(
        conn: &mut PgConnection,
        user: Uuid,
        scope: &'static str,
        headers: &HeaderMap,
        payload: &impl Serialize,
    ) -> Result<Begun, AppError> {
        let key = idempotency::key_from_headers(headers)?;
        let hash = idempotency::request_hash(payload);
        Ok(
            match repo::claim_key(conn, user, scope, &key, &hash).await? {
                Some(replay) => Begun::Replay(
                    (
                        StatusCode::from_u16(replay.status).unwrap_or(StatusCode::OK),
                        [("idempotent-replayed", "true")],
                        Json(replay.body),
                    )
                        .into_response(),
                ),
                None => Begun::Fresh(Idem { user, scope, key }),
            },
        )
    }

    /// Store the response on the key and build it.
    async fn finish(
        self,
        conn: &mut PgConnection,
        status: StatusCode,
        body: impl Serialize,
    ) -> Result<Response, AppError> {
        let body = serde_json::to_value(body).map_err(|e| AppError::Unexpected(e.into()))?;
        repo::complete_key(
            conn,
            self.user,
            self.scope,
            &self.key,
            status.as_u16(),
            &body,
        )
        .await?;
        Ok((status, Json(body)).into_response())
    }
}

/// Begin the DB transaction and claim the key; early-return a replay.
macro_rules! idempotent {
    ($state:expr, $user:expr, $scope:expr, $headers:expr, $payload:expr) => {{
        let mut tx = $state.db().begin().await?;
        match Idem::begin(&mut tx, $user, $scope, &$headers, &$payload).await? {
            Begun::Replay(response) => return Ok(response),
            Begun::Fresh(idem) => (tx, idem),
        }
    }};
}

// ----------------------------------------------------------------- wallet --

pub async fn get_wallet(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<WalletResponse>, AppError> {
    let db = state.db();
    Ok(Json(WalletResponse {
        balance_minor: repo::balance(db, user.id, AccountKind::UserWallet).await?,
        currency: CURRENCY,
        earnings_balance_minor: repo::balance(db, user.id, AccountKind::CreatorEarnings).await?,
        pending_payout_minor: repo::pending_payouts(db, user.id).await?,
    }))
}

pub async fn transactions(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageParams>,
) -> Result<Json<Page<LedgerEntryDto>>, AppError> {
    entries_page(&state, user.id, AccountKind::UserWallet, &page).await
}

async fn entries_page(
    state: &AppState,
    owner: Uuid,
    kind: AccountKind,
    page: &PageParams,
) -> Result<Json<Page<LedgerEntryDto>>, AppError> {
    let limit = page.limit();
    let cursor = page.decode_cursor()?;
    let rows = repo::entries(state.db(), owner, kind, cursor.as_ref(), limit).await?;
    Ok(Json(Page::build(rows, limit, |e| Cursor {
        created_at: e.created_at,
        id: e.id,
    })))
}

// ---------------------------------------------------------------- top-ups --

fn intent_dto(state: &AppState, row: &TopupRow) -> TopupIntentDto {
    let method = PaymentMethod::parse(&row.method).unwrap_or(PaymentMethod::Upi);
    let (upi, crypto) = match state
        .wallet()
        .provider(method)
        .instructions(row.id, row.amount_minor)
    {
        Instructions::Upi(mut u) => {
            u.reference = row.reference.clone();
            (Some(u), None)
        }
        Instructions::Crypto(mut c) => {
            // The stored quote wins over today's config.
            if let Some(amount) = &row.crypto_amount_base_units {
                c.amount_base_units = amount.clone();
            }
            if let Some(to) = &row.crypto_to {
                c.to = to.clone();
            }
            (None, Some(c))
        }
    };
    let expired = row.status == "pending" && row.expires_at <= Utc::now();
    TopupIntentDto {
        id: row.id,
        method: row.method.clone(),
        amount_minor: row.amount_minor,
        currency: row.currency.trim().to_string(),
        status: if expired {
            "expired".into()
        } else {
            row.status.clone()
        },
        expires_at: row.expires_at,
        confirmed_at: row.confirmed_at,
        upi,
        crypto,
    }
}

pub async fn create_topup(
    user: CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CreateTopupRequest>,
) -> Result<Response, AppError> {
    validate_topup_amount(body.amount_minor)?;
    let method = PaymentMethod::parse(&body.method)
        .ok_or_else(|| AppError::bad_request("method must be upi, evm or solana"))?;
    let (mut tx, idem) = idempotent!(state, user.id, "topup.create", headers, body);

    let id = Uuid::new_v4();
    let reference = upi_reference(id);
    let (crypto_amount, crypto_to) = match state
        .wallet()
        .provider(method)
        .instructions(id, body.amount_minor)
    {
        Instructions::Crypto(c) => (Some(c.amount_base_units), Some(c.to)),
        Instructions::Upi(_) => (None, None),
    };
    let row = repo::insert_topup(
        &mut tx,
        repo::NewTopup {
            id,
            user_id: user.id,
            method: method.as_str(),
            amount_minor: body.amount_minor,
            reference: &reference,
            crypto_amount_base_units: crypto_amount,
            crypto_to: crypto_to.as_deref(),
            expires_at: Utc::now() + Duration::minutes(TOPUP_TTL_MINUTES),
        },
    )
    .await?;
    let response = idem
        .finish(&mut tx, StatusCode::CREATED, intent_dto(&state, &row))
        .await?;
    tx.commit().await?;
    Ok(response)
}

pub async fn get_topup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<TopupIntentDto>, AppError> {
    let row = repo::get_topup(state.db(), id, user.id)
        .await?
        .ok_or(AppError::NotFound("top-up"))?;
    Ok(Json(intent_dto(&state, &row)))
}

/// How a confirmation is proven (resolved into a provider [`Proof`]).
enum ProofInput<'a> {
    Mock,
    Webhook { amount_minor: i64 },
    TxHash(&'a str),
}

/// Confirm a locked intent once: already-confirmed intents are returned
/// unchanged (no second credit); expired or failed ones are conflicts.
async fn confirm_locked(
    conn: &mut PgConnection,
    state: &AppState,
    row: TopupRow,
    input: ProofInput<'_>,
) -> Result<TopupRow, AppError> {
    match row.status.as_str() {
        "confirmed" => return Ok(row),
        "pending" if row.expires_at <= Utc::now() => {
            return Err(AppError::conflict("top-up intent has expired"))
        }
        "pending" => {}
        other => return Err(AppError::conflict(format!("top-up intent is {other}"))),
    }
    let method = PaymentMethod::parse(&row.method)
        .ok_or_else(|| AppError::Unexpected(anyhow::anyhow!("bad method in db")))?;
    let linked = match (method.chain(), &input) {
        (Some(chain), ProofInput::TxHash(_)) => {
            repo::linked_addresses(conn, row.user_id, chain.as_str()).await?
        }
        _ => Vec::new(),
    };
    let proof = match input {
        ProofInput::Mock => Proof::Mock,
        ProofInput::Webhook { amount_minor } => Proof::UpiWebhook { amount_minor },
        ProofInput::TxHash(hash) => Proof::TxHash {
            hash,
            linked: &linked,
        },
    };
    let facts = IntentFacts {
        id: row.id,
        amount_minor: row.amount_minor,
        reference: row.reference.clone(),
        crypto_amount_base_units: row
            .crypto_amount_base_units
            .as_deref()
            .and_then(|a| a.parse().ok()),
        crypto_to: row.crypto_to.clone(),
    };
    let confirmation = state
        .wallet()
        .provider(method)
        .confirm(&facts, proof)
        .await?;
    if let Some(hash) = &confirmation.tx_hash {
        if repo::tx_hash_used(conn, method.as_str(), hash).await? {
            return Err(AppError::conflict(
                "this transaction already paid another top-up",
            ));
        }
    }
    let external = repo::system_account(conn, AccountKind::ExternalClearing).await?;
    let wallet = repo::user_account(conn, row.user_id, AccountKind::UserWallet).await?;
    let posted = repo::post_transfer(
        conn,
        "topup",
        row.user_id,
        row.id,
        &format!("top-up via {}", method.as_str()),
        &[
            Leg {
                account: external,
                amount: -row.amount_minor,
            },
            Leg {
                account: wallet,
                amount: row.amount_minor,
            },
        ],
    )
    .await?;
    repo::mark_topup_confirmed(
        conn,
        row.id,
        posted.transaction_id,
        confirmation.tx_hash.as_deref(),
    )
    .await
}

pub async fn mock_confirm(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if !state.wallet().mock_payments {
        return Err(AppError::NotFound("route"));
    }
    let (mut tx, idem) = idempotent!(
        state,
        user.id,
        "topup.mock_confirm",
        headers,
        json!({ "id": id })
    );
    let row = repo::lock_topup(&mut tx, Some(id), Some(user.id), None)
        .await?
        .ok_or(AppError::NotFound("top-up"))?;
    let row = confirm_locked(&mut tx, &state, row, ProofInput::Mock).await?;
    let response = idem
        .finish(&mut tx, StatusCode::OK, intent_dto(&state, &row))
        .await?;
    tx.commit().await?;
    Ok(response)
}

pub async fn verify_topup(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<VerifyTopupRequest>,
) -> Result<Response, AppError> {
    if body.tx_hash.len() > 200 {
        return Err(AppError::bad_request("invalid tx_hash"));
    }
    let (mut tx, idem) = idempotent!(
        state,
        user.id,
        "topup.verify",
        headers,
        json!({ "id": id, "tx_hash": body.tx_hash })
    );
    let row = repo::lock_topup(&mut tx, Some(id), Some(user.id), None)
        .await?
        .ok_or(AppError::NotFound("top-up"))?;
    let row = confirm_locked(&mut tx, &state, row, ProofInput::TxHash(&body.tx_hash)).await?;
    let response = idem
        .finish(&mut tx, StatusCode::OK, intent_dto(&state, &row))
        .await?;
    tx.commit().await?;
    Ok(response)
}

/// UPI gateway webhook: public by design, authenticated by HMAC of the body.
pub async fn upi_webhook(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Result<StatusCode, AppError> {
    let Some(secret) = state.wallet().webhook_secret.as_deref() else {
        return Err(AppError::NotFound("route"));
    };
    let signature = headers
        .get(webhook::SIGNATURE_HEADER)
        .and_then(|v| v.to_str().ok());
    webhook::verify(secret, &body, signature)?;
    let event: UpiWebhookBody =
        serde_json::from_slice(&body).map_err(|_| AppError::bad_request("invalid webhook body"))?;
    if event.upi_ref.len() > 64 {
        return Err(AppError::bad_request("invalid upi_ref"));
    }

    let mut tx = state.db().begin().await?;
    let row = repo::lock_topup(&mut tx, None, None, Some(&event.upi_ref))
        .await?
        .filter(|r| r.method == "upi")
        .ok_or(AppError::NotFound("top-up"))?;
    match event.status.as_str() {
        "SUCCESS" => {
            confirm_locked(
                &mut tx,
                &state,
                row,
                ProofInput::Webhook {
                    amount_minor: event.amount_minor,
                },
            )
            .await?;
        }
        "FAILURE" => repo::mark_topup_failed(&mut tx, row.id).await?,
        _ => return Err(AppError::bad_request("status must be SUCCESS or FAILURE")),
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ links --

fn parse_chain(raw: &str) -> Result<Chain, AppError> {
    Chain::parse(raw).ok_or_else(|| AppError::bad_request("chain must be evm or solana"))
}

pub async fn link_nonce(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<NonceRequest>,
) -> Result<Json<NonceResponse>, AppError> {
    let chain = parse_chain(&body.chain)?;
    let address = chain.normalize_address(&body.address)?;
    if repo::active_nonce_count(state.db(), user.id).await? >= MAX_ACTIVE_NONCES {
        return Err(AppError::conflict(
            "too many pending link requests; try again later",
        ));
    }
    let nonce = hex::encode(rand::random::<[u8; 16]>());
    let expires_at = Utc::now() + Duration::minutes(NONCE_TTL_MINUTES);
    repo::insert_nonce(
        state.db(),
        user.id,
        chain.as_str(),
        &address,
        &nonce,
        expires_at,
    )
    .await?;
    Ok(Json(NonceResponse {
        message: signature::link_message(chain, &address, &nonce),
        nonce,
        expires_at,
    }))
}

pub async fn link_wallet(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<LinkRequest>,
) -> Result<(StatusCode, Json<LinkedWalletDto>), AppError> {
    let chain = parse_chain(&body.chain)?;
    let address = chain.normalize_address(&body.address)?;
    let mut tx = state.db().begin().await?;
    let nonces = repo::lock_nonces(&mut tx, user.id, chain.as_str(), &address).await?;
    if nonces.is_empty() {
        return Err(AppError::bad_request(
            "no valid nonce for this address; request a new one",
        ));
    }
    let used = nonces
        .iter()
        .find(|(_, nonce)| {
            let message = signature::link_message(chain, &address, nonce);
            signature::verify(chain, &address, &message, &body.signature).is_ok()
        })
        .ok_or_else(|| AppError::bad_request("invalid signature"))?;
    repo::use_nonce(&mut tx, used.0).await?;
    if repo::count_links(&mut tx, user.id).await? >= MAX_LINKED_WALLETS {
        return Err(AppError::conflict(format!(
            "at most {MAX_LINKED_WALLETS} linked wallets"
        )));
    }
    let linked = repo::insert_link(&mut tx, user.id, chain.as_str(), &address).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(linked)))
}

pub async fn list_links(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<LinkedWalletList>, AppError> {
    Ok(Json(LinkedWalletList {
        items: repo::list_links(state.db(), user.id).await?,
    }))
}

pub async fn delete_link(
    user: CurrentUser,
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    if repo::delete_link(state.db(), id, user.id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound("linked wallet"))
    }
}

// ------------------------------------------------------------- superlikes --

fn parse_content_type(raw: &str) -> Result<ContentType, AppError> {
    ContentType::parse(raw)
        .ok_or_else(|| AppError::bad_request("content_type must be post or video"))
}

/// The creator of content `viewer` may see, or 404.
async fn content_creator(
    conn: &mut PgConnection,
    content_type: ContentType,
    id: Uuid,
    viewer: Uuid,
) -> Result<Uuid, AppError> {
    let creator = match content_type {
        ContentType::Post => repo::post_author(conn, id).await?,
        ContentType::Video => {
            repo::video_access(conn, id)
                .await?
                .and_then(|(author_id, visibility, status)| {
                    let facts = AccessFacts {
                        author_id,
                        visibility,
                        status,
                    };
                    can_view(&facts, Some(viewer), Scope::Direct).then_some(author_id)
                })
        }
    };
    creator.ok_or(AppError::NotFound("content"))
}

pub async fn create_superlike(
    user: CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<SuperlikeRequest>,
) -> Result<Response, AppError> {
    let content_type = parse_content_type(&body.content_type)?;
    let tier = Tier::new(body.tier)?;
    let (mut tx, idem) = idempotent!(state, user.id, "superlike", headers, body);

    let creator = content_creator(&mut tx, content_type, body.content_id, user.id).await?;
    if creator == user.id {
        return Err(AppError::bad_request(
            "you cannot superlike your own content",
        ));
    }
    let amount = tier.amount_minor();
    let (fee, share) = split_fee(amount);
    let wallet = repo::user_account(&mut tx, user.id, AccountKind::UserWallet).await?;
    let earnings = repo::user_account(&mut tx, creator, AccountKind::CreatorEarnings).await?;
    let platform = repo::system_account(&mut tx, AccountKind::PlatformFee).await?;
    let id = Uuid::new_v4();
    let posted = repo::post_transfer(
        &mut tx,
        "superlike",
        user.id,
        id,
        &format!("superlike {}x on {}", tier.units(), content_type.as_str()),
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
    let created_at = repo::insert_superlike(
        &mut tx,
        repo::NewSuperlike {
            id,
            sender: user.id,
            creator,
            content_type: content_type.as_str(),
            content_id: body.content_id,
            tier: tier.units(),
            amount_minor: amount,
            fee_minor: fee,
            ledger_tx: posted.transaction_id,
        },
    )
    .await?;
    let response = SuperlikeResponse {
        id,
        content_type: content_type.as_str().into(),
        content_id: body.content_id,
        tier: tier.units(),
        amount_minor: amount,
        fee_minor: fee,
        creator_amount_minor: share,
        wallet_balance_minor: posted.balances[&wallet],
        created_at,
    };
    let response = idem.finish(&mut tx, StatusCode::CREATED, response).await?;
    tx.commit().await?;
    Ok(response)
}

pub async fn superlike_summary(
    MaybeUser(viewer): MaybeUser,
    State(state): State<AppState>,
    Path((content_type, id)): Path<(String, Uuid)>,
) -> Result<Json<SuperlikeSummary>, AppError> {
    let content_type = parse_content_type(&content_type)?;
    Ok(Json(
        repo::superlike_summary(state.db(), content_type.as_str(), id, viewer.map(|v| v.id))
            .await?,
    ))
}

// --------------------------------------------------------------- earnings --

pub async fn earnings(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<EarningsResponse>, AppError> {
    let db = state.db();
    let (lifetime, count) = repo::creator_totals(db, user.id).await?;
    Ok(Json(EarningsResponse {
        balance_minor: repo::balance(db, user.id, AccountKind::CreatorEarnings).await?,
        lifetime_minor: lifetime,
        pending_payout_minor: repo::pending_payouts(db, user.id).await?,
        superlike_count: count,
        currency: CURRENCY,
    }))
}

pub async fn earnings_content(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageParams>,
) -> Result<Json<Page<ContentEarnings>>, AppError> {
    let limit = page.limit();
    let cursor = page.decode_cursor()?;
    let rows = repo::content_earnings(state.db(), user.id, cursor.as_ref(), limit).await?;
    Ok(Json(Page::build(rows, limit, |c| Cursor {
        created_at: c.last_superlike_at,
        id: c.content_id,
    })))
}

pub async fn earnings_history(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageParams>,
) -> Result<Json<Page<LedgerEntryDto>>, AppError> {
    entries_page(&state, user.id, AccountKind::CreatorEarnings, &page).await
}

/// A UPI VPA: `handle@provider`, ASCII, bounded.
fn validate_vpa(raw: &str) -> Result<(), AppError> {
    let bad = || AppError::bad_request("destination must be a UPI id like name@bank");
    if raw.len() > 100 {
        return Err(bad());
    }
    let (local, provider) = raw.split_once('@').ok_or_else(bad)?;
    let local_ok = local.len() >= 2
        && local
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b));
    let provider_ok = provider.len() >= 2 && provider.bytes().all(|b| b.is_ascii_alphanumeric());
    if local_ok && provider_ok {
        Ok(())
    } else {
        Err(bad())
    }
}

pub async fn create_payout(
    user: CurrentUser,
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<PayoutRequestBody>,
) -> Result<Response, AppError> {
    let method = PaymentMethod::parse(&body.method)
        .ok_or_else(|| AppError::bad_request("method must be upi, evm or solana"))?;
    if body.amount_minor < MIN_PAYOUT_MINOR {
        return Err(AppError::bad_request(format!(
            "amount_minor must be at least {MIN_PAYOUT_MINOR}"
        )));
    }
    let (mut tx, idem) = idempotent!(state, user.id, "payout", headers, body);

    let destination = match method.chain() {
        None => {
            validate_vpa(&body.destination)?;
            body.destination.clone()
        }
        Some(chain) => {
            let address = chain.normalize_address(&body.destination)?;
            let linked = repo::linked_addresses(&mut tx, user.id, chain.as_str()).await?;
            if !linked.contains(&address) {
                return Err(AppError::bad_request(
                    "destination must be one of your linked wallets",
                ));
            }
            address
        }
    };
    let earnings = repo::user_account(&mut tx, user.id, AccountKind::CreatorEarnings).await?;
    let hold = repo::system_account(&mut tx, AccountKind::PayoutClearing).await?;
    let id = Uuid::new_v4();
    let posted = repo::post_transfer(
        &mut tx,
        "payout_request",
        user.id,
        id,
        &format!("payout request via {}", method.as_str()),
        &[
            Leg {
                account: earnings,
                amount: -body.amount_minor,
            },
            Leg {
                account: hold,
                amount: body.amount_minor,
            },
        ],
    )
    .await?;
    let payout = repo::insert_payout(
        &mut tx,
        repo::NewPayout {
            id,
            user: user.id,
            amount_minor: body.amount_minor,
            method: method.as_str(),
            destination: &destination,
            ledger_tx: posted.transaction_id,
        },
    )
    .await?;
    let response = idem.finish(&mut tx, StatusCode::CREATED, payout).await?;
    tx.commit().await?;
    Ok(response)
}

pub async fn list_payouts(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageParams>,
) -> Result<Json<Page<PayoutDto>>, AppError> {
    let limit = page.limit();
    let cursor = page.decode_cursor()?;
    let rows = repo::list_payouts(state.db(), user.id, cursor.as_ref(), limit).await?;
    Ok(Json(Page::build(rows, limit, |p| Cursor {
        created_at: p.created_at,
        id: p.id,
    })))
}
