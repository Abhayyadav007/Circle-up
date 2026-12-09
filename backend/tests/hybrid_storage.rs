//! Integration tests for the hybrid (local-first, R2-fallback) storage backend
//! through the real router and Postgres.
//!
//! The R2 side is a [`FakeR2`] double: no network, no credentials. It only
//! records calls and mints `https://r2.fake.test/...` URLs, so an object that
//! is not on the local disk is, for these tests, "only in R2".

mod common;

use std::sync::{Arc, Mutex};

use axum::http::{Method, StatusCode};
use circleup_backend::core::error::AppError;
use circleup_backend::core::storage::hybrid::HybridStorage;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use common::harness::{E2e, PUBLIC_URL};
use common::media::MockMedia;
use serde_json::json;
use uuid::Uuid;

const R2_URL: &str = "https://r2.fake.test";

#[derive(Default)]
struct FakeR2 {
    uploads: Mutex<Vec<String>>,
    deleted: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl StorageService for FakeR2 {
    async fn upload(&self, key: &str, _ct: &str, _b: Vec<u8>) -> Result<String, AppError> {
        self.uploads.lock().unwrap().push(key.to_string());
        Ok(key.to_string())
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        self.uploads.lock().unwrap().push(key.to_string());
        Ok(PresignedUpload {
            url: format!("{R2_URL}/presigned/{key}"),
            method: "PUT",
            headers: vec![("content-type".into(), ct.into())],
            key: key.to_string(),
            expires_in: 900,
        })
    }
    fn get_url(&self, key: &str) -> String {
        format!("{R2_URL}/{key}")
    }
    async fn delete(&self, key: &str) -> Result<(), AppError> {
        self.deleted.lock().unwrap().push(key.to_string());
        Ok(())
    }
}

/// The harness with `HybridStorage(local scratch dir, FakeR2)`. No media is
/// generated, so ffmpeg is not needed.
async fn hybrid_e2e() -> (E2e, Arc<FakeR2>) {
    let r2 = Arc::new(FakeR2::default());
    let remote: Arc<dyn StorageService> = r2.clone();
    let media = MockMedia::new("ffmpeg-unused", MockMedia::default_dir());
    let e2e = E2e::with_storage(media, move |root| {
        let local = LocalStorage::new(root.to_str().unwrap(), PUBLIC_URL, 900);
        Arc::new(HybridStorage::new(local, remote))
    })
    .await;
    (e2e, r2)
}

fn write_local(e2e: &E2e, key: &str, bytes: &[u8]) {
    let path = e2e.media_root().join(key);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[tokio::test]
async fn media_route_serves_a_local_key() {
    let (e2e, _r2) = hybrid_e2e().await;
    write_local(&e2e, "seed/posts/a.jpg", b"\xFF\xD8local-jpeg");

    let res = e2e
        .raw(
            Method::GET,
            "/media/seed/posts/a.jpg",
            None,
            None,
            Vec::new(),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body, b"\xFF\xD8local-jpeg");
    assert_eq!(res.headers["content-type"], "image/jpeg");

    let missing = e2e
        .raw(
            Method::GET,
            "/media/seed/posts/nope.jpg",
            None,
            None,
            Vec::new(),
        )
        .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    e2e.finish().await;
}

#[tokio::test]
async fn api_returns_r2_url_for_key_only_in_r2_and_local_url_otherwise() {
    let (e2e, _r2) = hybrid_e2e().await;
    let alice = e2e.signup(&E2e::username("hyb")).await;

    // An old post whose image lives only in the R2 bucket.
    let r2_key = format!("posts/{}/{}.jpg", alice.id, Uuid::new_v4());
    let (status, r2_post) = e2e
        .post(
            "/api/v1/posts",
            alice.auth(),
            json!({ "image_key": r2_key, "caption": "old" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{r2_post}");

    // A seeded post whose image is on the local disk.
    let local_key = format!("posts/{}/{}.jpg", alice.id, Uuid::new_v4());
    write_local(&e2e, &local_key, b"jpeg");
    let (status, local_post) = e2e
        .post(
            "/api/v1/posts",
            alice.auth(),
            json!({ "image_key": local_key, "caption": "seeded" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{local_post}");

    let got = e2e
        .get_ok(
            &format!("/api/v1/posts/{}", r2_post["id"].as_str().unwrap()),
            alice.auth(),
        )
        .await;
    assert_eq!(got["image_url"], format!("{R2_URL}/{r2_key}"));

    let got = e2e
        .get_ok(
            &format!("/api/v1/posts/{}", local_post["id"].as_str().unwrap()),
            alice.auth(),
        )
        .await;
    assert_eq!(got["image_url"], format!("{PUBLIC_URL}/media/{local_key}"));
    e2e.finish().await;
}

#[tokio::test]
async fn uploads_stay_local_and_never_reach_r2() {
    let (e2e, r2) = hybrid_e2e().await;
    let bob = e2e.signup(&E2e::username("hyb")).await;

    let (status, upload) = e2e
        .post(
            "/api/v1/posts/uploads",
            bob.auth(),
            json!({ "content_type": "image/jpeg" }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{upload}");
    let url = upload["url"].as_str().unwrap();
    let key = upload["key"].as_str().unwrap();
    assert!(url.starts_with(&format!("{PUBLIC_URL}/media/")), "{url}");

    let put = e2e
        .raw(
            Method::PUT,
            &E2e::media_path(url),
            None,
            Some("image/jpeg"),
            b"jpeg".to_vec(),
        )
        .await;
    assert_eq!(put.status, StatusCode::OK);
    assert!(e2e.media_root().join(key).is_file());
    assert!(r2.uploads.lock().unwrap().is_empty());

    let (status, post) = e2e
        .post(
            "/api/v1/posts",
            bob.auth(),
            json!({ "image_key": key, "caption": "new" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{post}");
    assert_eq!(post["image_url"], format!("{PUBLIC_URL}/media/{key}"));
    e2e.finish().await;
}

#[tokio::test]
async fn deleting_a_post_removes_its_image_from_both_tiers() {
    let (e2e, r2) = hybrid_e2e().await;
    let carol = e2e.signup(&E2e::username("hyb")).await;
    let key = format!("posts/{}/{}.jpg", carol.id, Uuid::new_v4());
    write_local(&e2e, &key, b"jpeg");
    let (_, post) = e2e
        .post(
            "/api/v1/posts",
            carol.auth(),
            json!({ "image_key": key, "caption": "x" }),
        )
        .await;

    let (status, _) = e2e
        .call(
            Method::DELETE,
            &format!("/api/v1/posts/{}", post["id"].as_str().unwrap()),
            carol.auth(),
            None,
        )
        .await;
    assert!(status.is_success(), "{status}");
    assert!(!e2e.media_root().join(&key).exists());
    assert_eq!(*r2.deleted.lock().unwrap(), vec![key]);
    e2e.finish().await;
}
