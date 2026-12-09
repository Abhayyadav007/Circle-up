//! Integration tests for the `stores` slice: stores and products through the
//! real router against a private Postgres schema.
//!
//! Run with: `cargo test --test stores`

mod common;

use axum::http::StatusCode;
use common::commerce::{self, create_product, create_store, delete, id_of, ids, patch};
use common::harness::E2e;
use serde_json::{json, Value};
use uuid::Uuid;

async fn env() -> E2e {
    let media = common::media::MockMedia::locate().expect("ffmpeg needed by the harness");
    E2e::new(media).await
}

#[tokio::test]
async fn store_crud_by_owner_and_public_read() {
    let e = env().await;
    let owner = e.signup(&E2e::username("own")).await;

    let store = create_store(&e, &owner, "  Chai & Co  ").await;
    assert_eq!(store["name"], "Chai & Co");
    assert_eq!(store["status"], "active");
    assert_eq!(store["owner"]["id"], owner.id.to_string());
    assert_eq!(store["product_count"], 0);
    assert_eq!(store["is_owner"], true);
    let id = id_of(&store);

    let public = e.get_ok(&format!("/api/v1/stores/{id}"), None).await;
    assert_eq!(public["name"], "Chai & Co");
    assert_eq!(public["is_owner"], false);

    let (status, updated) = patch(
        &e,
        &format!("/api/v1/stores/{id}"),
        &owner,
        json!({ "name": "चाय घर", "description": "Masala chai ☕" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["name"], "चाय घर");
    assert_eq!(updated["description"], "Masala chai ☕");

    let list = e
        .get_ok(&format!("/api/v1/profiles/{}/stores", owner.username), None)
        .await;
    assert_eq!(ids(&list), vec![id]);
    e.finish().await;
}

#[tokio::test]
async fn store_input_is_validated() {
    let e = env().await;
    let owner = e.signup(&E2e::username("val")).await;
    for bad in [
        json!({ "name": "" }),
        json!({ "name": "   " }),
        json!({ "name": "x".repeat(81) }),
        json!({ "name": "ok", "description": "d".repeat(2001) }),
        json!({ "name": "ok", "logo_key": "https://evil.test/logo.png" }),
        json!({ "name": "ok", "logo_key": format!("stores/{}/l.png", Uuid::new_v4()) }),
    ] {
        let (status, body) = e.post("/api/v1/stores", owner.auth(), bad.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} -> {body}");
    }
    let (status, _) = e
        .post("/api/v1/stores", None, json!({ "name": "anon" }))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    e.finish().await;
}

#[tokio::test]
async fn store_count_per_user_is_capped() {
    let e = env().await;
    let owner = e.signup(&E2e::username("cap")).await;
    for i in 0..10 {
        create_store(&e, &owner, &format!("Store {i}")).await;
    }
    let (status, body) = e
        .post(
            "/api/v1/stores",
            owner.auth(),
            json!({ "name": "eleventh" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    e.finish().await;
}

#[tokio::test]
async fn someone_elses_store_cannot_be_changed() {
    let e = env().await;
    let owner = e.signup(&E2e::username("own")).await;
    let other = e.signup(&E2e::username("oth")).await;
    let id = id_of(&create_store(&e, &owner, "Mine").await);

    let (s1, _) = patch(
        &e,
        &format!("/api/v1/stores/{id}"),
        &other,
        json!({ "name": "Hijacked" }),
    )
    .await;
    let (s2, _) = delete(&e, &format!("/api/v1/stores/{id}"), &other).await;
    let (s3, _) = e
        .post(
            &format!("/api/v1/stores/{id}/products"),
            other.auth(),
            json!({ "title": "x", "price_minor": 1, "external_url": "https://a.test" }),
        )
        .await;
    assert_eq!(s1, StatusCode::NOT_FOUND);
    assert_eq!(s2, StatusCode::NOT_FOUND);
    assert_eq!(s3, StatusCode::NOT_FOUND);
    let store = e.get_ok(&format!("/api/v1/stores/{id}"), None).await;
    assert_eq!(store["name"], "Mine");
    e.finish().await;
}

#[tokio::test]
async fn paused_and_archived_stores_are_hidden_from_others() {
    let e = env().await;
    let owner = e.signup(&E2e::username("own")).await;
    let other = e.signup(&E2e::username("oth")).await;
    let paused = id_of(&create_store(&e, &owner, "Paused").await);
    let archived = id_of(&create_store(&e, &owner, "Gone").await);
    let open = id_of(&create_store(&e, &owner, "Open").await);

    let (s, _) = patch(
        &e,
        &format!("/api/v1/stores/{paused}"),
        &owner,
        json!({ "status": "paused" }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = patch(
        &e,
        &format!("/api/v1/stores/{paused}"),
        &owner,
        json!({ "status": "archived" }),
    )
    .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "archive only via DELETE");
    let (s, _) = delete(&e, &format!("/api/v1/stores/{archived}"), &owner).await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = delete(&e, &format!("/api/v1/stores/{archived}"), &owner).await;
    assert_eq!(s, StatusCode::NO_CONTENT, "archiving twice is a no-op");

    for id in [paused, archived] {
        let (s, _) = e.get(&format!("/api/v1/stores/{id}"), other.auth()).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = e.get(&format!("/api/v1/stores/{id}/products"), None).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    // The owner still sees both, with their status.
    let mine = e
        .get_ok(&format!("/api/v1/stores/{archived}"), owner.auth())
        .await;
    assert_eq!(mine["status"], "archived");
    let (s, _) = patch(
        &e,
        &format!("/api/v1/stores/{archived}"),
        &owner,
        json!({ "name": "back" }),
    )
    .await;
    assert_eq!(s, StatusCode::CONFLICT, "archived stores are read-only");

    let public = e
        .get_ok(&format!("/api/v1/profiles/{}/stores", owner.username), None)
        .await;
    assert_eq!(ids(&public), vec![open]);
    let own = e.get_ok("/api/v1/me/stores", owner.auth()).await;
    assert_eq!(ids(&own), vec![open, archived, paused]);
    e.finish().await;
}

#[tokio::test]
async fn store_lists_paginate_without_duplicates() {
    let e = env().await;
    let owner = e.signup(&E2e::username("pag")).await;
    let mut made: Vec<Uuid> = Vec::new();
    for i in 0..5 {
        made.push(id_of(&create_store(&e, &owner, &format!("S{i}")).await));
    }
    made.reverse();
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/v1/me/stores?limit=2&cursor={c}"),
            None => "/api/v1/me/stores?limit=2".into(),
        };
        let page = e.get_ok(&uri, owner.auth()).await;
        seen.extend(ids(&page));
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    assert_eq!(seen, made);
    e.finish().await;
}

#[tokio::test]
async fn product_crud_and_validation() {
    let e = env().await;
    let owner = e.signup(&E2e::username("prd")).await;
    let store = id_of(&create_store(&e, &owner, "Mugs").await);

    let key = format!("stores/{}/mug.jpg", owner.id);
    let (status, p) = e
        .post(
            &format!("/api/v1/stores/{store}/products"),
            owner.auth(),
            json!({
                "title": " Ceramic mug ",
                "description": "Holds 350 ml ☕",
                "price_minor": 49_900,
                "currency": "inr",
                "image_keys": [key],
                "external_url": "https://shop.example.test/mug",
                "stock": 12
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    assert_eq!(p["title"], "Ceramic mug");
    assert_eq!(p["currency"], "INR");
    assert_eq!(p["price_minor"], 49_900);
    assert_eq!(p["stock"], 12);
    assert_eq!(p["active"], true);
    assert_eq!(p["store"]["id"], store.to_string());
    assert_eq!(p["images"][0]["key"], key);
    assert!(p["images"][0]["image_url"]
        .as_str()
        .unwrap()
        .ends_with("mug.jpg"));
    assert_eq!(p["images"][0]["image_variants"], Value::Null);
    let id = id_of(&p);

    let (status, p) = patch(
        &e,
        &format!("/api/v1/products/{id}"),
        &owner,
        json!({ "price_minor": 39_900, "stock": null }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{p}");
    assert_eq!(p["price_minor"], 39_900);
    assert_eq!(p["stock"], Value::Null);
    assert_eq!(p["title"], "Ceramic mug");

    let eleven: Vec<String> = (0..11)
        .map(|i| format!("stores/{}/{i}.jpg", owner.id))
        .collect();
    for bad in [
        json!({ "title": "", "price_minor": 1, "external_url": "https://a.test" }),
        json!({ "title": "x", "price_minor": -5, "external_url": "https://a.test" }),
        json!({ "title": "x", "price_minor": 1, "external_url": "javascript:alert(1)" }),
        json!({ "title": "x", "price_minor": 1, "external_url": "https://a.test", "currency": "RUPEE" }),
        json!({ "title": "x", "price_minor": 1, "external_url": "https://a.test", "stock": -1 }),
        json!({ "title": "x", "price_minor": 1, "external_url": "https://a.test", "image_keys": eleven }),
        json!({ "title": "x", "price_minor": 1, "external_url": "https://a.test",
                "image_keys": [format!("stores/{}/stolen.jpg", Uuid::new_v4())] }),
    ] {
        let (status, body) = e
            .post(
                &format!("/api/v1/stores/{store}/products"),
                owner.auth(),
                bad.clone(),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} -> {body}");
    }

    let (status, _) = delete(&e, &format!("/api/v1/products/{id}"), &owner).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = e.get(&format!("/api/v1/products/{id}"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn inactive_products_are_hidden_from_others_but_listed_for_the_owner() {
    let e = env().await;
    let owner = e.signup(&E2e::username("own")).await;
    let other = e.signup(&E2e::username("oth")).await;
    let store = id_of(&create_store(&e, &owner, "Shop").await);
    let on = id_of(&create_product(&e, &owner, store, "On", 100).await);
    let off = id_of(&create_product(&e, &owner, store, "Off", 100).await);
    let (s, _) = patch(
        &e,
        &format!("/api/v1/products/{off}"),
        &owner,
        json!({ "active": false }),
    )
    .await;
    assert_eq!(s, StatusCode::OK);

    let public = e
        .get_ok(&format!("/api/v1/stores/{store}/products"), other.auth())
        .await;
    assert_eq!(ids(&public), vec![on]);
    let own = e
        .get_ok(&format!("/api/v1/stores/{store}/products"), owner.auth())
        .await;
    assert_eq!(ids(&own), vec![off, on]);
    let (s, _) = e
        .get(&format!("/api/v1/products/{off}"), other.auth())
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = patch(
        &e,
        &format!("/api/v1/products/{on}"),
        &other,
        json!({ "price_minor": 1 }),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = delete(&e, &format!("/api/v1/products/{on}"), &other).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    let store_view = e.get_ok(&format!("/api/v1/stores/{store}"), None).await;
    assert_eq!(
        store_view["product_count"], 1,
        "public count excludes inactive"
    );
    e.finish().await;
}

#[tokio::test]
async fn upload_url_is_namespaced_to_the_caller() {
    let e = env().await;
    let owner = e.signup(&E2e::username("upl")).await;
    let (status, up) = e
        .post(
            "/api/v1/stores/uploads",
            owner.auth(),
            json!({ "content_type": "image/png" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{up}");
    let key = up["key"].as_str().unwrap();
    assert!(key.starts_with(&format!("stores/{}/", owner.id)), "{key}");
    assert!(key.ends_with(".png"));
    let (status, _) = e
        .post(
            "/api/v1/stores/uploads",
            owner.auth(),
            json!({ "content_type": "image/svg+xml" }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    e.finish().await;
}

#[tokio::test]
async fn unknown_ids_and_bad_paths_404_or_400() {
    let e = env().await;
    let owner = e.signup(&E2e::username("unk")).await;
    let missing = Uuid::new_v4();
    let (s, _) = e.get(&format!("/api/v1/stores/{missing}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e.get(&format!("/api/v1/products/{missing}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = e.get("/api/v1/stores/not-a-uuid", None).await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = commerce::patch(
        &e,
        &format!("/api/v1/products/{missing}"),
        &owner,
        json!({}),
    )
    .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn product_count_per_store_is_capped() {
    let e = env().await;
    let owner = e.signup(&E2e::username("pcap")).await;
    let store = id_of(&create_store(&e, &owner, "Big").await);
    sqlx::query(
        "INSERT INTO products (store_id, title, price_minor, external_url)
         SELECT $1, 'p' || g, 1, 'https://a.test' FROM generate_series(1, 500) g",
    )
    .bind(store)
    .execute(&e.pool)
    .await
    .unwrap();
    let (status, body) = e
        .post(
            &format!("/api/v1/stores/{store}/products"),
            owner.auth(),
            json!({ "title": "501st", "price_minor": 1, "external_url": "https://a.test" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    e.finish().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_store_creates_cannot_exceed_the_cap() {
    let e = std::sync::Arc::new(env().await);
    let owner = e.signup(&E2e::username("race")).await;
    for i in 0..9 {
        create_store(&e, &owner, &format!("S{i}")).await;
    }
    let tasks: Vec<_> = (0..6)
        .map(|i| {
            let (e, owner) = (e.clone(), owner.clone());
            tokio::spawn(async move {
                e.post(
                    "/api/v1/stores",
                    owner.auth(),
                    json!({ "name": format!("R{i}") }),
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
    assert_eq!(created, 1);
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM stores WHERE owner_id = $1")
        .bind(owner.id)
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(total, 10);
    std::sync::Arc::try_unwrap(e).ok().unwrap().finish().await;
}

#[tokio::test]
async fn product_images_get_thumb_and_medium_variants() {
    let e = env().await;
    let owner = e.signup(&E2e::username("img")).await;
    let store = id_of(&create_store(&e, &owner, "Prints").await);

    let asset = common::media::Asset::PostImage { variant: 1 };
    let (status, up) = e
        .post(
            "/api/v1/stores/uploads",
            owner.auth(),
            json!({ "content_type": "image/jpeg" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let key = up["key"].as_str().unwrap().to_string();
    let res = e
        .raw(
            axum::http::Method::PUT,
            &E2e::media_path(up["url"].as_str().unwrap()),
            None,
            Some("image/jpeg"),
            e.media.bytes(asset).unwrap(),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    let never_uploaded = format!("stores/{}/missing.jpg", owner.id);

    let (status, p) = e
        .post(
            &format!("/api/v1/stores/{store}/products"),
            owner.auth(),
            json!({
                "title": "Poster",
                "price_minor": 9_900,
                "external_url": "https://shop.example.test/poster",
                "image_keys": [key, never_uploaded],
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{p}");
    let v = &p["images"][0]["image_variants"];
    assert!(
        v["thumb_url"].as_str().unwrap().ends_with("_thumb.jpg"),
        "{p}"
    );
    assert!(
        v["medium_url"].as_str().unwrap().ends_with("_medium.jpg"),
        "{p}"
    );
    let thumb = e.fetch_media(v["thumb_url"].as_str().unwrap()).await;
    assert_eq!(thumb.status, StatusCode::OK);
    // A key that was never uploaded still saves; it just has no variants.
    assert_eq!(p["images"][1]["image_variants"], Value::Null);
    e.finish().await;
}
