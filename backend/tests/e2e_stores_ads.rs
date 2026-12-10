//! End-to-end: a creator uploads a reel (real transcode), opens a store with
//! an uploaded logo and product image, tags the product on the reel, buys
//! nothing (test credits only) and runs a clicks campaign; a viewer sees the
//! sponsored reel, taps it, and the creator's spend, stats, pause, archive
//! refund and store archive all line up.
//!
//! Run with: `cargo test --test e2e_stores_ads`

mod common;

use axum::http::{Method, StatusCode};
use common::commerce::{delete, id_of, patch, put, ready_video};
use common::harness::{E2e, Session};
use common::media::Asset;
use serde_json::{json, Value};
use uuid::Uuid;

/// `POST /stores/uploads` then PUT a mock JPEG; returns the storage key.
async fn upload_image(e: &E2e, who: &Session, variant: u8) -> String {
    let (s, up) = e
        .post(
            "/api/v1/stores/uploads",
            who.auth(),
            json!({ "content_type": "image/jpeg" }),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{up}");
    let bytes = e.media.bytes(Asset::PostImage { variant }).unwrap();
    let res = e
        .raw(
            Method::PUT,
            &E2e::media_path(up["url"].as_str().unwrap()),
            None,
            Some("image/jpeg"),
            bytes,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    up["key"].as_str().unwrap().to_string()
}

fn sponsored(page: &Value) -> Option<&Value> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i.get("sponsored").is_some())
}

#[tokio::test]
async fn creator_sells_and_advertises_viewer_clicks_through() {
    let media = require_ffmpeg!();
    let e = E2e::with_config(media, |c| c.ads.test_grants = true).await;
    let creator = e.signup(&E2e::username("maker")).await;
    let viewer = e.signup(&E2e::username("fan")).await;

    // --- a real reel -----------------------------------------------------
    let reel = e
        .upload(
            &creator,
            "reel",
            "Throwing a mug",
            Asset::Reel { variant: 0 },
            Some("public"),
        )
        .await;
    e.drain_jobs().await;
    let video = e
        .get_ok(&format!("/api/v1/videos/{reel}"), creator.auth())
        .await;
    assert_eq!(video["status"], "ready", "{video}");

    // --- store, product with an uploaded image ---------------------------
    let logo = upload_image(&e, &creator, 1).await;
    let (s, store) = e
        .post(
            "/api/v1/stores",
            creator.auth(),
            json!({ "name": "Clay & Kiln", "description": "Stoneware", "logo_key": logo }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{store}");
    assert!(store["logo_url"].is_string());
    let store_id = id_of(&store);
    let image = upload_image(&e, &creator, 2).await;
    let (s, product) = e
        .post(
            &format!("/api/v1/stores/{store_id}/products"),
            creator.auth(),
            json!({
                "title": "Speckled mug",
                "price_minor": 89_900,
                "image_keys": [image],
                "external_url": "https://shop.example.test/p/mug",
                "stock": 12
            }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{product}");
    assert!(product["images"][0]["image_variants"]["thumb_url"].is_string());
    let product_id = id_of(&product);

    // --- tag the product 1.2 s into the reel; anyone can read the tags ----
    let (s, tags) = put(
        &e,
        &format!("/api/v1/videos/{reel}/products"),
        &creator,
        json!({ "tags": [{ "product_id": product_id, "timecode_ms": 1200 }] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK, "{tags}");
    let public = e
        .get_ok(&format!("/api/v1/videos/{reel}/products"), None)
        .await;
    assert_eq!(public["items"][0]["product"]["title"], "Speckled mug");
    assert_eq!(public["items"][0]["timecode_ms"], 1200);

    // --- test credits and a clicks campaign ------------------------------
    let (s, _) = e
        .post(
            "/api/v1/ads/credits/grant",
            creator.auth(),
            json!({ "amount": 1_000 }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, campaign) = e
        .post(
            "/api/v1/ads/campaigns",
            creator.auth(),
            json!({
                "store_id": store_id,
                "name": "Mug launch",
                "objective": "clicks",
                "daily_budget": 100,
                "total_budget": 500,
                "placements": ["reels"],
                "creatives": [{
                    "video_id": reel, "headline": "Meet the speckled mug",
                    "cta": "shop_now", "product_id": product_id
                }]
            }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{campaign}");
    let campaign_id = id_of(&campaign);
    let credits = e.get_ok("/api/v1/ads/credits", creator.auth()).await;
    assert_eq!(credits["balance"], 500);

    // --- the viewer scrolls reels and taps the ad ------------------------
    let other = e.signup(&E2e::username("other")).await;
    for i in 0..3 {
        ready_video(&e, &other, "reel", "public", &format!("other {i}")).await;
    }
    let page = e.get_ok("/api/v1/reels?limit=3", viewer.auth()).await;
    let ad = sponsored(&page).expect("a sponsored reel").clone();
    assert_eq!(ad["id"], reel.to_string());
    assert_eq!(ad["sponsored"]["label"], "Sponsored");
    assert_eq!(ad["sponsored"]["product"]["price_minor"], 89_900);
    let serve: Uuid = ad["sponsored"]["serve_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let (s, imp) = e
        .post(
            &format!("/api/v1/ads/serves/{serve}/impression"),
            viewer.auth(),
            json!({}),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(imp["charged"], 0, "clicks campaigns do not pay for views");
    let (_, click) = e
        .post(
            &format!("/api/v1/ads/serves/{serve}/click"),
            viewer.auth(),
            json!({}),
        )
        .await;
    assert_eq!(click["charged"], 10);
    assert_eq!(
        click["destination"]["url"],
        "https://shop.example.test/p/mug"
    );
    let (_, again) = e
        .post(
            &format!("/api/v1/ads/serves/{serve}/click"),
            viewer.auth(),
            json!({}),
        )
        .await;
    assert_eq!(again["recorded"], false);

    // --- the creator's dashboard -----------------------------------------
    let c = e
        .get_ok(
            &format!("/api/v1/ads/campaigns/{campaign_id}"),
            creator.auth(),
        )
        .await;
    assert_eq!(c["spent_total"], 10);
    assert_eq!(c["delivery"], "serving");
    let stats = e
        .get_ok(
            &format!("/api/v1/ads/campaigns/{campaign_id}/stats?range=7d"),
            creator.auth(),
        )
        .await;
    assert_eq!(stats["totals"]["impressions"], 1);
    assert_eq!(stats["totals"]["clicks"], 1);
    assert_eq!(stats["totals"]["spend"], 10);

    // --- pause, archive with refund, archive the store -------------------
    let uri = format!("/api/v1/ads/campaigns/{campaign_id}");
    let (s, _) = patch(&e, &uri, &creator, json!({ "status": "paused" })).await;
    assert_eq!(s, StatusCode::OK);
    let fresh = e.signup(&E2e::username("fresh")).await;
    let page = e.get_ok("/api/v1/reels?limit=3", fresh.auth()).await;
    assert!(sponsored(&page).is_none(), "paused campaigns do not serve");
    let (s, _) = delete(&e, &uri, &creator).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let credits = e.get_ok("/api/v1/ads/credits", creator.auth()).await;
    assert_eq!(credits["balance"], 990, "500 escrow − 10 spent refunded");

    let (s, _) = delete(&e, &format!("/api/v1/stores/{store_id}"), &creator).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = e
        .get(&format!("/api/v1/stores/{store_id}"), viewer.auth())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e
        .get(&format!("/api/v1/products/{product_id}"), viewer.auth())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}
