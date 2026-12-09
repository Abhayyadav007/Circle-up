//! Integration tests for the `ads` slice, part 2: sponsored items in
//! `/feed`, `/reels` and `/videos`, frequency cap, pacing, targeting,
//! impression/click tracking, spend and per-campaign stats.
//!
//! Run with: `cargo test --test ads_serving`

mod common;

use std::sync::Arc;

use axum::http::StatusCode;
use common::commerce::{create_product, create_store, id_of, patch, post_row, ready_video};
use common::harness::{E2e, Session};
use serde_json::{json, Value};
use uuid::Uuid;

async fn env_with(adjust: impl FnOnce(&mut circleup_backend::core::config::Config)) -> E2e {
    let media = common::media::MockMedia::locate().expect("ffmpeg needed by the harness");
    E2e::with_config(media, |c| {
        c.ads.test_grants = true;
        c.ads.pacing = false;
        adjust(c);
    })
    .await
}

async fn env() -> E2e {
    env_with(|_| {}).await
}

struct Ad {
    owner: Session,
    store: Uuid,
    campaign: Uuid,
}

/// An advertiser running one campaign. `content` is (`video_id`|`post_id`, id).
async fn run_ad(e: &E2e, objective: &str, total: i64, daily: i64, extra: Value) -> Ad {
    let owner = e.signup(&E2e::username("adv")).await;
    let store = id_of(&create_store(e, &owner, "Clay & Co").await);
    let (s, _) = e
        .post(
            "/api/v1/ads/credits/grant",
            owner.auth(),
            json!({ "amount": 10_000 }),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let mut body = json!({
        "store_id": store,
        "name": "Promo",
        "objective": objective,
        "daily_budget": daily,
        "total_budget": total,
    });
    let mut creative = json!({ "headline": "Hand-thrown mugs", "cta": "shop_now" });
    let extra = extra.as_object().cloned().unwrap_or_default();
    let mut has_content = false;
    for (k, v) in extra {
        match k.as_str() {
            "video" => {
                let id = promoted_video(e, &owner, v.as_str().unwrap()).await;
                creative["video_id"] = json!(id);
                has_content = true;
            }
            "post" => {
                let id = post_row(e, &owner, "New glaze drop").await;
                creative["post_id"] = json!(id);
                has_content = true;
            }
            "product" => {
                let p = id_of(&create_product(e, &owner, store, "Mug", 129_900).await);
                creative["product_id"] = json!(p);
            }
            _ => body[k] = v,
        }
    }
    if !has_content {
        let id = promoted_video(e, &owner, "reel").await;
        creative["video_id"] = json!(id);
    }
    body["creatives"] = json!([creative]);
    let (s, c) = e.post("/api/v1/ads/campaigns", owner.auth(), body).await;
    assert_eq!(s, StatusCode::CREATED, "{c}");
    Ad {
        owner,
        store,
        campaign: id_of(&c),
    }
}

/// The promoted video is a day old, so it sits below the organic items: an ad
/// is never a repeat of a card already on the page.
async fn promoted_video(e: &E2e, owner: &Session, kind: &str) -> Uuid {
    let id = ready_video(e, owner, kind, "public", "Studio tour").await;
    sqlx::query("UPDATE videos SET published_at = now() - interval '1 day' WHERE id = $1")
        .bind(id)
        .execute(&e.pool)
        .await
        .unwrap();
    id
}

/// `n` organic public items of `kind` by a fresh creator.
async fn organic(e: &E2e, kind: &str, n: usize) -> Vec<Uuid> {
    let creator = e.signup(&E2e::username("org")).await;
    let mut ids = Vec::new();
    for i in 0..n {
        ids.push(ready_video(e, &creator, kind, "public", &format!("organic {i}")).await);
    }
    ids.reverse();
    ids
}

fn sponsored(page: &Value) -> Vec<&Value> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i.get("sponsored").is_some())
        .collect()
}

fn organic_ids(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i.get("sponsored").is_none())
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

async fn serve_of(e: &E2e, viewer: &Session, uri: &str) -> Option<Uuid> {
    let page = e.get_ok(uri, viewer.auth()).await;
    sponsored(&page).first().map(|i| {
        i["sponsored"]["serve_id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap()
    })
}

async fn event(e: &E2e, who: &Session, serve: Uuid, kind: &str) -> (StatusCode, Value) {
    e.post(
        &format!("/api/v1/ads/serves/{serve}/{kind}"),
        who.auth(),
        json!({}),
    )
    .await
}

async fn campaign(e: &E2e, ad: &Ad) -> Value {
    e.get_ok(
        &format!("/api/v1/ads/campaigns/{}", ad.campaign),
        ad.owner.auth(),
    )
    .await
}

#[tokio::test]
async fn reels_get_one_sponsored_reel_at_slot_three_for_signed_in_viewers() {
    let e = env().await;
    let organic = organic(&e, "reel", 5).await;
    let ad = run_ad(
        &e,
        "views",
        100,
        100,
        json!({ "video": "reel", "product": true }),
    )
    .await;
    let viewer = e.signup(&E2e::username("v")).await;

    let page = e.get_ok("/api/v1/reels?limit=5", viewer.auth()).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 6, "5 organic + 1 sponsored");
    let ad_item = &items[3];
    let s = &ad_item["sponsored"];
    assert_eq!(ad_item["kind"], "reel");
    assert_eq!(s["label"], "Sponsored");
    assert_eq!(s["campaign_id"], ad.campaign.to_string());
    assert_eq!(s["headline"], "Hand-thrown mugs");
    assert_eq!(s["cta"], "shop_now");
    assert_eq!(s["store"]["id"], ad.store.to_string());
    assert_eq!(s["store"]["name"], "Clay & Co");
    assert_eq!(s["product"]["title"], "Mug");
    assert_eq!(s["product"]["price_minor"], 129_900);
    assert_eq!(s["product"]["currency"], "INR");
    assert!(s["serve_id"].is_string());
    let ids: Vec<String> = organic.iter().map(Uuid::to_string).collect();
    assert_eq!(organic_ids(&page), ids, "organic order is untouched");

    // Signed out and the advertiser themself: no ads.
    let anon = e.get_ok("/api/v1/reels?limit=5", None).await;
    assert!(sponsored(&anon).is_empty());
    assert_eq!(
        anon["next_cursor"], page["next_cursor"],
        "cursor unaffected"
    );
    let own = e.get_ok("/api/v1/reels?limit=5", ad.owner.auth()).await;
    assert!(sponsored(&own).is_empty());
    // A reel creative never shows on /videos.
    organic_videos(&e).await;
    let videos = e.get_ok("/api/v1/videos", viewer.auth()).await;
    assert!(sponsored(&videos).is_empty());
    e.finish().await;
}

async fn organic_videos(e: &E2e) {
    organic(e, "video", 2).await;
}

#[tokio::test]
async fn short_pages_get_the_ad_at_the_end_and_search_gets_none() {
    let e = env().await;
    organic(&e, "video", 2).await;
    run_ad(&e, "views", 100, 100, json!({ "video": "video" })).await;
    let viewer = e.signup(&E2e::username("v")).await;

    let page = e.get_ok("/api/v1/videos?limit=2", viewer.auth()).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 3);
    assert!(items[2].get("sponsored").is_some());
    // The promoted video is already on a full page: it is not repeated.
    let full = e.get_ok("/api/v1/videos", viewer.auth()).await;
    assert_eq!(full["items"].as_array().unwrap().len(), 3);
    assert!(sponsored(&full).is_empty());
    let search = e.get_ok("/api/v1/videos?q=organic", viewer.auth()).await;
    assert!(sponsored(&search).is_empty(), "no ads in search");
    e.finish().await;
}

#[tokio::test]
async fn home_feed_mixes_in_a_sponsored_post() {
    let e = env().await;
    let viewer = e.signup(&E2e::username("v")).await;
    for i in 0..4 {
        post_row(&e, &viewer, &format!("my post {i}")).await;
    }
    run_ad(
        &e,
        "views",
        100,
        100,
        json!({ "post": true, "placements": ["feed"] }),
    )
    .await;
    let page = e.get_ok("/api/v1/feed", viewer.auth()).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 5);
    assert_eq!(items[3]["kind"], "post");
    assert_eq!(items[3]["caption"], "New glaze drop");
    assert_eq!(items[3]["sponsored"]["label"], "Sponsored");
    // feed-only campaign stays out of reels.
    organic(&e, "reel", 2).await;
    let reels = e.get_ok("/api/v1/reels", viewer.auth()).await;
    assert!(sponsored(&reels).is_empty());
    e.finish().await;
}

#[tokio::test]
async fn frequency_cap_limits_serves_per_viewer_per_day() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    run_ad(&e, "views", 1_000, 1_000, json!({})).await;
    let viewer = e.signup(&E2e::username("v")).await;
    let mut served = 0;
    for _ in 0..5 {
        if serve_of(&e, &viewer, "/api/v1/reels?limit=3")
            .await
            .is_some()
        {
            served += 1;
        }
    }
    assert_eq!(served, 3, "ADS_FREQUENCY_CAP default 3");
    let other = e.signup(&E2e::username("w")).await;
    assert!(serve_of(&e, &other, "/api/v1/reels?limit=3")
        .await
        .is_some());
    // Serves older than 24 h no longer count.
    sqlx::query(
        "UPDATE ad_serves SET created_at = now() - interval '25 hours' WHERE viewer_id = $1",
    )
    .bind(viewer.id)
    .execute(&e.pool)
    .await
    .unwrap();
    assert!(serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .is_some());
    e.finish().await;
}

#[tokio::test]
async fn impressions_charge_views_campaigns_once_per_serve() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    let ad = run_ad(&e, "views", 100, 50, json!({})).await;
    let viewer = e.signup(&E2e::username("v")).await;
    let stranger = e.signup(&E2e::username("s")).await;
    let serve = serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .unwrap();

    let (s, _) = event(&e, &stranger, serve, "impression").await;
    assert_eq!(s, StatusCode::NOT_FOUND, "only the served viewer");
    let (s, _) = e
        .post(
            &format!("/api/v1/ads/serves/{serve}/impression"),
            None,
            json!({}),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = event(&e, &viewer, Uuid::new_v4(), "impression").await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let (s, r) = event(&e, &viewer, serve, "impression").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["recorded"], true);
    assert_eq!(r["charged"], 1);
    let (_, r) = event(&e, &viewer, serve, "impression").await;
    assert_eq!(r["recorded"], false, "deduped");
    assert_eq!(r["charged"], 0);
    let (_, r) = event(&e, &viewer, serve, "click").await;
    assert_eq!(r["recorded"], true);
    assert_eq!(r["charged"], 0, "views campaigns do not pay for clicks");

    let c = campaign(&e, &ad).await;
    assert_eq!(c["spent_total"], 1);
    assert_eq!(c["spent_today"], 1);
    let stats = e
        .get_ok(
            &format!("/api/v1/ads/campaigns/{}/stats", ad.campaign),
            ad.owner.auth(),
        )
        .await;
    assert_eq!(stats["range"], "7d");
    assert_eq!(stats["days"].as_array().unwrap().len(), 7);
    let today = stats["days"].as_array().unwrap().last().unwrap();
    assert_eq!(today["impressions"], 1);
    assert_eq!(today["clicks"], 1);
    assert_eq!(today["spend"], 1);
    assert_eq!(stats["totals"]["ctr"], 1.0);
    e.finish().await;
}

#[tokio::test]
async fn clicks_campaigns_pay_per_click_and_return_the_destination() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    let ad = run_ad(&e, "clicks", 100, 100, json!({ "product": true })).await;
    let viewer = e.signup(&E2e::username("v")).await;
    let serve = serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .unwrap();

    let (s, r) = event(&e, &viewer, serve, "click").await;
    assert_eq!(s, StatusCode::OK, "{r}");
    assert_eq!(r["charged"], 10);
    assert_eq!(r["destination"]["url"], "https://shop.example.test/item");
    let (_, r) = event(&e, &viewer, serve, "impression").await;
    assert_eq!(
        r["recorded"], false,
        "a click records the missing impression"
    );
    let (_, r) = event(&e, &viewer, serve, "click").await;
    assert_eq!(r["charged"], 0);
    let c = campaign(&e, &ad).await;
    assert_eq!(c["spent_total"], 10);
    let kinds: i64 = sqlx::query_scalar("SELECT count(*) FROM ad_events WHERE serve_id = $1")
        .bind(serve)
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(kinds, 2);
    e.finish().await;
}

#[tokio::test]
async fn events_outside_the_window_are_rejected() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    run_ad(&e, "views", 100, 100, json!({})).await;
    let viewer = e.signup(&E2e::username("v")).await;
    let serve = serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .unwrap();
    sqlx::query("UPDATE ad_serves SET created_at = now() - interval '2 hours' WHERE id = $1")
        .bind(serve)
        .execute(&e.pool)
        .await
        .unwrap();
    let (s, _) = event(&e, &viewer, serve, "impression").await;
    assert_eq!(s, StatusCode::CONFLICT);
    e.finish().await;
}

#[tokio::test]
async fn exhausted_budgets_stop_serving_and_never_overspend() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    let ad = run_ad(&e, "views", 1, 1, json!({})).await;
    let a = e.signup(&E2e::username("a")).await;
    let b = e.signup(&E2e::username("b")).await;
    // Both are served while one credit is left...
    let sa = serve_of(&e, &a, "/api/v1/reels?limit=3").await.unwrap();
    let sb = serve_of(&e, &b, "/api/v1/reels?limit=3").await.unwrap();
    // ...but only one impression can be paid for.
    let (_, ra) = event(&e, &a, sa, "impression").await;
    let (_, rb) = event(&e, &b, sb, "impression").await;
    assert_eq!(
        ra["charged"].as_i64().unwrap() + rb["charged"].as_i64().unwrap(),
        1
    );
    assert_eq!(rb["recorded"], true, "still counted, just free");
    let c = campaign(&e, &ad).await;
    assert_eq!(c["spent_total"], 1);
    assert_eq!(c["delivery"], "exhausted");
    let late = e.signup(&E2e::username("c")).await;
    assert!(serve_of(&e, &late, "/api/v1/reels?limit=3").await.is_none());
    e.finish().await;
}

#[tokio::test]
async fn paused_archived_ended_and_store_archived_campaigns_do_not_serve() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    let viewer = e.signup(&E2e::username("v")).await;

    let ad = run_ad(&e, "views", 100, 100, json!({})).await;
    let uri = format!("/api/v1/ads/campaigns/{}", ad.campaign);
    patch(&e, &uri, &ad.owner, json!({ "status": "paused" })).await;
    assert!(serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .is_none());
    patch(&e, &uri, &ad.owner, json!({ "status": "active" })).await;
    let serve = serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .unwrap();

    sqlx::query("UPDATE campaigns SET starts_at = now() - interval '2 days', ends_at = now() - interval '1 second' WHERE id = $1")
        .bind(ad.campaign)
        .execute(&e.pool)
        .await
        .unwrap();
    assert!(serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .is_none());
    sqlx::query("UPDATE campaigns SET ends_at = NULL WHERE id = $1")
        .bind(ad.campaign)
        .execute(&e.pool)
        .await
        .unwrap();

    common::commerce::delete(&e, &format!("/api/v1/stores/{}", ad.store), &ad.owner).await;
    assert!(serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .is_none());
    // An event on a serve from before the archive is recorded but free.
    let (s, r) = event(&e, &viewer, serve, "impression").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(r["charged"], 0);
    e.finish().await;
}

#[tokio::test]
async fn keywords_target_viewers_by_recent_interests() {
    let e = env().await;
    organic(&e, "reel", 3).await;
    let creator = e.signup(&E2e::username("cr")).await;
    let pottery = ready_video(&e, &creator, "video", "public", "Pottery basics").await;
    run_ad(&e, "views", 100, 100, json!({ "keywords": ["Pottery"] })).await;

    let fan = e.signup(&E2e::username("fan")).await;
    assert!(e.like_video(&fan, pottery).await.is_success());
    let other = e.signup(&E2e::username("oth")).await;
    assert!(serve_of(&e, &fan, "/api/v1/reels?limit=3").await.is_some());
    assert!(serve_of(&e, &other, "/api/v1/reels?limit=3")
        .await
        .is_none());
    e.finish().await;
}

#[tokio::test]
async fn pacing_holds_back_spend_early_in_the_day() {
    let e = env_with(|c| {
        c.ads.pacing = true;
        c.ads.day_fraction_override = Some(0.0);
    })
    .await;
    organic(&e, "reel", 3).await;
    let ad = run_ad(&e, "views", 100, 8, json!({})).await;
    let viewer = e.signup(&E2e::username("v")).await;
    // First unit of the day is always allowed.
    assert!(serve_of(&e, &viewer, "/api/v1/reels?limit=3")
        .await
        .is_some());
    // 25 % of 8 = 2 credits allowed at 00:00; 2 already spent → hold.
    sqlx::query(
        "INSERT INTO campaign_daily_stats (campaign_id, day, spend) VALUES ($1, (now() AT TIME ZONE 'UTC')::date, 2)",
    )
    .bind(ad.campaign)
    .execute(&e.pool)
    .await
    .unwrap();
    let other = e.signup(&E2e::username("w")).await;
    assert!(serve_of(&e, &other, "/api/v1/reels?limit=3")
        .await
        .is_none());
    sqlx::query("UPDATE campaign_daily_stats SET spend = 1 WHERE campaign_id = $1")
        .bind(ad.campaign)
        .execute(&e.pool)
        .await
        .unwrap();
    assert!(serve_of(&e, &other, "/api/v1/reels?limit=3")
        .await
        .is_some());
    e.finish().await;
}

#[tokio::test]
async fn stats_are_owner_only_and_bounded() {
    let e = env().await;
    let ad = run_ad(&e, "views", 100, 100, json!({})).await;
    let stranger = e.signup(&E2e::username("s")).await;
    let uri = format!("/api/v1/ads/campaigns/{}/stats", ad.campaign);
    let (s, _) = e.get(&uri, stranger.auth()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e.get(&format!("{uri}?range=365d"), ad.owner.auth()).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let s28 = e.get_ok(&format!("{uri}?range=28d"), ad.owner.auth()).await;
    assert_eq!(s28["days"].as_array().unwrap().len(), 28);
    assert_eq!(s28["totals"]["ctr"], 0.0);
    e.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_impressions_never_overspend() {
    let e = Arc::new(env().await);
    organic(&e, "reel", 3).await;
    let ad = run_ad(&e, "views", 3, 3, json!({})).await;
    let mut served = Vec::new();
    for i in 0..16 {
        let v = e.signup(&E2e::username(&format!("c{i}"))).await;
        if let Some(s) = serve_of(&e, &v, "/api/v1/reels?limit=3").await {
            served.push((v, s));
        }
    }
    assert!(served.len() >= 3);
    let tasks: Vec<_> = served
        .into_iter()
        .map(|(v, s)| {
            let e = e.clone();
            tokio::spawn(async move {
                event(&e, &v, s, "impression").await.1["charged"]
                    .as_i64()
                    .unwrap()
            })
        })
        .collect();
    let mut total = 0;
    for t in tasks {
        total += t.await.unwrap();
    }
    assert_eq!(total, 3);
    let c = campaign(&e, &ad).await;
    assert_eq!(c["spent_total"], 3);
    Arc::try_unwrap(e).ok().unwrap().finish().await;
}
