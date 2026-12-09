//! Integration tests for `product_tags`: products tagged on videos, reels and
//! posts, through the real router against a private Postgres schema.
//!
//! Run with: `cargo test --test product_tags`

mod common;

use axum::http::StatusCode;
use common::commerce::{
    create_product, create_store, delete, id_of, patch, post_row, put, ready_video,
};
use common::harness::E2e;
use serde_json::{json, Value};
use uuid::Uuid;

async fn env() -> E2e {
    let media = common::media::MockMedia::locate().expect("ffmpeg needed by the harness");
    E2e::new(media).await
}

fn product_ids(list: &Value) -> Vec<Uuid> {
    list["items"]
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {list}"))
        .iter()
        .map(|t| t["product"]["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

#[tokio::test]
async fn creator_tags_own_products_on_a_video_with_timecodes() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let viewer = e.signup(&E2e::username("vie")).await;
    let store = id_of(&create_store(&e, &creator, "Gear").await);
    let mic = id_of(&create_product(&e, &creator, store, "Mic", 299_900).await);
    let cam = id_of(&create_product(&e, &creator, store, "Camera", 4_999_900).await);
    let video = ready_video(&e, &creator, "video", "public", "My setup").await;

    let (status, body) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [
            { "product_id": cam, "timecode_ms": 30_000 },
            { "product_id": mic, "timecode_ms": 5_000 }
        ]}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        product_ids(&body),
        vec![cam, mic],
        "order is the order given"
    );

    let list = e
        .get_ok(&format!("/api/v1/videos/{video}/products"), viewer.auth())
        .await;
    assert_eq!(product_ids(&list), vec![cam, mic]);
    let first = &list["items"][0];
    assert_eq!(first["timecode_ms"], 30_000);
    assert_eq!(first["position"], 0);
    assert_eq!(first["product"]["price_minor"], 4_999_900);
    assert_eq!(first["product"]["currency"], "INR");
    assert_eq!(first["product"]["store"]["name"], "Gear");
    assert_eq!(
        first["product"]["external_url"],
        "https://shop.example.test/item"
    );

    // PUT replaces the whole set; an empty set clears it.
    let (status, body) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [{ "product_id": mic }] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(product_ids(&body), vec![mic]);
    assert_eq!(body["items"][0]["timecode_ms"], Value::Null);
    let (_, body) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [] }),
    )
    .await;
    assert_eq!(body["items"], json!([]));
    e.finish().await;
}

#[tokio::test]
async fn posts_and_reels_take_tags_but_posts_reject_timecodes() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let store = id_of(&create_store(&e, &creator, "Tees").await);
    let tee = id_of(&create_product(&e, &creator, store, "Tee", 79_900).await);
    let post = post_row(&e, &creator, "new drop").await;
    let reel = ready_video(&e, &creator, "reel", "public", "fit check").await;

    let (status, _) = put(
        &e,
        &format!("/api/v1/posts/{post}/products"),
        &creator,
        json!({ "tags": [{ "product_id": tee }] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let list = e
        .get_ok(&format!("/api/v1/posts/{post}/products"), None)
        .await;
    assert_eq!(product_ids(&list), vec![tee]);

    let (status, _) = put(
        &e,
        &format!("/api/v1/posts/{post}/products"),
        &creator,
        json!({ "tags": [{ "product_id": tee, "timecode_ms": 1 }] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = put(
        &e,
        &format!("/api/v1/videos/{reel}/products"),
        &creator,
        json!({ "tags": [{ "product_id": tee, "timecode_ms": 1_000 }] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    e.finish().await;
}

#[tokio::test]
async fn tag_sets_are_validated() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let store = id_of(&create_store(&e, &creator, "Many").await);
    let mut products = Vec::new();
    for i in 0..11 {
        products.push(id_of(
            &create_product(&e, &creator, store, &format!("P{i}"), 100).await,
        ));
    }
    let video = ready_video(&e, &creator, "video", "public", "haul").await; // 60 s
    let uri = format!("/api/v1/videos/{video}/products");

    let eleven: Vec<Value> = products
        .iter()
        .map(|p| json!({ "product_id": p }))
        .collect();
    for bad in [
        json!({ "tags": eleven }),
        json!({ "tags": [{ "product_id": products[0] }, { "product_id": products[0] }] }),
        json!({ "tags": [{ "product_id": products[0], "timecode_ms": -1 }] }),
        json!({ "tags": [{ "product_id": products[0], "timecode_ms": 60_001 }] }),
        json!({ "tags": [{ "product_id": Uuid::new_v4() }] }),
    ] {
        let (status, body) = put(&e, &uri, &creator, bad.clone()).await;
        assert!(
            status == StatusCode::BAD_REQUEST || status == StatusCode::NOT_FOUND,
            "{bad} -> {status} {body}"
        );
    }
    let list = e.get_ok(&uri, None).await;
    assert_eq!(list["items"], json!([]), "failed PUTs change nothing");
    e.finish().await;
}

#[tokio::test]
async fn only_the_content_owner_can_tag_and_only_their_own_products() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let other = e.signup(&E2e::username("oth")).await;
    let mine = id_of(&create_store(&e, &creator, "Mine").await);
    let theirs = id_of(&create_store(&e, &other, "Theirs").await);
    let my_product = id_of(&create_product(&e, &creator, mine, "Mine", 100).await);
    let their_product = id_of(&create_product(&e, &other, theirs, "Theirs", 100).await);
    let video = ready_video(&e, &creator, "video", "public", "v").await;
    let post = post_row(&e, &creator, "p").await;

    let (s, _) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &other,
        json!({ "tags": [{ "product_id": their_product }] }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "someone else's video");
    let (s, _) = put(
        &e,
        &format!("/api/v1/posts/{post}/products"),
        &other,
        json!({ "tags": [] }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "someone else's post");
    let (s, _) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [{ "product_id": their_product }] }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND, "someone else's product");
    let (s, _) = e
        .call(
            axum::http::Method::PUT,
            &format!("/api/v1/videos/{video}/products"),
            None,
            Some(json!({ "tags": [] })),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, _) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [{ "product_id": my_product }] }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    e.finish().await;
}

#[tokio::test]
async fn hidden_products_and_private_content_do_not_leak() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let viewer = e.signup(&E2e::username("vie")).await;
    let store = id_of(&create_store(&e, &creator, "Shop").await);
    let shown = id_of(&create_product(&e, &creator, store, "Shown", 100).await);
    let inactive = id_of(&create_product(&e, &creator, store, "Inactive", 100).await);
    let deleted = id_of(&create_product(&e, &creator, store, "Deleted", 100).await);
    let public = ready_video(&e, &creator, "video", "public", "pub").await;
    let private = ready_video(&e, &creator, "video", "private", "priv").await;
    for v in [public, private] {
        let (s, _) = put(
            &e,
            &format!("/api/v1/videos/{v}/products"),
            &creator,
            json!({ "tags": [{ "product_id": shown }, { "product_id": inactive }, { "product_id": deleted }] }),
        )
        .await;
        assert_eq!(s, StatusCode::OK);
    }
    patch(
        &e,
        &format!("/api/v1/products/{inactive}"),
        &creator,
        json!({ "active": false }),
    )
    .await;
    delete(&e, &format!("/api/v1/products/{deleted}"), &creator).await;

    let list = e
        .get_ok(&format!("/api/v1/videos/{public}/products"), viewer.auth())
        .await;
    assert_eq!(product_ids(&list), vec![shown]);
    let own = e
        .get_ok(&format!("/api/v1/videos/{public}/products"), creator.auth())
        .await;
    assert_eq!(
        product_ids(&own),
        vec![shown, inactive],
        "owner still sees inactive tags"
    );

    let (s, _) = e
        .get(&format!("/api/v1/videos/{private}/products"), viewer.auth())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e
        .get(&format!("/api/v1/videos/{private}/products"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Pausing the store hides every chip from viewers.
    patch(
        &e,
        &format!("/api/v1/stores/{store}"),
        &creator,
        json!({ "status": "paused" }),
    )
    .await;
    let list = e
        .get_ok(&format!("/api/v1/videos/{public}/products"), viewer.auth())
        .await;
    assert_eq!(list["items"], json!([]));
    e.finish().await;
}

#[tokio::test]
async fn archived_store_products_cannot_be_tagged_and_missing_content_404s() {
    let e = env().await;
    let creator = e.signup(&E2e::username("cre")).await;
    let store = id_of(&create_store(&e, &creator, "Old").await);
    let product = id_of(&create_product(&e, &creator, store, "Old", 100).await);
    delete(&e, &format!("/api/v1/stores/{store}"), &creator).await;
    let video = ready_video(&e, &creator, "video", "public", "v").await;

    let (s, _) = put(
        &e,
        &format!("/api/v1/videos/{video}/products"),
        &creator,
        json!({ "tags": [{ "product_id": product }] }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let missing = Uuid::new_v4();
    let (s, _) = e
        .get(&format!("/api/v1/videos/{missing}/products"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e
        .get(&format!("/api/v1/posts/{missing}/products"), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_puts_leave_one_consistent_set() {
    let e = std::sync::Arc::new(env().await);
    let creator = e.signup(&E2e::username("cre")).await;
    let store = id_of(&create_store(&e, &creator, "Race").await);
    let mut products = Vec::new();
    for i in 0..10 {
        products.push(id_of(
            &create_product(&e, &creator, store, &format!("P{i}"), 100).await,
        ));
    }
    let video = ready_video(&e, &creator, "video", "public", "race").await;
    let tasks: Vec<_> = (0..6)
        .map(|i| {
            let (e, creator) = (e.clone(), creator.clone());
            // Each PUT tags a different window of 5 products.
            let set: Vec<Value> = products[i..i + 5]
                .iter()
                .map(|p| json!({ "product_id": p }))
                .collect();
            tokio::spawn(async move {
                put(
                    &e,
                    &format!("/api/v1/videos/{video}/products"),
                    &creator,
                    json!({ "tags": set }),
                )
                .await
                .0
            })
        })
        .collect();
    for t in tasks {
        assert_eq!(t.await.unwrap(), StatusCode::OK);
    }
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM product_tags WHERE video_id = $1")
        .bind(video)
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(rows, 5, "one PUT's set wins whole; sets never merge");
    std::sync::Arc::try_unwrap(e).ok().unwrap().finish().await;
}
