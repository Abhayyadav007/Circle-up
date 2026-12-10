//! End-to-end wallet tests: balance, top-ups (UPI mock confirm, signed
//! webhook, crypto tx verification), wallet linking and idempotency.
//! TEST MODE ONLY: no real money, no network.
//!
//! Run with: `cargo test --test wallet`

mod common;

use axum::http::{Method, StatusCode};
use circleup_backend::features::wallet::chain::Transfer;
use circleup_backend::features::wallet::mock::{EvmTestKey, SolanaTestKey};
use circleup_backend::features::wallet::model::Chain;
use circleup_backend::features::wallet::webhook;
use common::harness::{E2e, Session};
use common::wallet::*;
use serde_json::{json, Value};

const EVM_TX: &str = "0x88df016429689c079f3b2f6ad39fa052532c56795b733da78a91ebe6a713944b";

async fn create_intent(e: &E2e, who: &Session, amount: i64, method: &str) -> (StatusCode, Value) {
    idem_post(
        e,
        "/api/v1/wallet/topups",
        who,
        &key(),
        json!({ "amount_minor": amount, "method": method }),
    )
    .await
}

async fn link(
    e: &E2e,
    who: &Session,
    chain: &str,
    address: &str,
    sign: impl Fn(&str) -> String,
) -> (StatusCode, Value) {
    let (status, n) = e
        .post(
            "/api/v1/wallet/links/nonce",
            who.auth(),
            json!({ "chain": chain, "address": address }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "nonce: {n}");
    let message = n["message"].as_str().unwrap();
    e.post(
        "/api/v1/wallet/links",
        who.auth(),
        json!({ "chain": chain, "address": address, "signature": sign(message) }),
    )
    .await
}

// ------------------------------------------------------------------ basics --

#[tokio::test]
async fn new_user_has_an_empty_wallet() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("w0")).await;
    let w = e.get_ok("/api/v1/wallet", u.auth()).await;
    assert_eq!(
        w,
        json!({ "balance_minor": 0, "currency": "INR", "earnings_balance_minor": 0, "pending_payout_minor": 0 })
    );
    let t = e.get_ok("/api/v1/wallet/transactions", u.auth()).await;
    assert_eq!(t, json!({ "items": [], "next_cursor": null }));
    e.finish().await;
}

#[tokio::test]
async fn every_wallet_endpoint_requires_auth() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let id = uuid::Uuid::new_v4();
    for (m, uri) in [
        (Method::GET, "/api/v1/wallet".to_string()),
        (Method::GET, "/api/v1/wallet/transactions".into()),
        (Method::POST, "/api/v1/wallet/topups".into()),
        (Method::GET, format!("/api/v1/wallet/topups/{id}")),
        (Method::POST, format!("/api/v1/wallet/topups/{id}/verify")),
        (
            Method::POST,
            format!("/api/v1/wallet/topups/{id}/mock-confirm"),
        ),
        (Method::POST, "/api/v1/wallet/links/nonce".into()),
        (Method::POST, "/api/v1/wallet/links".into()),
        (Method::GET, "/api/v1/wallet/links".into()),
        (Method::DELETE, format!("/api/v1/wallet/links/{id}")),
        (Method::POST, "/api/v1/superlikes".into()),
        (Method::GET, "/api/v1/studio/earnings".into()),
        (Method::GET, "/api/v1/studio/earnings/content".into()),
        (Method::GET, "/api/v1/studio/earnings/history".into()),
        (Method::GET, "/api/v1/studio/earnings/payouts".into()),
        (Method::POST, "/api/v1/studio/earnings/payouts".into()),
    ] {
        let (status, _) = e.call(m.clone(), &uri, None, Some(json!({}))).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{m} {uri}");
        let (status, _) = e
            .call(m.clone(), &uri, Some("garbage"), Some(json!({})))
            .await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{m} {uri} bad token");
    }
    e.finish().await;
}

// ------------------------------------------------------------- UPI top-up --

#[tokio::test]
async fn upi_topup_returns_a_deep_link_and_mock_confirm_credits_once() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("upi")).await;
    let (status, intent) = create_intent(&e, &u, 12_345, "upi").await;
    assert_eq!(status, StatusCode::CREATED, "{intent}");
    assert_eq!(intent["status"], "pending");
    assert_eq!(intent["amount_minor"], 12_345);
    assert_eq!(intent["currency"], "INR");
    assert_eq!(intent["crypto"], Value::Null);
    let uri = intent["upi"]["uri"].as_str().unwrap();
    assert!(uri.starts_with("upi://pay?pa=circleup.test@upi&"), "{uri}");
    assert!(uri.contains("&am=123.45&cu=INR&"), "{uri}");
    assert!(uri.contains(&format!("&tr={}", intent["upi"]["ref"].as_str().unwrap())));
    assert_eq!(balance(&e, &u).await, 0, "pending intents credit nothing");

    let id = intent["id"].as_str().unwrap();
    let confirm = format!("/api/v1/wallet/topups/{id}/mock-confirm");
    let (status, c) = idem_post(&e, &confirm, &u, &key(), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{c}");
    assert_eq!(c["status"], "confirmed");
    assert!(c["confirmed_at"].is_string());
    assert_eq!(balance(&e, &u).await, 12_345);

    // A second confirmation with a new key is a no-op that reports the state.
    let (status, again) = idem_post(&e, &confirm, &u, &key(), json!({})).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["status"], "confirmed");
    assert_eq!(balance(&e, &u).await, 12_345);

    let got = e
        .get_ok(&format!("/api/v1/wallet/topups/{id}"), u.auth())
        .await;
    assert_eq!(got["status"], "confirmed");

    let t = e.get_ok("/api/v1/wallet/transactions", u.auth()).await;
    let items = t["items"].as_array().unwrap();
    assert_eq!(items.len(), 1, "{t}");
    assert_eq!(items[0]["kind"], "topup");
    assert_eq!(items[0]["amount_minor"], 12_345);
    assert_eq!(items[0]["balance_after_minor"], 12_345);
    assert_eq!(items[0]["reference_id"], id);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn concurrent_confirmations_credit_exactly_once() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("cc")).await;
    let (_, intent) = create_intent(&e, &u, 5_000, "upi").await;
    let uri = format!(
        "/api/v1/wallet/topups/{}/mock-confirm",
        intent["id"].as_str().unwrap()
    );
    let reqs = (0..12)
        .map(|_| (uri.clone(), u.token.clone(), Some(key()), json!({})))
        .collect();
    let results = concurrent(&e, reqs).await;
    assert!(
        results
            .iter()
            .all(|(s, b)| *s == StatusCode::OK && b["status"] == "confirmed"),
        "{results:?}"
    );
    assert_eq!(balance(&e, &u).await, 5_000);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn topup_input_is_validated() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("tv")).await;
    for (amount, method) in [
        (json!(0), json!("upi")),
        (json!(99), json!("upi")),
        (json!(1_000_001), json!("upi")),
        (json!(-500), json!("upi")),
        (json!(i64::MAX), json!("upi")),
        (json!("100"), json!("upi")),
        (json!(1.5), json!("upi")),
        (json!(500), json!("bitcoin")),
        (json!(500), json!("UPI")),
        (json!(500), Value::Null),
    ] {
        let (status, body) = idem_post(
            &e,
            "/api/v1/wallet/topups",
            &u,
            &key(),
            json!({ "amount_minor": amount, "method": method }),
        )
        .await;
        assert!(
            status.is_client_error(),
            "{amount} {method}: {status} {body}"
        );
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM topup_intents")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    e.finish().await;
}

#[tokio::test]
async fn someone_elses_or_unknown_intent_is_not_found() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let (a, b) = (
        e.signup(&E2e::username("ia")).await,
        e.signup(&E2e::username("ib")).await,
    );
    let (_, intent) = create_intent(&e, &a, 1_000, "upi").await;
    let id = intent["id"].as_str().unwrap();
    let (status, _) = e
        .get(&format!("/api/v1/wallet/topups/{id}"), b.auth())
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = idem_post(
        &e,
        &format!("/api/v1/wallet/topups/{id}/mock-confirm"),
        &b,
        &key(),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(balance(&e, &a).await + balance(&e, &b).await, 0);
    let (status, _) = e.get("/api/v1/wallet/topups/not-a-uuid", a.auth()).await;
    assert!(status.is_client_error());
    let (status, _) = e
        .get(
            &format!("/api/v1/wallet/topups/{}", uuid::Uuid::new_v4()),
            a.auth(),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn expired_intents_cannot_be_confirmed() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("ex")).await;
    let (_, intent) = create_intent(&e, &u, 1_000, "upi").await;
    let id: uuid::Uuid = intent["id"].as_str().unwrap().parse().unwrap();
    sqlx::query("UPDATE topup_intents SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(id)
        .execute(&e.pool)
        .await
        .unwrap();
    let (status, body) = idem_post(
        &e,
        &format!("/api/v1/wallet/topups/{id}/mock-confirm"),
        &u,
        &key(),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let got = e
        .get_ok(&format!("/api/v1/wallet/topups/{id}"), u.auth())
        .await;
    assert_eq!(got["status"], "expired");
    assert_eq!(balance(&e, &u).await, 0);
    e.finish().await;
}

#[tokio::test]
async fn mock_confirm_is_gone_when_mock_payments_are_disabled() {
    let (e, _) = wallet_e2e_with(require_ffmpeg!(), |c| c.wallet.mock_payments = false).await;
    let u = e.signup(&E2e::username("nm")).await;
    let (_, intent) = create_intent(&e, &u, 1_000, "upi").await;
    let (status, _) = idem_post(
        &e,
        &format!(
            "/api/v1/wallet/topups/{}/mock-confirm",
            intent["id"].as_str().unwrap()
        ),
        &u,
        &key(),
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(balance(&e, &u).await, 0);
    e.finish().await;
}

// ----------------------------------------------------------------- webhook --

async fn webhook(e: &E2e, secret: Option<&str>, body: Value) -> StatusCode {
    let bytes = serde_json::to_vec(&body).unwrap();
    let sig = secret.map(|s| webhook::sign(s, &bytes));
    let mut headers = vec![];
    if let Some(sig) = sig.as_deref() {
        headers.push((webhook::SIGNATURE_HEADER, sig));
    }
    e.raw_with(
        Method::POST,
        "/api/v1/wallet/webhooks/upi",
        None,
        Some("application/json"),
        &headers,
        bytes,
    )
    .await
    .status
}

#[tokio::test]
async fn signed_upi_webhook_credits_once_and_rejects_forgeries() {
    let (e, _) = wallet_e2e_with(require_ffmpeg!(), |c| {
        c.wallet.webhook_secret = Some("whsec_test".into())
    })
    .await;
    let u = e.signup(&E2e::username("wh")).await;
    let (_, intent) = create_intent(&e, &u, 2_500, "upi").await;
    let upi_ref = intent["upi"]["ref"].as_str().unwrap();
    let ok = json!({ "upi_ref": upi_ref, "status": "SUCCESS", "amount_minor": 2_500 });

    assert_eq!(
        webhook(&e, None, ok.clone()).await,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        webhook(&e, Some("wrong"), ok.clone()).await,
        StatusCode::UNAUTHORIZED
    );
    let wrong_amount = json!({ "upi_ref": upi_ref, "status": "SUCCESS", "amount_minor": 1 });
    assert_eq!(
        webhook(&e, Some("whsec_test"), wrong_amount).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(balance(&e, &u).await, 0);

    assert_eq!(
        webhook(&e, Some("whsec_test"), ok.clone()).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        webhook(&e, Some("whsec_test"), ok.clone()).await,
        StatusCode::NO_CONTENT,
        "replay"
    );
    assert_eq!(balance(&e, &u).await, 2_500);

    let unknown = json!({ "upi_ref": "CUNOPE", "status": "SUCCESS", "amount_minor": 2_500 });
    assert_eq!(
        webhook(&e, Some("whsec_test"), unknown).await,
        StatusCode::NOT_FOUND
    );

    let (_, failing) = create_intent(&e, &u, 1_000, "upi").await;
    let fail =
        json!({ "upi_ref": failing["upi"]["ref"], "status": "FAILURE", "amount_minor": 1_000 });
    assert_eq!(
        webhook(&e, Some("whsec_test"), fail).await,
        StatusCode::NO_CONTENT
    );
    let got = e
        .get_ok(
            &format!("/api/v1/wallet/topups/{}", failing["id"].as_str().unwrap()),
            u.auth(),
        )
        .await;
    assert_eq!(got["status"], "failed");
    assert_eq!(balance(&e, &u).await, 2_500);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn webhook_is_disabled_without_a_secret() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let status = webhook(
        &e,
        Some(""),
        json!({ "upi_ref": "x", "status": "SUCCESS", "amount_minor": 100 }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

// ------------------------------------------------------------ wallet links --

#[tokio::test]
async fn evm_and_solana_wallets_link_with_a_signed_nonce() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("ln")).await;
    let evm = EvmTestKey::new(10);
    let sol = SolanaTestKey::new(10);
    let mixed_case = evm.address().to_uppercase().replace("0X", "0x");
    let (status, linked) = link(&e, &u, "evm", &mixed_case, |m| evm.sign(m)).await;
    assert_eq!(status, StatusCode::CREATED, "{linked}");
    assert_eq!(linked["address"], evm.address());
    assert_eq!(linked["chain"], "evm");
    let (status, linked) = link(&e, &u, "solana", &sol.address(), |m| sol.sign(m)).await;
    assert_eq!(status, StatusCode::CREATED, "{linked}");

    let list = e.get_ok("/api/v1/wallet/links", u.auth()).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 2, "{list}");

    let id = linked["id"].as_str().unwrap();
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/wallet/links/{id}"),
            u.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let list = e.get_ok("/api/v1/wallet/links", u.auth()).await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    e.finish().await;
}

#[tokio::test]
async fn linking_rejects_bad_signatures_reused_expired_or_foreign_nonces() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let (u, other) = (
        e.signup(&E2e::username("lr")).await,
        e.signup(&E2e::username("lo")).await,
    );
    let key_a = EvmTestKey::new(20);
    let key_b = EvmTestKey::new(21);
    let addr = key_a.address();

    // Signed by the wrong key.
    let (status, _) = link(&e, &u, "evm", &addr, |m| key_b.sign(m)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Garbage signatures.
    for sig in ["", "0x00", "not hex", &"ab".repeat(1000)] {
        let (status, _) = link(&e, &u, "evm", &addr, |_| sig.to_string()).await;
        assert!(status.is_client_error(), "{sig:?}");
    }

    // A nonce is single-use.
    let (_, n) = e
        .post(
            "/api/v1/wallet/links/nonce",
            u.auth(),
            json!({ "chain": "evm", "address": addr }),
        )
        .await;
    let sig = key_a.sign(n["message"].as_str().unwrap());
    let body = json!({ "chain": "evm", "address": addr, "signature": sig });
    let (status, _) = e.post("/api/v1/wallet/links", u.auth(), body.clone()).await;
    assert_eq!(status, StatusCode::CREATED);
    sqlx::query("DELETE FROM linked_wallets")
        .execute(&e.pool)
        .await
        .unwrap();
    let (status, _) = e.post("/api/v1/wallet/links", u.auth(), body.clone()).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "nonce replay");

    // Another user's nonce (even with a valid signature) does not work for me.
    let (_, n) = e
        .post(
            "/api/v1/wallet/links/nonce",
            other.auth(),
            json!({ "chain": "evm", "address": addr }),
        )
        .await;
    let sig = key_a.sign(n["message"].as_str().unwrap());
    let (status, _) = e
        .post(
            "/api/v1/wallet/links",
            u.auth(),
            json!({ "chain": "evm", "address": addr, "signature": sig }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "foreign nonce");

    // Expired nonce.
    let (_, n) = e
        .post(
            "/api/v1/wallet/links/nonce",
            u.auth(),
            json!({ "chain": "evm", "address": addr }),
        )
        .await;
    sqlx::query("UPDATE wallet_link_nonces SET expires_at = now() - interval '1 second'")
        .execute(&e.pool)
        .await
        .unwrap();
    let sig = key_a.sign(n["message"].as_str().unwrap());
    let (status, _) = e
        .post(
            "/api/v1/wallet/links",
            u.auth(),
            json!({ "chain": "evm", "address": addr, "signature": sig }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "expired nonce");

    // Bad nonce requests.
    for body in [
        json!({ "chain": "evm", "address": "0x123" }),
        json!({ "chain": "btc", "address": addr }),
        json!({ "chain": "solana", "address": addr }),
        json!({ "chain": "evm", "address": "x".repeat(10_000) }),
        json!({}),
    ] {
        let (status, _) = e
            .post("/api/v1/wallet/links/nonce", u.auth(), body.clone())
            .await;
        assert!(status.is_client_error(), "{body}");
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM linked_wallets")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    e.finish().await;
}

#[tokio::test]
async fn an_address_links_to_one_user_and_each_user_to_at_most_five() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let (a, b) = (
        e.signup(&E2e::username("oa")).await,
        e.signup(&E2e::username("ob")).await,
    );
    let k = EvmTestKey::new(30);
    assert_eq!(
        link(&e, &a, "evm", &k.address(), |m| k.sign(m)).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        link(&e, &b, "evm", &k.address(), |m| k.sign(m)).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        link(&e, &a, "evm", &k.address(), |m| k.sign(m)).await.0,
        StatusCode::CONFLICT,
        "twice"
    );
    for seed in 31..35 {
        let k = EvmTestKey::new(seed);
        assert_eq!(
            link(&e, &a, "evm", &k.address(), |m| k.sign(m)).await.0,
            StatusCode::CREATED
        );
    }
    let k6 = EvmTestKey::new(40);
    let (status, body) = link(&e, &a, "evm", &k6.address(), |m| k6.sign(m)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");

    // b cannot delete a's link.
    let list = e.get_ok("/api/v1/wallet/links", a.auth()).await;
    let id = list["items"][0]["id"].as_str().unwrap();
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/wallet/links/{id}"),
            b.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

// ----------------------------------------------------------- crypto top-up --

#[tokio::test]
async fn evm_topup_is_verified_on_chain_and_credits_once() {
    let (e, chain) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("ev")).await;
    let me = EvmTestKey::new(50);
    assert_eq!(
        link(&e, &u, "evm", &me.address(), |m| me.sign(m)).await.0,
        StatusCode::CREATED
    );

    let (status, intent) = create_intent(&e, &u, 10_000, "evm").await;
    assert_eq!(status, StatusCode::CREATED, "{intent}");
    assert_eq!(intent["upi"], Value::Null);
    let crypto = &intent["crypto"];
    assert_eq!(crypto["chain"], "evm");
    assert_eq!(crypto["chain_id"], "11155111");
    assert_eq!(crypto["amount_base_units"], "100000000000000");
    assert_eq!(crypto["unit"], "wei");
    let to = crypto["to"].as_str().unwrap().to_string();
    let id = intent["id"].as_str().unwrap().to_string();
    let verify = format!("/api/v1/wallet/topups/{id}/verify");

    // Not on chain yet.
    let (status, body) = idem_post(&e, &verify, &u, &key(), json!({ "tx_hash": EVM_TX })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    chain.insert(
        Chain::Evm,
        EVM_TX,
        Transfer {
            from: me.address(),
            to: to.clone(),
            amount_base_units: 100_000_000_000_000,
            success: true,
        },
    );
    let (status, body) = idem_post(
        &e,
        &verify,
        &u,
        &key(),
        json!({ "tx_hash": EVM_TX.to_uppercase().replace("0X", "0x") }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "confirmed");
    assert_eq!(balance(&e, &u).await, 10_000);

    // The same tx cannot pay a second intent.
    let (_, second) = create_intent(&e, &u, 10_000, "evm").await;
    let (status, body) = idem_post(
        &e,
        &format!(
            "/api/v1/wallet/topups/{}/verify",
            second["id"].as_str().unwrap()
        ),
        &u,
        &key(),
        json!({ "tx_hash": EVM_TX }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(balance(&e, &u).await, 10_000);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn crypto_verification_rejects_unlinked_senders_short_payments_and_bad_hashes() {
    let (e, chain) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("cr")).await;
    let me = SolanaTestKey::new(60);
    let stranger = SolanaTestKey::new(61);
    let (_, intent) = create_intent(&e, &u, 1_000, "solana").await;
    assert_eq!(intent["crypto"]["chain_id"], "devnet");
    assert_eq!(intent["crypto"]["amount_base_units"], "1000000");
    let to = intent["crypto"]["to"].as_str().unwrap().to_string();
    let verify = format!(
        "/api/v1/wallet/topups/{}/verify",
        intent["id"].as_str().unwrap()
    );

    let tx = |n: u8| bs58::encode([n; 64]).into_string();
    chain.insert(
        Chain::Solana,
        &tx(1),
        Transfer {
            from: me.address(),
            to: to.clone(),
            amount_base_units: 1_000_000,
            success: true,
        },
    );
    chain.insert(
        Chain::Solana,
        &tx(2),
        Transfer {
            from: me.address(),
            to: to.clone(),
            amount_base_units: 999_999,
            success: true,
        },
    );
    chain.insert(
        Chain::Solana,
        &tx(3),
        Transfer {
            from: stranger.address(),
            to: to.clone(),
            amount_base_units: 1_000_000,
            success: true,
        },
    );
    chain.insert(
        Chain::Solana,
        &tx(4),
        Transfer {
            from: me.address(),
            to: stranger.address(),
            amount_base_units: 1_000_000,
            success: true,
        },
    );
    chain.insert(
        Chain::Solana,
        &tx(5),
        Transfer {
            from: me.address(),
            to: to.clone(),
            amount_base_units: 1_000_000,
            success: false,
        },
    );

    // Not linked yet: even a perfect transfer is rejected.
    let (status, _) = idem_post(&e, &verify, &u, &key(), json!({ "tx_hash": tx(1) })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(
        link(&e, &u, "solana", &me.address(), |m| me.sign(m))
            .await
            .0,
        StatusCode::CREATED
    );

    for (hash, why) in [
        (tx(2), "short"),
        (tx(3), "stranger"),
        (tx(4), "wrong recipient"),
        (tx(5), "failed tx"),
        ("".to_string(), "empty"),
        ("0xnot-solana".to_string(), "malformed"),
        ("1".repeat(5_000), "huge"),
    ] {
        let (status, body) = idem_post(&e, &verify, &u, &key(), json!({ "tx_hash": hash })).await;
        assert!(status.is_client_error(), "{why}: {status} {body}");
    }
    assert_eq!(balance(&e, &u).await, 0);
    let (status, body) = idem_post(&e, &verify, &u, &key(), json!({ "tx_hash": tx(1) })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(balance(&e, &u).await, 1_000);

    // A UPI intent cannot be "verified" with a tx hash.
    let (_, upi) = create_intent(&e, &u, 1_000, "upi").await;
    let (status, _) = idem_post(
        &e,
        &format!(
            "/api/v1/wallet/topups/{}/verify",
            upi["id"].as_str().unwrap()
        ),
        &u,
        &key(),
        json!({ "tx_hash": tx(1) }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    e.finish().await;
}

// ------------------------------------------------------------- idempotency --

#[tokio::test]
async fn idempotency_key_is_required_and_replays_the_first_response() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("idem")).await;
    let body = json!({ "amount_minor": 1_000, "method": "upi" });

    let (status, _) = e
        .post("/api/v1/wallet/topups", u.auth(), body.clone())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "missing key");
    let long = "k".repeat(129);
    let (status, _, _) = idem(
        &e,
        Method::POST,
        "/api/v1/wallet/topups",
        &u,
        &long,
        body.clone(),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "oversized key");

    let k = key();
    let (s1, first, replayed1) = idem(
        &e,
        Method::POST,
        "/api/v1/wallet/topups",
        &u,
        &k,
        body.clone(),
    )
    .await;
    let (s2, second, replayed2) = idem(
        &e,
        Method::POST,
        "/api/v1/wallet/topups",
        &u,
        &k,
        body.clone(),
    )
    .await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::CREATED));
    assert_eq!(first, second);
    assert!(!replayed1 && replayed2);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM topup_intents")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // Same key, different payload → conflict, nothing created.
    let (status, _, _) = idem(
        &e,
        Method::POST,
        "/api/v1/wallet/topups",
        &u,
        &k,
        json!({ "amount_minor": 2_000, "method": "upi" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Keys are per user: another user may use the same key.
    let other = e.signup(&E2e::username("idem2")).await;
    let (status, theirs, replayed) =
        idem(&e, Method::POST, "/api/v1/wallet/topups", &other, &k, body).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(!replayed);
    assert_ne!(theirs["id"], first["id"]);
    e.finish().await;
}

#[tokio::test]
async fn concurrent_requests_with_one_key_create_one_intent() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("ck")).await;
    let k = key();
    let reqs = (0..10)
        .map(|_| {
            (
                "/api/v1/wallet/topups".to_string(),
                u.token.clone(),
                Some(k.clone()),
                json!({ "amount_minor": 777, "method": "upi" }),
            )
        })
        .collect();
    let results = concurrent(&e, reqs).await;
    let ids: std::collections::HashSet<String> = results
        .iter()
        .map(|(s, b)| {
            assert_eq!(*s, StatusCode::CREATED, "{b}");
            b["id"].as_str().unwrap().to_string()
        })
        .collect();
    assert_eq!(ids.len(), 1, "{results:?}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM topup_intents")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    e.finish().await;
}

#[tokio::test]
async fn transactions_paginate_newest_first() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let u = e.signup(&E2e::username("pg")).await;
    for amount in [100, 200, 300, 400, 500] {
        top_up(&e, &u, amount).await;
    }
    let p1 = e
        .get_ok("/api/v1/wallet/transactions?limit=2", u.auth())
        .await;
    let amounts = |p: &Value| {
        p["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["amount_minor"].as_i64().unwrap())
            .collect::<Vec<_>>()
    };
    assert_eq!(amounts(&p1), vec![500, 400]);
    let c = p1["next_cursor"].as_str().unwrap();
    let p2 = e
        .get_ok(
            &format!("/api/v1/wallet/transactions?limit=2&cursor={c}"),
            u.auth(),
        )
        .await;
    assert_eq!(amounts(&p2), vec![300, 200]);
    let c = p2["next_cursor"].as_str().unwrap();
    let p3 = e
        .get_ok(
            &format!("/api/v1/wallet/transactions?limit=2&cursor={c}"),
            u.auth(),
        )
        .await;
    assert_eq!(amounts(&p3), vec![100]);
    assert_eq!(p3["next_cursor"], Value::Null);
    let (status, _) = e
        .get("/api/v1/wallet/transactions?cursor=garbage", u.auth())
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(balance(&e, &u).await, 1_500);
    e.finish().await;
}
