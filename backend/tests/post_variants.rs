//! Integration tests for server-side post image variants: the real router,
//! a real Postgres (private schema per test) and real storage backends.
//!
//! Contract: every DTO that shows a post image keeps `image_url` (original)
//! and has `image_variants: null | { thumb_url, medium_url }` (JPEG, 320 / 1080
//! px wide, aspect kept, never upscaled). Variant failures never fail the post.

mod common;

use std::io::Cursor;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use circleup_backend::core::error::AppError;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use common::harness::{E2e, Session, PUBLIC_URL};
use common::media::{self, MockMedia};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{json, Value};
use uuid::Uuid;

// ---------------------------------------------------------------- helpers --

/// Harness without ffmpeg: these tests build their images in memory.
async fn e2e() -> E2e {
    E2e::new(MockMedia::new("ffmpeg-unused", MockMedia::default_dir())).await
}

fn encode(img: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn photo(w: u32, h: u32) -> Vec<u8> {
    let img = RgbImage::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 120]));
    encode(DynamicImage::ImageRgb8(img), ImageFormat::Jpeg)
}

/// `POST /posts/uploads` + `PUT` the bytes; returns the object key.
async fn upload(e: &E2e, who: &Session, content_type: &str, bytes: Vec<u8>) -> String {
    let (status, up) = e
        .post(
            "/api/v1/posts/uploads",
            who.auth(),
            json!({ "content_type": content_type }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{up}");
    let res = e
        .raw(
            Method::PUT,
            &E2e::media_path(up["url"].as_str().unwrap()),
            None,
            Some(content_type),
            bytes,
        )
        .await;
    assert_eq!(res.status, StatusCode::OK);
    up["key"].as_str().unwrap().to_string()
}

async fn create(e: &E2e, who: &Session, key: &str) -> Value {
    let (status, post) = e
        .post(
            "/api/v1/posts",
            who.auth(),
            json!({ "image_key": key, "caption": "variants" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{post}");
    post
}

/// Fetch a variant URL through `/media` and return its decoded size.
async fn variant_dims(e: &E2e, url: &Value) -> (u32, u32) {
    let res = e.fetch_media(url.as_str().expect("variant url")).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.headers["content-type"], "image/jpeg");
    let img = image::load_from_memory_with_format(&res.body, ImageFormat::Jpeg).unwrap();
    (img.width(), img.height())
}

/// `image_variants` must be present and `null` (not merely absent).
#[track_caller]
fn assert_no_variants(post: &Value) {
    assert_eq!(post.get("image_variants"), Some(&Value::Null), "{post}");
}

fn find<'a>(items: &'a Value, id: &Value) -> &'a Value {
    items["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == *id)
        .unwrap_or_else(|| panic!("post {id} missing from {items}"))
}

// ------------------------------------------------------------------ tests --

#[tokio::test]
async fn new_post_gets_thumb_and_medium_variants() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;
    let key = upload(&e, &ann, "image/jpeg", photo(2400, 1600)).await;
    let post = create(&e, &ann, &key).await;

    assert_eq!(post["image_url"], format!("{PUBLIC_URL}/media/{key}"));
    let v = &post["image_variants"];
    let stem = key.trim_end_matches(".jpg");
    assert_eq!(
        v["thumb_url"],
        format!("{PUBLIC_URL}/media/{stem}_thumb.jpg")
    );
    assert_eq!(
        v["medium_url"],
        format!("{PUBLIC_URL}/media/{stem}_medium.jpg")
    );
    assert_eq!(variant_dims(&e, &v["thumb_url"]).await, (320, 213));
    assert_eq!(variant_dims(&e, &v["medium_url"]).await, (1080, 720));
    e.finish().await;
}

#[tokio::test]
async fn image_variants_appear_everywhere_a_post_image_is_shown() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;
    let key = upload(&e, &ann, "image/jpeg", photo(800, 600)).await;
    let post = create(&e, &ann, &key).await;
    let id = &post["id"];
    let variants = post["image_variants"].clone();
    assert!(variants.is_object(), "{post}");

    let single = e
        .get_ok(
            &format!("/api/v1/posts/{}", id.as_str().unwrap()),
            ann.auth(),
        )
        .await;
    assert_eq!(single["image_variants"], variants);

    let profile = e
        .get_ok(&format!("/api/v1/profiles/{}/posts", ann.username), None)
        .await;
    assert_eq!(find(&profile, id)["image_variants"], variants);

    let explore = e.get_ok("/api/v1/feed/explore", None).await;
    assert_eq!(find(&explore, id)["image_variants"], variants);

    let home = e.get_ok("/api/v1/feed", ann.auth()).await;
    let card = find(&home, id);
    assert_eq!(card["kind"], "post");
    assert_eq!(card["image_variants"], variants);

    let studio = e
        .get_ok("/api/v1/studio/content?kind=post", ann.auth())
        .await;
    assert_eq!(find(&studio, id)["image_variants"], variants);
    e.finish().await;
}

#[tokio::test]
async fn tiny_and_alpha_images_are_never_upscaled() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;

    let tiny = upload(&e, &ann, "image/jpeg", photo(120, 90)).await;
    let post = create(&e, &ann, &tiny).await;
    assert_eq!(
        variant_dims(&e, &post["image_variants"]["thumb_url"]).await,
        (120, 90)
    );
    assert_eq!(
        variant_dims(&e, &post["image_variants"]["medium_url"]).await,
        (120, 90)
    );

    let rgba = RgbaImage::from_pixel(500, 1000, Rgba([10, 20, 30, 0]));
    let png = upload(
        &e,
        &ann,
        "image/png",
        encode(DynamicImage::ImageRgba8(rgba), ImageFormat::Png),
    )
    .await;
    let post = create(&e, &ann, &png).await;
    assert!(post["image_variants"]["thumb_url"]
        .as_str()
        .unwrap()
        .ends_with("_thumb.jpg"));
    assert_eq!(
        variant_dims(&e, &post["image_variants"]["thumb_url"]).await,
        (320, 640)
    );
    assert_eq!(
        variant_dims(&e, &post["image_variants"]["medium_url"]).await,
        (500, 1000)
    );
    e.finish().await;
}

#[tokio::test]
async fn corrupt_or_missing_originals_still_create_the_post() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;

    let corrupt = upload(&e, &ann, "image/jpeg", media::corrupt_bytes()).await;
    let post = create(&e, &ann, &corrupt).await;
    assert_no_variants(&post);
    assert_eq!(post["image_url"], format!("{PUBLIC_URL}/media/{corrupt}"));

    let text = upload(&e, &ann, "image/webp", b"hello, not a picture".to_vec()).await;
    assert_no_variants(&create(&e, &ann, &text).await);

    let never_uploaded = format!("posts/{}/{}.jpg", ann.id, Uuid::new_v4());
    let post = create(&e, &ann, &never_uploaded).await;
    assert_no_variants(&post);

    // Readable afterwards too.
    let got = e
        .get_ok(
            &format!("/api/v1/posts/{}", post["id"].as_str().unwrap()),
            ann.auth(),
        )
        .await;
    assert_no_variants(&got);
    e.finish().await;
}

#[tokio::test]
async fn old_posts_without_variants_serialize_null() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;
    let key = format!("posts/{}/legacy.jpg", ann.id);
    let id: Uuid =
        sqlx::query_scalar("INSERT INTO posts (author_id, image_key) VALUES ($1, $2) RETURNING id")
            .bind(ann.id)
            .bind(&key)
            .fetch_one(&e.pool)
            .await
            .unwrap();

    let got = e.get_ok(&format!("/api/v1/posts/{id}"), None).await;
    assert_no_variants(&got);
    assert_eq!(got["image_url"], format!("{PUBLIC_URL}/media/{key}"));
    let explore = e.get_ok("/api/v1/feed/explore", None).await;
    assert_no_variants(find(&explore, &json!(id)));
    e.finish().await;
}

#[tokio::test]
async fn deleting_a_post_deletes_its_variants() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("var")).await;
    let key = upload(&e, &ann, "image/jpeg", photo(700, 700)).await;
    let post = create(&e, &ann, &key).await;
    let thumb = post["image_variants"]["thumb_url"]
        .as_str()
        .unwrap()
        .to_string();
    let medium = post["image_variants"]["medium_url"]
        .as_str()
        .unwrap()
        .to_string();

    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/posts/{}", post["id"].as_str().unwrap()),
            ann.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    for url in [&thumb, &medium] {
        assert_eq!(
            e.fetch_media(url).await.status,
            StatusCode::NOT_FOUND,
            "{url}"
        );
    }
    e.finish().await;
}

/// R2 stand-in: no `/media` serving and no `fetch` (like R2); originals are
/// readable only through `download`. Backed by local disk for convenience.
struct R2Like(LocalStorage);

#[async_trait::async_trait]
impl StorageService for R2Like {
    async fn upload(&self, key: &str, ct: &str, bytes: Vec<u8>) -> Result<String, AppError> {
        self.0.upload(key, ct, bytes).await
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        self.0.presign_upload(key, ct).await
    }
    fn get_url(&self, key: &str) -> String {
        format!("https://r2.fake.test/{key}")
    }
    async fn delete(&self, key: &str) -> Result<(), AppError> {
        self.0.delete(key).await
    }
    async fn download(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
        self.0.download(key).await
    }
}

#[tokio::test]
async fn variants_are_built_from_a_remote_only_backend() {
    let media = MockMedia::new("ffmpeg-unused", MockMedia::default_dir());
    let e = E2e::with_storage(media, |root| {
        Arc::new(R2Like(LocalStorage::new(
            root.to_str().unwrap(),
            PUBLIC_URL,
            900,
        )))
    })
    .await;
    let ann = e.signup(&E2e::username("var")).await;
    // The client would PUT straight to R2; simulate that through the trait.
    let key = format!("posts/{}/{}.jpg", ann.id, Uuid::new_v4());
    e.storage
        .upload(&key, "image/jpeg", photo(1600, 900))
        .await
        .unwrap();

    let post = create(&e, &ann, &key).await;
    let stem = key.trim_end_matches(".jpg");
    assert_eq!(post["image_url"], format!("https://r2.fake.test/{key}"));
    assert_eq!(
        post["image_variants"],
        json!({
            "thumb_url": format!("https://r2.fake.test/{stem}_thumb.jpg"),
            "medium_url": format!("https://r2.fake.test/{stem}_medium.jpg"),
        })
    );
    let medium = e
        .storage
        .download(&format!("{stem}_medium.jpg"))
        .await
        .unwrap()
        .unwrap();
    let img = image::load_from_memory(&medium).unwrap();
    assert_eq!((img.width(), img.height()), (1080, 608));
    e.finish().await;
}

// --------------------------------------------------------------- backfill --

/// A pre-0010 post: inserted directly, original stored (or not) as given.
async fn legacy_post(e: &E2e, who: &Session, original: Option<Vec<u8>>) -> (Uuid, String) {
    let key = format!("posts/{}/{}.jpg", who.id, Uuid::new_v4());
    if let Some(bytes) = original {
        e.storage.upload(&key, "image/jpeg", bytes).await.unwrap();
    }
    let id =
        sqlx::query_scalar("INSERT INTO posts (author_id, image_key) VALUES ($1, $2) RETURNING id")
            .bind(who.id)
            .bind(&key)
            .fetch_one(&e.pool)
            .await
            .unwrap();
    (id, key)
}

#[tokio::test]
async fn backfill_fills_old_posts_and_skips_broken_ones() {
    use circleup_backend::features::posts::variants::{backfill, BackfillReport};

    let e = e2e().await;
    let ann = e.signup(&E2e::username("bf")).await;
    let (good, _) = legacy_post(&e, &ann, Some(photo(1200, 800))).await;
    let (corrupt, _) = legacy_post(&e, &ann, Some(media::corrupt_bytes())).await;
    let (missing, _) = legacy_post(&e, &ann, None).await;
    // A post that already has variants is left alone.
    let key = upload(&e, &ann, "image/jpeg", photo(400, 400)).await;
    let done = create(&e, &ann, &key).await;

    let report = backfill(&e.pool, e.storage.as_ref(), None).await.unwrap();
    assert_eq!(
        report,
        BackfillReport {
            processed: 3,
            generated: 1,
            failed: 2
        }
    );

    let got = e.get_ok(&format!("/api/v1/posts/{good}"), None).await;
    assert_eq!(
        variant_dims(&e, &got["image_variants"]["medium_url"]).await,
        (1080, 720)
    );
    for id in [corrupt, missing] {
        assert_no_variants(&e.get_ok(&format!("/api/v1/posts/{id}"), None).await);
    }
    let again = e
        .get_ok(
            &format!("/api/v1/posts/{}", done["id"].as_str().unwrap()),
            None,
        )
        .await;
    assert_eq!(again["image_variants"], done["image_variants"]);

    // Re-running only retries the broken ones; `limit` caps the work.
    let report = backfill(&e.pool, e.storage.as_ref(), None).await.unwrap();
    assert_eq!(
        report,
        BackfillReport {
            processed: 2,
            generated: 0,
            failed: 2
        }
    );
    let report = backfill(&e.pool, e.storage.as_ref(), Some(1))
        .await
        .unwrap();
    assert_eq!(report.processed, 1);
    e.finish().await;
}

fn backfill_bin(args: &[&str]) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_backfill_variants"))
        .args(args)
        // Even with DATABASE_URL set, the flag is required.
        .env("DATABASE_URL", "postgres://localhost/should_not_be_used")
        .output()
        .expect("run backfill_variants")
}

fn output_text(out: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

#[test]
fn backfill_bin_refuses_without_database_url_or_yes() {
    let out = backfill_bin(&["--yes"]);
    assert_eq!(out.status.code(), Some(2), "{}", output_text(&out));
    assert!(output_text(&out).contains("--database-url"));

    let out = backfill_bin(&["--database-url", "postgres://u:hunter2@localhost/x"]);
    assert_eq!(out.status.code(), Some(2));
    let text = output_text(&out);
    assert!(text.contains("--yes"), "{text}");
    assert!(
        !text.contains("hunter2"),
        "password must be redacted: {text}"
    );
}

#[tokio::test]
async fn backfill_bin_fills_variants_in_the_target_schema() {
    let e = e2e().await;
    let ann = e.signup(&E2e::username("bf")).await;
    let (id, _) = legacy_post(&e, &ann, Some(photo(900, 300))).await;

    let out = backfill_bin(&[
        "--database-url",
        &e.config.database_url,
        "--yes",
        "--schema",
        e.schema(),
        "--media-dir",
        e.media_root().to_str().unwrap(),
    ]);
    let text = output_text(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("1 generated"), "{text}");

    let got = e.get_ok(&format!("/api/v1/posts/{id}"), None).await;
    assert_eq!(
        variant_dims(&e, &got["image_variants"]["thumb_url"]).await,
        (320, 107)
    );
    e.finish().await;
}
