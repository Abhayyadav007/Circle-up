//! Helpers for the stores / product-tag / ads tests: API calls with the
//! common shapes, and SQL seeding of `ready` videos so these tests do not
//! need the transcoding worker.

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use super::harness::{E2e, Session};

/// A `ready` video row (kind `reel` | `video`) without running ffmpeg.
pub async fn ready_video(
    e: &E2e,
    owner: &Session,
    kind: &str,
    visibility: &str,
    title: &str,
) -> Uuid {
    sqlx::query_scalar(
        r#"INSERT INTO videos (author_id, kind, title, status, visibility, duration_ms,
                               hls_manifest_key, thumbnail_key, published_at)
           VALUES ($1, $2, $3, 'ready', $4, 60000, 'videos/x/master.m3u8', 'videos/x/thumb.jpg', now())
           RETURNING id"#,
    )
    .bind(owner.id)
    .bind(kind)
    .bind(title)
    .bind(visibility)
    .fetch_one(&e.pool)
    .await
    .unwrap()
}

/// An image post row (no upload needed for commerce tests).
pub async fn post_row(e: &E2e, owner: &Session, caption: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO posts (author_id, image_key, caption) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(owner.id)
    .bind(format!("posts/{}/{}.jpg", owner.id, Uuid::new_v4()))
    .bind(caption)
    .fetch_one(&e.pool)
    .await
    .unwrap()
}

pub async fn create_store(e: &E2e, owner: &Session, name: &str) -> Value {
    let (status, store) = e
        .post(
            "/api/v1/stores",
            owner.auth(),
            json!({ "name": name, "description": "Mock store" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create store: {store}");
    store
}

pub fn id_of(v: &Value) -> Uuid {
    v["id"].as_str().unwrap().parse().unwrap()
}

pub async fn create_product(
    e: &E2e,
    owner: &Session,
    store: Uuid,
    title: &str,
    price: i64,
) -> Value {
    let (status, p) = e
        .post(
            &format!("/api/v1/stores/{store}/products"),
            owner.auth(),
            json!({
                "title": title,
                "price_minor": price,
                "external_url": "https://shop.example.test/item",
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create product: {p}");
    p
}

pub async fn patch(e: &E2e, uri: &str, who: &Session, body: Value) -> (StatusCode, Value) {
    e.call(Method::PATCH, uri, who.auth(), Some(body)).await
}

pub async fn put(e: &E2e, uri: &str, who: &Session, body: Value) -> (StatusCode, Value) {
    e.call(Method::PUT, uri, who.auth(), Some(body)).await
}

pub async fn delete(e: &E2e, uri: &str, who: &Session) -> (StatusCode, Value) {
    e.call(Method::DELETE, uri, who.auth(), None).await
}

pub fn ids(page: &Value) -> Vec<Uuid> {
    page["items"]
        .as_array()
        .unwrap_or_else(|| panic!("not a page: {page}"))
        .iter()
        .map(id_of)
        .collect()
}
