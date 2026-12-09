//! Integration tests for the `ads` slice, part 1: test credits, campaigns,
//! creatives, escrow and refunds. Serving/tracking: `tests/ads_serving.rs`.
//!
//! Run with: `cargo test --test ads`

mod common;

use axum::http::StatusCode;
use common::commerce::{
    create_product, create_store, delete, id_of, ids, patch, post_row, ready_video,
};
use common::harness::{E2e, Session};
use serde_json::{json, Value};
use uuid::Uuid;

async fn env() -> E2e {
    let media = common::media::MockMedia::locate().expect("ffmpeg needed by the harness");
    E2e::with_config(media, |c| c.ads.test_grants = true).await
}

async fn grant(e: &E2e, who: &Session, amount: i64) -> (StatusCode, Value) {
    e.post(
        "/api/v1/ads/credits/grant",
        who.auth(),
        json!({ "amount": amount }),
    )
    .await
}

async fn balance(e: &E2e, who: &Session) -> i64 {
    e.get_ok("/api/v1/ads/credits", who.auth()).await["balance"]
        .as_i64()
        .unwrap()
}

/// A creator with a store, a public video and `credits` granted.
struct Advertiser {
    who: Session,
    store: Uuid,
    video: Uuid,
}

async fn advertiser(e: &E2e, credits: i64) -> Advertiser {
    let who = e.signup(&E2e::username("adv")).await;
    let store = id_of(&create_store(e, &who, "Ad shop").await);
    let video = ready_video(e, &who, "video", "public", "Promo").await;
    if credits > 0 {
        let (s, b) = grant(e, &who, credits).await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    Advertiser { who, store, video }
}

fn campaign_body(a: &Advertiser, total: i64) -> Value {
    json!({
        "store_id": a.store,
        "name": "Launch",
        "objective": "views",
        "daily_budget": total.min(100),
        "total_budget": total,
        "creatives": [{ "video_id": a.video, "headline": "New mugs", "cta": "shop_now" }]
    })
}

async fn create_campaign(e: &E2e, a: &Advertiser, total: i64) -> Value {
    let (s, c) = e
        .post(
            "/api/v1/ads/campaigns",
            a.who.auth(),
            campaign_body(a, total),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    c
}

#[tokio::test]
async fn test_credit_grants_are_off_by_default() {
    let media = common::media::MockMedia::locate().unwrap();
    let e = E2e::new(media).await;
    let who = e.signup(&E2e::username("nog")).await;
    let (s, _) = grant(&e, &who, 100).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let credits = e.get_ok("/api/v1/ads/credits", who.auth()).await;
    assert_eq!(credits["balance"], 0);
    assert_eq!(credits["test_mode"], true);
    e.finish().await;
}

#[tokio::test]
async fn grants_are_bounded() {
    let e = env().await;
    let who = e.signup(&E2e::username("gr")).await;
    for bad in [0, -5, 100_001] {
        let (s, _) = grant(&e, &who, bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }
    for _ in 0..10 {
        let (s, _) = grant(&e, &who, 100_000).await;
        assert_eq!(s, StatusCode::OK);
    }
    let (s, _) = grant(&e, &who, 1).await;
    assert_eq!(s, StatusCode::CONFLICT, "lifetime cap of 1 000 000");
    let credits = e.get_ok("/api/v1/ads/credits", who.auth()).await;
    assert_eq!(credits["balance"], 1_000_000);
    assert_eq!(credits["granted_total"], 1_000_000);
    let (s, _) = e.get("/api/v1/ads/credits", None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    e.finish().await;
}

#[tokio::test]
async fn creating_a_campaign_escrows_its_total_budget() {
    let e = env().await;
    let a = advertiser(&e, 1_000).await;

    let c = create_campaign(&e, &a, 600).await;
    assert_eq!(c["status"], "active");
    assert_eq!(c["delivery"], "serving");
    assert_eq!(c["objective"], "views");
    assert_eq!(c["total_budget"], 600);
    assert_eq!(c["spent_total"], 0);
    assert_eq!(c["spent_today"], 0);
    assert_eq!(c["store"]["id"], a.store.to_string());
    assert_eq!(c["placements"], json!(["feed", "reels", "videos"]));
    let creative = &c["creatives"][0];
    assert_eq!(creative["kind"], "video");
    assert_eq!(creative["content_id"], a.video.to_string());
    assert_eq!(creative["headline"], "New mugs");
    assert_eq!(creative["active"], true);
    assert_eq!(balance(&e, &a.who).await, 400);

    let got = e
        .get_ok(
            &format!("/api/v1/ads/campaigns/{}", id_of(&c)),
            a.who.auth(),
        )
        .await;
    assert_eq!(got["name"], "Launch");
    e.finish().await;
}

#[tokio::test]
async fn insufficient_credits_create_nothing() {
    let e = env().await;
    let a = advertiser(&e, 100).await;
    let (s, body) = e
        .post(
            "/api/v1/ads/campaigns",
            a.who.auth(),
            campaign_body(&a, 101),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{body}");
    assert_eq!(balance(&e, &a.who).await, 100);
    let list = e.get_ok("/api/v1/ads/campaigns", a.who.auth()).await;
    assert_eq!(list["items"], json!([]));
    e.finish().await;
}

#[tokio::test]
async fn campaign_input_and_ownership_are_validated() {
    let e = env().await;
    let a = advertiser(&e, 10_000).await;
    let other = advertiser(&e, 0).await;
    let private = ready_video(&e, &a.who, "video", "private", "secret").await;
    let product_elsewhere =
        id_of(&create_product(&e, &other.who, other.store, "Theirs", 100).await);
    let my_product = id_of(&create_product(&e, &a.who, a.store, "Mine", 100).await);

    let base = campaign_body(&a, 500);
    let with = |patch: Value| {
        let mut b = base.clone();
        for (k, v) in patch.as_object().unwrap() {
            b[k] = v.clone();
        }
        b
    };
    let creative = |v: Value| json!([v]);
    let six: Vec<Value> = (0..6)
        .map(|_| json!({ "video_id": a.video, "headline": "h", "cta": "shop_now" }))
        .collect();
    let cases: Vec<(Value, StatusCode)> = vec![
        (with(json!({ "name": "" })), StatusCode::BAD_REQUEST),
        (
            with(json!({ "objective": "installs" })),
            StatusCode::BAD_REQUEST,
        ),
        (
            with(json!({ "daily_budget": 600 })),
            StatusCode::BAD_REQUEST,
        ),
        (with(json!({ "total_budget": 0 })), StatusCode::BAD_REQUEST),
        (
            with(json!({ "ends_at": "2000-01-01T00:00:00Z" })),
            StatusCode::BAD_REQUEST,
        ),
        (
            with(json!({ "placements": ["stories"] })),
            StatusCode::BAD_REQUEST,
        ),
        (with(json!({ "creatives": [] })), StatusCode::BAD_REQUEST),
        (with(json!({ "creatives": six })), StatusCode::BAD_REQUEST),
        (
            with(json!({ "store_id": other.store })),
            StatusCode::NOT_FOUND,
        ),
        (
            with(
                json!({ "creatives": creative(json!({ "video_id": other.video, "headline": "h", "cta": "shop_now" })) }),
            ),
            StatusCode::BAD_REQUEST,
        ),
        (
            with(
                json!({ "creatives": creative(json!({ "video_id": private, "headline": "h", "cta": "shop_now" })) }),
            ),
            StatusCode::BAD_REQUEST,
        ),
        (
            with(
                json!({ "creatives": creative(json!({ "video_id": a.video, "headline": "h", "cta": "shop_now", "product_id": product_elsewhere })) }),
            ),
            StatusCode::BAD_REQUEST,
        ),
        (
            with(
                json!({ "creatives": creative(json!({ "video_id": a.video, "headline": "h", "cta": "free_money" })) }),
            ),
            StatusCode::BAD_REQUEST,
        ),
    ];
    for (body, want) in cases {
        let (s, res) = e
            .post("/api/v1/ads/campaigns", a.who.auth(), body.clone())
            .await;
        assert_eq!(s, want, "{body} -> {res}");
    }
    assert_eq!(
        balance(&e, &a.who).await,
        10_000,
        "failed creates escrow nothing"
    );

    // A post creative with a product from the same store works.
    let post = post_row(&e, &a.who, "flat lay").await;
    let (s, c) = e
        .post(
            "/api/v1/ads/campaigns",
            a.who.auth(),
            with(
                json!({ "creatives": creative(json!({ "post_id": post, "headline": "Shop the look", "cta": "shop_now", "product_id": my_product })) }),
            ),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    assert_eq!(c["creatives"][0]["kind"], "post");
    assert_eq!(c["creatives"][0]["product_id"], my_product.to_string());
    e.finish().await;
}

#[tokio::test]
async fn owner_pauses_resumes_and_edits_a_campaign() {
    let e = env().await;
    let a = advertiser(&e, 1_000).await;
    let other = advertiser(&e, 0).await;
    let id = id_of(&create_campaign(&e, &a, 500).await);
    let uri = format!("/api/v1/ads/campaigns/{id}");

    let (s, c) = patch(&e, &uri, &a.who, json!({ "status": "paused" })).await;
    assert_eq!(s, StatusCode::OK, "{c}");
    assert_eq!(c["delivery"], "paused");
    let (s, c) = patch(
        &e,
        &uri,
        &a.who,
        json!({ "status": "active", "name": "Relaunch", "daily_budget": 50 }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(c["name"], "Relaunch");
    assert_eq!(c["daily_budget"], 50);
    assert_eq!(c["delivery"], "serving");

    for bad in [
        json!({ "status": "archived" }),
        json!({ "daily_budget": 501 }),
        json!({ "daily_budget": 0 }),
        json!({ "ends_at": "2000-01-01T00:00:00Z" }),
        json!({ "name": "   " }),
    ] {
        let (s, _) = patch(&e, &uri, &a.who, bad.clone()).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (s, _) = patch(&e, &uri, &other.who, json!({ "status": "paused" })).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e.get(&uri, other.who.auth()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn archiving_refunds_unspent_credits_exactly_once() {
    let e = env().await;
    let a = advertiser(&e, 1_000).await;
    let id = id_of(&create_campaign(&e, &a, 600).await);
    // Pretend 150 credits were spent.
    sqlx::query("UPDATE campaigns SET spent_total = 150 WHERE id = $1")
        .bind(id)
        .execute(&e.pool)
        .await
        .unwrap();

    let uri = format!("/api/v1/ads/campaigns/{id}");
    let (s, _) = delete(&e, &uri, &a.who).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = delete(&e, &uri, &a.who).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(balance(&e, &a.who).await, 400 + 450);

    let c = e.get_ok(&uri, a.who.auth()).await;
    assert_eq!(c["status"], "archived");
    assert_eq!(c["delivery"], "archived");
    let (s, _) = patch(&e, &uri, &a.who, json!({ "status": "active" })).await;
    assert_eq!(s, StatusCode::CONFLICT, "archived campaigns are final");

    let reasons: Vec<(String, i64)> = sqlx::query_as(
        "SELECT reason, amount FROM ad_credit_entries WHERE user_id = $1 ORDER BY created_at, id",
    )
    .bind(a.who.id)
    .fetch_all(&e.pool)
    .await
    .unwrap();
    assert_eq!(
        reasons,
        vec![
            ("grant".into(), 1_000),
            ("escrow".into(), -600),
            ("refund".into(), 450)
        ]
    );
    e.finish().await;
}

#[tokio::test]
async fn archiving_a_store_archives_and_refunds_its_campaigns() {
    let e = env().await;
    let a = advertiser(&e, 1_000).await;
    let id = id_of(&create_campaign(&e, &a, 300).await);
    let (s, _) = delete(&e, &format!("/api/v1/stores/{}", a.store), &a.who).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert_eq!(balance(&e, &a.who).await, 1_000);
    let c = e
        .get_ok(&format!("/api/v1/ads/campaigns/{id}"), a.who.auth())
        .await;
    assert_eq!(c["status"], "archived");
    let (s, _) = e
        .post(
            "/api/v1/ads/campaigns",
            a.who.auth(),
            campaign_body(&a, 100),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "no campaigns for archived stores");
    e.finish().await;
}

#[tokio::test]
async fn campaign_list_is_own_only_and_paginated() {
    let e = env().await;
    let a = advertiser(&e, 10_000).await;
    let other = advertiser(&e, 1_000).await;
    create_campaign(&e, &other, 100).await;
    let mut made = Vec::new();
    for _ in 0..3 {
        made.push(id_of(&create_campaign(&e, &a, 100).await));
    }
    made.reverse();
    let p1 = e
        .get_ok("/api/v1/ads/campaigns?limit=2", a.who.auth())
        .await;
    let cursor = p1["next_cursor"].as_str().unwrap();
    let p2 = e
        .get_ok(
            &format!("/api/v1/ads/campaigns?limit=2&cursor={cursor}"),
            a.who.auth(),
        )
        .await;
    let mut seen = ids(&p1);
    seen.extend(ids(&p2));
    assert_eq!(seen, made);
    assert!(p2["next_cursor"].is_null());
    e.finish().await;
}

#[tokio::test]
async fn creatives_can_be_added_and_deactivated_up_to_the_cap() {
    let e = env().await;
    let a = advertiser(&e, 1_000).await;
    let other = advertiser(&e, 0).await;
    let c = create_campaign(&e, &a, 100).await;
    let id = id_of(&c);
    let first = id_of(&c["creatives"][0]);
    let reel = ready_video(&e, &a.who, "reel", "public", "R").await;
    let uri = format!("/api/v1/ads/campaigns/{id}/creatives");
    let body = json!({ "video_id": reel, "headline": "Watch", "cta": "watch_more" });

    for _ in 0..4 {
        let (s, cr) = e.post(&uri, a.who.auth(), body.clone()).await;
        assert_eq!(s, StatusCode::CREATED, "{cr}");
        assert_eq!(cr["kind"], "reel");
    }
    let (s, _) = e.post(&uri, a.who.auth(), body.clone()).await;
    assert_eq!(s, StatusCode::CONFLICT, "5 active creatives max");
    let (s, _) = e.post(&uri, other.who.auth(), body.clone()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, _) = delete(&e, &format!("/api/v1/ads/creatives/{first}"), &other.who).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = delete(&e, &format!("/api/v1/ads/creatives/{first}"), &a.who).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = e.post(&uri, a.who.auth(), body).await;
    assert_eq!(s, StatusCode::CREATED, "room again after deactivating one");
    let c = e
        .get_ok(&format!("/api/v1/ads/campaigns/{id}"), a.who.auth())
        .await;
    let active = c["creatives"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["active"] == true)
        .count();
    assert_eq!(active, 5);
    e.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_campaigns_cannot_overdraw_credits() {
    let e = std::sync::Arc::new(env().await);
    let a = std::sync::Arc::new(advertiser(&e, 1_000).await);
    let tasks: Vec<_> = (0..5)
        .map(|_| {
            let (e, a) = (e.clone(), a.clone());
            tokio::spawn(async move {
                e.post(
                    "/api/v1/ads/campaigns",
                    a.who.auth(),
                    campaign_body(&a, 400),
                )
                .await
                .0
            })
        })
        .collect();
    let mut created = 0;
    for t in tasks {
        if t.await.unwrap() == StatusCode::CREATED {
            created += 1;
        }
    }
    assert_eq!(created, 2);
    assert_eq!(balance(&e, &a.who).await, 200);
    drop(a);
    std::sync::Arc::try_unwrap(e).ok().unwrap().finish().await;
}
