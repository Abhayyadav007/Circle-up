//! End-to-end superlikes, creator earnings and payout requests.
//! TEST MODE ONLY: balances are test credits.
//!
//! Run with: `cargo test --test superlikes`

mod common;

use axum::http::StatusCode;
use circleup_backend::features::wallet::mock::EvmTestKey;
use common::harness::{E2e, Session};
use common::wallet::*;
use serde_json::{json, Value};
use uuid::Uuid;

async fn superlike(
    e: &E2e,
    who: &Session,
    content_type: &str,
    id: Uuid,
    tier: i64,
) -> (StatusCode, Value) {
    idem_post(
        e,
        "/api/v1/superlikes",
        who,
        &key(),
        json!({ "content_type": content_type, "content_id": id, "tier": tier }),
    )
    .await
}

async fn earnings(e: &E2e, who: &Session) -> Value {
    e.get_ok("/api/v1/studio/earnings", who.auth()).await
}

#[tokio::test]
async fn superlike_moves_money_with_a_ten_percent_fee() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("fan")).await;
    let creator = e.signup(&E2e::username("cre")).await;
    let reel = ready_video(&e.pool, creator.id, "reel", "public", "Sunset reel").await;
    top_up(&e, &fan, 20_000).await;

    let (status, s) = superlike(&e, &fan, "video", reel, 5).await;
    assert_eq!(status, StatusCode::CREATED, "{s}");
    assert_eq!(s["amount_minor"], 5_000);
    assert_eq!(s["fee_minor"], 500);
    assert_eq!(s["creator_amount_minor"], 4_500);
    assert_eq!(s["wallet_balance_minor"], 15_000);
    assert_eq!(s["tier"], 5);
    assert_eq!(balance(&e, &fan).await, 15_000);

    let earn = earnings(&e, &creator).await;
    assert_eq!(earn["balance_minor"], 4_500, "{earn}");
    assert_eq!(earn["lifetime_minor"], 4_500);
    assert_eq!(earn["pending_payout_minor"], 0);
    assert_eq!(earn["superlike_count"], 1);
    assert_eq!(earn["currency"], "INR");
    let w = e.get_ok("/api/v1/wallet", creator.auth()).await;
    assert_eq!(w["earnings_balance_minor"], 4_500);
    assert_eq!(
        w["balance_minor"], 0,
        "earnings are not spendable wallet balance"
    );

    let fee: i64 =
        sqlx::query_scalar("SELECT balance_minor FROM ledger_accounts WHERE kind = 'platform_fee'")
            .fetch_one(&e.pool)
            .await
            .unwrap();
    assert_eq!(fee, 500);

    let tx = e.get_ok("/api/v1/wallet/transactions", fan.auth()).await;
    assert_eq!(tx["items"][0]["kind"], "superlike");
    assert_eq!(tx["items"][0]["amount_minor"], -5_000);
    assert_eq!(tx["items"][0]["balance_after_minor"], 15_000);
    let hist = e
        .get_ok("/api/v1/studio/earnings/history", creator.auth())
        .await;
    assert_eq!(hist["items"][0]["kind"], "superlike");
    assert_eq!(hist["items"][0]["amount_minor"], 4_500);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn superlike_summary_counts_units_and_the_viewers_own() {
    let media = require_ffmpeg!();
    let (e, _) = wallet_e2e(media).await;
    let (a, b, creator) = (
        e.signup(&E2e::username("sa")).await,
        e.signup(&E2e::username("sb")).await,
        e.signup(&E2e::username("sc")).await,
    );
    let post = e.create_post(&creator, "superlike me ✨", 0).await;
    top_up(&e, &a, 50_000).await;
    top_up(&e, &b, 50_000).await;
    assert_eq!(
        superlike(&e, &a, "post", post, 1).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        superlike(&e, &a, "post", post, 10).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        superlike(&e, &b, "post", post, 5).await.0,
        StatusCode::CREATED
    );

    let uri = format!("/api/v1/superlikes/post/{post}/summary");
    let s = e.get_ok(&uri, a.auth()).await;
    assert_eq!(
        s,
        json!({ "count": 3, "total_units": 16, "viewer_count": 2 })
    );
    let s = e.get_ok(&uri, None).await;
    assert_eq!(
        s,
        json!({ "count": 3, "total_units": 16, "viewer_count": 0 })
    );
    let s = e
        .get_ok(
            &format!("/api/v1/superlikes/video/{}/summary", Uuid::new_v4()),
            None,
        )
        .await;
    assert_eq!(s["count"], 0);
    let (status, _) = e
        .get(&format!("/api/v1/superlikes/reel/{post}/summary"), None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let earn = earnings(&e, &creator).await;
    assert_eq!(earn["balance_minor"], 900 + 9_000 + 4_500);
    assert_eq!(earn["superlike_count"], 3);
    e.finish().await;
}

#[tokio::test]
async fn superlike_without_enough_balance_is_rejected_and_writes_nothing() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("poor")).await;
    let creator = e.signup(&E2e::username("rich")).await;
    let video = ready_video(&e.pool, creator.id, "video", "public", "Long video").await;

    let (status, body) = superlike(&e, &fan, "video", video, 1).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "insufficient_funds");
    top_up(&e, &fan, 4_999).await;
    let (status, _) = superlike(&e, &fan, "video", video, 5).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(balance(&e, &fan).await, 4_999);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM superlikes")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(earnings(&e, &creator).await["balance_minor"], 0);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn concurrent_superlikes_never_overdraw_the_wallet() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("race")).await;
    let creator = e.signup(&E2e::username("prize")).await;
    let video = ready_video(&e.pool, creator.id, "video", "public", "Race").await;
    top_up(&e, &fan, 3_000).await; // enough for exactly 3 x tier 1

    let reqs = (0..20)
        .map(|_| {
            (
                "/api/v1/superlikes".to_string(),
                fan.token.clone(),
                Some(key()),
                json!({ "content_type": "video", "content_id": video, "tier": 1 }),
            )
        })
        .collect();
    let results = concurrent(&e, reqs).await;
    let ok = results
        .iter()
        .filter(|(s, _)| *s == StatusCode::CREATED)
        .count();
    let broke = results
        .iter()
        .filter(|(s, b)| *s == StatusCode::CONFLICT && b["error"]["code"] == "insufficient_funds")
        .count();
    assert_eq!((ok, broke), (3, 17), "{results:?}");
    assert_eq!(balance(&e, &fan).await, 0);
    assert_eq!(earnings(&e, &creator).await["balance_minor"], 2_700);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn replayed_superlike_key_charges_once_even_concurrently() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("dbl")).await;
    let creator = e.signup(&E2e::username("dblc")).await;
    let video = ready_video(&e.pool, creator.id, "video", "public", "Once").await;
    top_up(&e, &fan, 10_000).await;
    let k = key();
    let body = json!({ "content_type": "video", "content_id": video, "tier": 1 });
    let reqs = (0..8)
        .map(|_| {
            (
                "/api/v1/superlikes".to_string(),
                fan.token.clone(),
                Some(k.clone()),
                body.clone(),
            )
        })
        .collect();
    let results = concurrent(&e, reqs).await;
    assert!(
        results.iter().all(|(s, _)| *s == StatusCode::CREATED),
        "{results:?}"
    );
    let ids: std::collections::HashSet<&str> = results
        .iter()
        .map(|(_, b)| b["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 1);
    assert_eq!(balance(&e, &fan).await, 9_000);

    let (status, _) = idem_post(
        &e,
        "/api/v1/superlikes",
        &fan,
        &k,
        json!({ "content_type": "video", "content_id": video, "tier": 5 }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "same key, other body");
    assert_eq!(balance(&e, &fan).await, 9_000);
    e.finish().await;
}

#[tokio::test]
async fn superlike_targets_are_validated() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("tgt")).await;
    let creator = e.signup(&E2e::username("tgtc")).await;
    top_up(&e, &fan, 100_000).await;
    let private = ready_video(&e.pool, creator.id, "video", "private", "Secret").await;
    let unlisted = ready_video(&e.pool, creator.id, "video", "unlisted", "Link only").await;
    let mine = ready_video(&e.pool, fan.id, "reel", "public", "Me").await;
    let processing: Uuid = sqlx::query_scalar(
        "INSERT INTO videos (author_id, kind, title) VALUES ($1, 'video', 'wip') RETURNING id",
    )
    .bind(creator.id)
    .fetch_one(&e.pool)
    .await
    .unwrap();

    assert_eq!(
        superlike(&e, &fan, "video", private, 1).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        superlike(&e, &fan, "video", processing, 1).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        superlike(&e, &fan, "video", Uuid::new_v4(), 1).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        superlike(&e, &fan, "post", Uuid::new_v4(), 1).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        superlike(&e, &fan, "post", unlisted, 1).await.0,
        StatusCode::NOT_FOUND,
        "wrong type"
    );
    assert_eq!(
        superlike(&e, &fan, "video", mine, 1).await.0,
        StatusCode::BAD_REQUEST,
        "own content"
    );
    assert_eq!(
        superlike(&e, &fan, "video", unlisted, 1).await.0,
        StatusCode::CREATED,
        "unlisted is reachable by link"
    );
    for (ty, tier) in [
        ("video", 0),
        ("video", 2),
        ("video", 100),
        ("video", -1),
        ("reel", 1),
        ("", 1),
    ] {
        let (status, _) = superlike(&e, &fan, ty, unlisted, tier).await;
        assert!(status.is_client_error(), "{ty} {tier}");
    }
    let (status, _) = idem_post(
        &e,
        "/api/v1/superlikes",
        &fan,
        &key(),
        json!({ "content_type": "video", "content_id": "nope", "tier": 1 }),
    )
    .await;
    assert!(status.is_client_error());
    assert_eq!(balance(&e, &fan).await, 99_000);

    // Deleted content: no new superlikes, but earnings remain.
    sqlx::query("DELETE FROM videos WHERE id = $1")
        .bind(unlisted)
        .execute(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        superlike(&e, &fan, "video", unlisted, 1).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(earnings(&e, &creator).await["balance_minor"], 900);
    let content = e
        .get_ok("/api/v1/studio/earnings/content", creator.auth())
        .await;
    assert_eq!(
        content["items"][0]["title"],
        Value::Null,
        "deleted content has no title"
    );
    assert_eq!(content["items"][0]["earned_minor"], 900);
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn earnings_by_content_and_history_paginate() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("pgf")).await;
    let creator = e.signup(&E2e::username("pgc")).await;
    top_up(&e, &fan, 100_000).await;
    let v1 = ready_video(&e.pool, creator.id, "video", "public", "First").await;
    let v2 = ready_video(&e.pool, creator.id, "reel", "public", "Second").await;
    let post = e.create_post(&creator, "Third", 1).await;
    superlike(&e, &fan, "video", v1, 1).await;
    superlike(&e, &fan, "video", v1, 1).await;
    superlike(&e, &fan, "video", v2, 10).await;
    superlike(&e, &fan, "post", post, 5).await;

    let p1 = e
        .get_ok("/api/v1/studio/earnings/content?limit=2", creator.auth())
        .await;
    let items = p1["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{p1}");
    assert_eq!(items[0]["content_type"], "post");
    assert_eq!(items[0]["title"], "Third");
    assert_eq!(items[0]["earned_minor"], 4_500);
    assert_eq!(items[1]["title"], "Second");
    let c = p1["next_cursor"].as_str().unwrap();
    let p2 = e
        .get_ok(
            &format!("/api/v1/studio/earnings/content?limit=2&cursor={c}"),
            creator.auth(),
        )
        .await;
    assert_eq!(p2["items"][0]["title"], "First");
    assert_eq!(p2["items"][0]["superlike_count"], 2);
    assert_eq!(p2["items"][0]["earned_minor"], 1_800);
    assert_eq!(p2["next_cursor"], Value::Null);

    let h = e
        .get_ok("/api/v1/studio/earnings/history?limit=3", creator.auth())
        .await;
    assert_eq!(h["items"].as_array().unwrap().len(), 3);
    assert!(h["next_cursor"].is_string());

    // The fan sees nothing in their own Studio earnings.
    let fan_content = e
        .get_ok("/api/v1/studio/earnings/content", fan.auth())
        .await;
    assert_eq!(fan_content["items"], json!([]));
    e.finish().await;
}

#[tokio::test]
async fn payout_requests_hold_earnings_as_pending() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("pof")).await;
    let creator = e.signup(&E2e::username("poc")).await;
    let video = ready_video(&e.pool, creator.id, "video", "public", "Earner").await;
    top_up(&e, &fan, 1_000_000).await;
    for _ in 0..3 {
        superlike(&e, &fan, "video", video, 10).await; // 3 x 9_000 = 27_000 earned
    }

    let (status, p) = idem_post(
        &e,
        "/api/v1/studio/earnings/payouts",
        &creator,
        &key(),
        json!({ "amount_minor": 20_000, "method": "upi", "destination": "creator@okaxis" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["status"], "pending");
    assert_eq!(p["amount_minor"], 20_000);
    assert_eq!(p["destination"], "creator@okaxis");
    let earn = earnings(&e, &creator).await;
    assert_eq!(earn["balance_minor"], 7_000);
    assert_eq!(earn["pending_payout_minor"], 20_000);
    assert_eq!(earn["lifetime_minor"], 27_000);

    // Over the remaining balance / under the minimum / bad destinations.
    for body in [
        json!({ "amount_minor": 7_001, "method": "upi", "destination": "creator@okaxis" }),
        json!({ "amount_minor": 9_999, "method": "upi", "destination": "creator@okaxis" }),
        json!({ "amount_minor": 0, "method": "upi", "destination": "creator@okaxis" }),
        json!({ "amount_minor": -10_000, "method": "upi", "destination": "creator@okaxis" }),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": "" }),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": "no-at-sign" }),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": format!("{}@upi", "a".repeat(300)) }),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": "crëator@upi" }),
        json!({ "amount_minor": 10_000, "method": "evm", "destination": EvmTestKey::new(70).address() }),
        json!({ "amount_minor": 10_000, "method": "paypal", "destination": "x" }),
    ] {
        let (status, b) = idem_post(
            &e,
            "/api/v1/studio/earnings/payouts",
            &creator,
            &key(),
            body.clone(),
        )
        .await;
        assert!(status.is_client_error(), "{body}: {status} {b}");
    }
    let (status, b) = idem_post(
        &e,
        "/api/v1/studio/earnings/payouts",
        &creator,
        &key(),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": "creator@okaxis" }),
    )
    .await;
    assert_eq!(
        (status, b["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("insufficient_funds"))
    );

    // Fans with no earnings cannot request payouts from their wallet balance.
    let (status, _) = idem_post(
        &e,
        "/api/v1/studio/earnings/payouts",
        &fan,
        &key(),
        json!({ "amount_minor": 10_000, "method": "upi", "destination": "fan@upi" }),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    let list = e
        .get_ok("/api/v1/studio/earnings/payouts", creator.auth())
        .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        e.get_ok("/api/v1/studio/earnings/payouts", fan.auth())
            .await["items"],
        json!([])
    );
    assert_ledger_consistent(&e.pool).await;
    e.finish().await;
}

#[tokio::test]
async fn crypto_payouts_go_to_a_linked_wallet_only() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let fan = e.signup(&E2e::username("cpf")).await;
    let creator = e.signup(&E2e::username("cpc")).await;
    let video = ready_video(&e.pool, creator.id, "video", "public", "Crypto").await;
    top_up(&e, &fan, 100_000).await;
    for _ in 0..2 {
        superlike(&e, &fan, "video", video, 10).await;
    }
    let k = EvmTestKey::new(71);
    let (_, n) = e
        .post(
            "/api/v1/wallet/links/nonce",
            creator.auth(),
            json!({ "chain": "evm", "address": k.address() }),
        )
        .await;
    let sig = k.sign(n["message"].as_str().unwrap());
    let (status, _) = e
        .post(
            "/api/v1/wallet/links",
            creator.auth(),
            json!({ "chain": "evm", "address": k.address(), "signature": sig }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, p) = idem_post(
        &e,
        "/api/v1/studio/earnings/payouts",
        &creator,
        &key(),
        json!({ "amount_minor": 10_000, "method": "evm", "destination": k.address().to_uppercase().replace("0X", "0x") }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["destination"], k.address());
    e.finish().await;
}
