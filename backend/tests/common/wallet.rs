//! Wallet mock data and helpers for e2e tests (TEST MODE ONLY).
//!
//! Keys come from `circleup_backend::features::wallet::mock`, shared with the
//! seeder. Money helpers go through the public API, never raw SQL, except
//! where a test must fabricate state the API cannot (expired intents, ready
//! videos without transcoding).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use circleup_backend::app;
use circleup_backend::features::wallet::chain::MockChainVerifier;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use super::harness::{E2e, Session};
use super::media::MockMedia;

/// A harness with a mock chain verifier the test can register transfers on.
pub async fn wallet_e2e(media: MockMedia) -> (E2e, Arc<MockChainVerifier>) {
    wallet_e2e_with(media, |_| {}).await
}

pub async fn wallet_e2e_with(
    media: MockMedia,
    adjust: impl FnOnce(&mut circleup_backend::core::config::Config),
) -> (E2e, Arc<MockChainVerifier>) {
    let chain = Arc::new(MockChainVerifier::new());
    let e2e = E2e::with_chain_verifier(media, adjust, chain.clone()).await;
    (e2e, chain)
}

/// A fresh unique idempotency key.
pub fn key() -> String {
    format!("k-{}", Uuid::new_v4())
}

/// JSON request with an `Idempotency-Key`; `(status, body, replayed?)`.
pub async fn idem(
    e2e: &E2e,
    method: Method,
    uri: &str,
    who: &Session,
    key: &str,
    body: Value,
) -> (StatusCode, Value, bool) {
    let res = e2e
        .raw_with(
            method,
            uri,
            who.auth(),
            Some("application/json"),
            &[("idempotency-key", key)],
            serde_json::to_vec(&body).unwrap(),
        )
        .await;
    let replayed = res
        .headers
        .get("idempotent-replayed")
        .is_some_and(|v| v == "true");
    let json = if res.body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&res.body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&res.body).into_owned()))
    };
    (res.status, json, replayed)
}

pub async fn idem_post(
    e2e: &E2e,
    uri: &str,
    who: &Session,
    key: &str,
    body: Value,
) -> (StatusCode, Value) {
    let (s, b, _) = idem(e2e, Method::POST, uri, who, key, body).await;
    (s, b)
}

/// Fire `n` requests at once through clones of the router; results in order.
pub async fn concurrent(
    e2e: &E2e,
    reqs: Vec<(String, String, Option<String>, Value)>,
) -> Vec<(StatusCode, Value)> {
    let router = app::router(e2e.state.clone());
    let barrier = Arc::new(tokio::sync::Barrier::new(reqs.len()));
    let mut tasks = Vec::new();
    for (uri, token, key, body) in reqs {
        let router = router.clone();
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            let mut req = Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .header(header::CONTENT_TYPE, "application/json");
            if let Some(k) = key {
                req = req.header("idempotency-key", k);
            }
            let req = req
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap();
            barrier.wait().await;
            let res = router.oneshot(req).await.unwrap();
            let status = res.status();
            let bytes = res.into_body().collect().await.unwrap().to_bytes();
            let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            (status, json)
        }));
    }
    let mut out = Vec::new();
    for t in tasks {
        out.push(t.await.unwrap());
    }
    out
}

/// `GET /wallet` balance.
pub async fn balance(e2e: &E2e, who: &Session) -> i64 {
    e2e.get_ok("/api/v1/wallet", who.auth()).await["balance_minor"]
        .as_i64()
        .unwrap()
}

/// Create a UPI intent for `amount_minor` and mock-confirm it.
pub async fn top_up(e2e: &E2e, who: &Session, amount_minor: i64) -> Value {
    let (status, intent) = idem_post(
        e2e,
        "/api/v1/wallet/topups",
        who,
        &key(),
        json!({ "amount_minor": amount_minor, "method": "upi" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create intent: {intent}");
    let id = intent["id"].as_str().unwrap();
    let (status, confirmed) = idem_post(
        e2e,
        &format!("/api/v1/wallet/topups/{id}/mock-confirm"),
        who,
        &key(),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "mock confirm: {confirmed}");
    confirmed
}

/// A `ready` video row (skips transcoding, which these tests don't need).
pub async fn ready_video(
    pool: &PgPool,
    author: Uuid,
    kind: &str,
    visibility: &str,
    title: &str,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO videos (author_id, kind, title, status, visibility, source_key)
         VALUES ($1, $2, $3, 'ready', $4, 'videos/x/source.mp4') RETURNING id",
    )
    .bind(author)
    .bind(kind)
    .bind(title)
    .bind(visibility)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The ledger's global invariants: every transaction sums to zero, and every
/// account's cached balance equals the sum of its entries.
pub async fn assert_ledger_consistent(pool: &PgPool) {
    let unbalanced: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT transaction_id FROM ledger_entries
                               GROUP BY transaction_id HAVING SUM(amount_minor) <> 0) t",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(unbalanced, 0, "unbalanced ledger transactions");
    let drifted: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_accounts a
         WHERE a.balance_minor <> COALESCE((SELECT SUM(amount_minor) FROM ledger_entries e
                                            WHERE e.account_id = a.id), 0)",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(drifted, 0, "account balances drifted from their entries");
    let negative: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM ledger_accounts WHERE balance_minor < 0 AND kind <> 'external_clearing'",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(negative, 0, "negative balance");
}
