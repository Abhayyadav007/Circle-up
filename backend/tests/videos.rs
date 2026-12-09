//! Integration tests for the `videos` slice: the real Axum router against a
//! real Postgres (`DATABASE_URL`, this worktree's own test database).
//!
//! Every test creates its own users (random usernames), so tests can run in
//! parallel against the shared `public` schema without seeing each other's rows.
//!
//! Run with: `cargo test --test videos`

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use circleup_backend::app;
use circleup_backend::core::auth::jwt::JwtService;
use circleup_backend::core::config::Config;
use circleup_backend::core::error::AppError;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------- harness --

/// Storage fake that records deletes so tests can assert object cleanup.
#[derive(Default)]
struct RecordingStorage {
    deleted: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl StorageService for RecordingStorage {
    async fn upload(&self, key: &str, _ct: &str, _bytes: Vec<u8>) -> Result<String, AppError> {
        Ok(key.to_string())
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        Ok(PresignedUpload {
            url: format!("https://upload.example.test/{key}"),
            method: "PUT",
            headers: vec![("content-type".into(), ct.into())],
            key: key.to_string(),
            expires_in: 900,
        })
    }
    fn get_url(&self, key: &str) -> String {
        format!("https://cdn.example.test/{key}")
    }
    async fn delete(&self, key: &str) -> Result<(), AppError> {
        self.deleted.lock().unwrap().push(key.to_string());
        Ok(())
    }
}

struct Harness {
    app: Router,
    db: PgPool,
    jwt: JwtService,
    storage: Arc<RecordingStorage>,
}

impl Harness {
    async fn new() -> Self {
        Self::with_config(|_| {}).await
    }

    async fn with_config(tweak: impl FnOnce(&mut Config)) -> Self {
        let _ = dotenvy::dotenv();
        let mut config = Config::from_env().expect("test env (DATABASE_URL, JWT_SECRET)");
        tweak(&mut config);
        let db = circleup_backend::core::db::connect(&config)
            .await
            .expect("connect to test db");
        sqlx::migrate!("./migrations")
            .run(&db)
            .await
            .expect("migrations");
        let jwt = JwtService::new(config.jwt.clone());
        let storage = Arc::new(RecordingStorage::default());
        let state = AppState::from_parts(config, db.clone(), storage.clone());
        Harness {
            app: app::router(state),
            db,
            jwt,
            storage,
        }
    }

    /// Insert a user and return `(id, username, access_token)`.
    async fn user(&self) -> (Uuid, String, String) {
        let name = format!("u{}", &Uuid::new_v4().simple().to_string()[..12]);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, display_name)
             VALUES ($1, $1 || '@example.test', 'x', 'Test ' || $1) RETURNING id",
        )
        .bind(&name)
        .fetch_one(&self.db)
        .await
        .unwrap();
        let token = self.jwt.issue_pair(id).unwrap().access_token;
        (id, name, token)
    }

    /// Insert a video row directly (bypassing upload/transcode).
    async fn video(&self, author: Uuid, kind: &str, status: &str, visibility: &str) -> Uuid {
        let ready = status == "ready";
        sqlx::query_scalar(
            "INSERT INTO videos (author_id, kind, title, status, visibility, source_key,
                                 hls_manifest_key, thumbnail_key, duration_ms, width, height,
                                 published_at)
             VALUES ($1, $2, 'A title', $3, $4, 'videos/src.mp4',
                     CASE WHEN $5 THEN 'videos/x/hls/master.m3u8' END,
                     CASE WHEN $5 THEN 'videos/x/thumb.jpg' END,
                     CASE WHEN $5 THEN 12000 END,
                     CASE WHEN $5 THEN 1280 END,
                     CASE WHEN $5 THEN 720 END,
                     CASE WHEN $5 THEN now() END)
             RETURNING id",
        )
        .bind(author)
        .bind(kind)
        .bind(status)
        .bind(visibility)
        .bind(ready)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let json = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, json)
    }
}

const GIB: i64 = 1024 * 1024 * 1024;

// ------------------------------------------------------------------ upload --

#[tokio::test]
async fn create_upload_rejects_oversize() {
    let h = Harness::new().await;
    let (_, _, token) = h.user().await;

    let (status, body) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(json!({ "kind": "video", "title": "Big", "size_bytes": GIB + 1 })),
        )
        .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("too large"),
        "{body}"
    );
}

#[tokio::test]
async fn create_upload_honours_configured_byte_limit() {
    let h = Harness::with_config(|c| c.video.max_bytes = 1_000).await;
    let (_, _, token) = h.user().await;

    let over = json!({ "kind": "reel", "title": "", "size_bytes": 1_001 });
    let (status, _) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(over),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let at = json!({ "kind": "reel", "title": "", "size_bytes": 1_000 });
    let (status, body) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(at),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[tokio::test]
async fn create_upload_rejects_reel_longer_than_90s() {
    let h = Harness::new().await;
    let (_, _, token) = h.user().await;

    let (status, body) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(json!({ "kind": "reel", "title": "", "size_bytes": 1000, "duration_ms": 90_001 })),
        )
        .await;

    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert_eq!(
        body["error"]["message"], "Reels can be up to 90 seconds.",
        "{body}"
    );
}

#[tokio::test]
async fn create_upload_requires_auth() {
    let h = Harness::new().await;
    let (status, _) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            None,
            Some(json!({ "kind": "video", "title": "x", "size_bytes": 10 })),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn create_upload_returns_presigned_url_and_uploaded_row() {
    let h = Harness::new().await;
    let (uid, _, token) = h.user().await;
    sqlx::query("UPDATE users SET default_visibility = 'unlisted' WHERE id = $1")
        .bind(uid)
        .execute(&h.db)
        .await
        .unwrap();

    let (status, body) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(json!({
                "kind": "video",
                "title": "  Trip to the hills  ",
                "size_bytes": 5_000_000,
                "content_type": "video/quicktime"
            })),
        )
        .await;

    assert_eq!(status, StatusCode::CREATED, "{body}");
    let video_id: Uuid = body["video_id"].as_str().unwrap().parse().unwrap();
    let source_key = body["source_key"].as_str().unwrap();
    assert_eq!(source_key, format!("videos/{uid}/{video_id}/source.mov"));
    assert_eq!(
        body["upload_url"],
        format!("https://upload.example.test/{source_key}")
    );
    assert_eq!(body["upload_method"], "PUT");
    assert_eq!(body["upload_headers"][0][1], "video/quicktime");

    let (kind, title, status, visibility, key): (String, String, String, String, String) =
        sqlx::query_as(
            "SELECT kind, title, status, visibility, source_key FROM videos WHERE id = $1",
        )
        .bind(video_id)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(kind, "video");
    assert_eq!(title, "Trip to the hills");
    assert_eq!(status, "uploaded");
    assert_eq!(visibility, "unlisted", "falls back to the channel default");
    assert_eq!(key, source_key);
}

#[tokio::test]
async fn create_upload_rejects_unknown_kind_and_type() {
    let h = Harness::new().await;
    let (_, _, token) = h.user().await;

    let (status, _) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(json!({ "kind": "live", "title": "x", "size_bytes": 10 })),
        )
        .await;
    assert!(status.is_client_error(), "unknown kind: {status}");

    let (status, _) = h
        .call(
            Method::POST,
            "/api/v1/videos/uploads",
            Some(&token),
            Some(json!({ "kind": "video", "title": "x", "size_bytes": 10, "content_type": "image/png" })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

// ---------------------------------------------------------------- finalize --

#[tokio::test]
async fn finalize_twice_enqueues_one_job() {
    let h = Harness::new().await;
    let (uid, _, token) = h.user().await;
    let v = h.video(uid, "video", "uploaded", "public").await;
    let uri = format!("/api/v1/videos/{v}/finalize");

    let (s1, b1) = h.call(Method::POST, &uri, Some(&token), None).await;
    let (s2, b2) = h.call(Method::POST, &uri, Some(&token), None).await;

    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(b1["status"], "processing");
    assert_eq!(b2["status"], "processing");

    let jobs: Vec<(String, i32)> =
        sqlx::query_as("SELECT state, attempts FROM video_jobs WHERE video_id = $1")
            .bind(v)
            .fetch_all(&h.db)
            .await
            .unwrap();
    assert_eq!(jobs, vec![("queued".to_string(), 0)]);
}

#[tokio::test]
async fn finalize_does_not_rewind_a_ready_video() {
    let h = Harness::new().await;
    let (uid, _, token) = h.user().await;
    let v = h.video(uid, "video", "ready", "public").await;

    let (status, body) = h
        .call(
            Method::POST,
            &format!("/api/v1/videos/{v}/finalize"),
            Some(&token),
            None,
        )
        .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["status"], "ready");
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM video_jobs WHERE video_id = $1")
        .bind(v)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(jobs, 0);
}

#[tokio::test]
async fn finalize_by_non_owner_is_404() {
    let h = Harness::new().await;
    let (owner, _, _) = h.user().await;
    let (_, _, other) = h.user().await;
    let v = h.video(owner, "video", "uploaded", "public").await;

    let (status, _) = h
        .call(
            Method::POST,
            &format!("/api/v1/videos/{v}/finalize"),
            Some(&other),
            None,
        )
        .await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM video_jobs WHERE video_id = $1")
        .bind(v)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(jobs, 0);
}

// -------------------------------------------------------------- visibility --

#[tokio::test]
async fn private_video_404s_for_non_owner() {
    let h = Harness::new().await;
    let (owner, _, owner_token) = h.user().await;
    let (_, _, other) = h.user().await;
    let v = h.video(owner, "video", "ready", "private").await;
    let uri = format!("/api/v1/videos/{v}");

    let (status, _) = h.call(Method::GET, &uri, Some(&other), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "other user");
    let (status, _) = h.call(Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "anonymous");
    let (status, body) = h.call(Method::GET, &uri, Some(&owner_token), None).await;
    assert_eq!(status, StatusCode::OK, "owner: {body}");
    assert_eq!(body["visibility"], "private");
}

#[tokio::test]
async fn unlisted_video_reachable_by_id() {
    let h = Harness::new().await;
    let (owner, name, _) = h.user().await;
    let v = h.video(owner, "video", "ready", "unlisted").await;

    let (status, body) = h
        .call(Method::GET, &format!("/api/v1/videos/{v}"), None, None)
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["id"], v.to_string());

    let (status, body) = h
        .call(
            Method::GET,
            &format!("/api/v1/profiles/{name}/videos"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["items"], json!([]), "unlisted is not listed");
}

#[tokio::test]
async fn unfinished_video_404s_for_non_owner() {
    let h = Harness::new().await;
    let (owner, _, owner_token) = h.user().await;
    let v = h.video(owner, "video", "processing", "public").await;
    let uri = format!("/api/v1/videos/{v}");

    let (status, _) = h.call(Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, body) = h.call(Method::GET, &uri, Some(&owner_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["status"], "processing");
    assert_eq!(body["hls_url"], Value::Null);
}

#[tokio::test]
async fn video_dto_resolves_urls_and_counts() {
    let h = Harness::new().await;
    let (owner, name, _) = h.user().await;
    let (viewer, _, viewer_token) = h.user().await;
    let v = h.video(owner, "reel", "ready", "public").await;
    sqlx::query("INSERT INTO likes (user_id, video_id) VALUES ($1, $2)")
        .bind(viewer)
        .bind(v)
        .execute(&h.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO comments (video_id, author_id, body) VALUES ($1, $2, 'nice')")
        .bind(v)
        .bind(viewer)
        .execute(&h.db)
        .await
        .unwrap();
    sqlx::query("INSERT INTO video_views (video_id, viewer_id, watched_ms) VALUES ($1, $2, 10), ($1, NULL, 20)")
        .bind(v)
        .bind(viewer)
        .execute(&h.db)
        .await
        .unwrap();

    let (status, body) = h
        .call(
            Method::GET,
            &format!("/api/v1/videos/{v}"),
            Some(&viewer_token),
            None,
        )
        .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "reel");
    assert_eq!(body["author"]["id"], owner.to_string());
    assert_eq!(body["author"]["username"], name);
    assert_eq!(
        body["hls_url"],
        "https://cdn.example.test/videos/x/hls/master.m3u8"
    );
    assert_eq!(
        body["thumbnail_url"],
        "https://cdn.example.test/videos/x/thumb.jpg"
    );
    assert_eq!(body["duration_ms"], 12000);
    assert_eq!(
        (body["width"].clone(), body["height"].clone()),
        (json!(1280), json!(720))
    );
    assert_eq!(body["like_count"], 1);
    assert_eq!(body["comment_count"], 1);
    assert_eq!(body["view_count"], 2);
    assert_eq!(body["viewer_has_liked"], true);
    assert!(body["published_at"].is_string());
    assert!(body.get("source_key").is_none(), "source key is internal");

    let (_, anon) = h
        .call(Method::GET, &format!("/api/v1/videos/{v}"), None, None)
        .await;
    assert_eq!(anon["viewer_has_liked"], false);
}

#[tokio::test]
async fn get_unknown_video_is_404() {
    let h = Harness::new().await;
    let (status, _) = h
        .call(
            Method::GET,
            &format!("/api/v1/videos/{}", Uuid::new_v4()),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ------------------------------------------------------------------- patch --

#[tokio::test]
async fn patch_visibility_owner_only() {
    let h = Harness::new().await;
    let (owner, _, owner_token) = h.user().await;
    let (_, _, other) = h.user().await;
    let v = h.video(owner, "video", "ready", "public").await;
    let uri = format!("/api/v1/videos/{v}");

    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&other),
            Some(json!({ "visibility": "private" })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "visible but not yours");
    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            None,
            Some(json!({ "visibility": "private" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (status, body) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&owner_token),
            Some(json!({ "visibility": "private", "title": "New", "description": "Desc" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["visibility"], "private");
    assert_eq!(body["title"], "New");
    assert_eq!(body["description"], "Desc");

    // Now private: the other user cannot even learn it exists.
    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&other),
            Some(json!({ "visibility": "public" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn patch_leaves_omitted_fields_alone() {
    let h = Harness::new().await;
    let (owner, _, token) = h.user().await;
    let v = h.video(owner, "video", "ready", "public").await;

    let (status, body) = h
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{v}"),
            Some(&token),
            Some(json!({ "description": "only this" })),
        )
        .await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["title"], "A title");
    assert_eq!(body["visibility"], "public");
    assert_eq!(body["description"], "only this");
}

#[tokio::test]
async fn patch_rejects_invalid_values() {
    let h = Harness::new().await;
    let (owner, _, token) = h.user().await;
    let v = h.video(owner, "video", "ready", "public").await;
    let uri = format!("/api/v1/videos/{v}");

    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&token),
            Some(json!({ "visibility": "friends" })),
        )
        .await;
    assert!(status.is_client_error(), "bad visibility: {status}");

    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&token),
            Some(json!({ "title": "x".repeat(101) })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = h
        .call(
            Method::PATCH,
            &uri,
            Some(&token),
            Some(json!({ "title": "   " })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "long videos need a title");
}

// ------------------------------------------------------------------ delete --

#[tokio::test]
async fn delete_is_owner_only_and_removes_stored_objects() {
    let h = Harness::new().await;
    let (owner, _, owner_token) = h.user().await;
    let (_, _, other) = h.user().await;
    let v = h.video(owner, "video", "ready", "public").await;
    let uri = format!("/api/v1/videos/{v}");

    let (status, _) = h.call(Method::DELETE, &uri, Some(&other), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    let (status, _) = h.call(Method::DELETE, &uri, Some(&owner_token), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM videos WHERE id = $1")
        .bind(v)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(left, 0);
    let deleted = h.storage.deleted.lock().unwrap().clone();
    for key in [
        "videos/src.mp4",
        "videos/x/hls/master.m3u8",
        "videos/x/thumb.jpg",
    ] {
        assert!(
            deleted.iter().any(|k| k == key),
            "{key} not deleted: {deleted:?}"
        );
    }

    let (status, _) = h.call(Method::DELETE, &uri, Some(&owner_token), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ------------------------------------------------------------ profile list --

#[tokio::test]
async fn profile_list_shows_only_ready_public_videos_paginated() {
    let h = Harness::new().await;
    let (owner, name, owner_token) = h.user().await;
    let mut public = Vec::new();
    for _ in 0..3 {
        public.push(h.video(owner, "video", "ready", "public").await);
    }
    let reel = h.video(owner, "reel", "ready", "public").await;
    h.video(owner, "video", "ready", "private").await;
    h.video(owner, "video", "ready", "unlisted").await;
    h.video(owner, "video", "processing", "public").await;
    h.video(owner, "video", "failed", "public").await;

    // Owner sees the same channel page as everyone else (Studio is for management).
    let mut seen = Vec::new();
    let mut uri = format!("/api/v1/profiles/{name}/videos?limit=2");
    loop {
        let (status, body) = h.call(Method::GET, &uri, Some(&owner_token), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        for item in body["items"].as_array().unwrap() {
            seen.push(item["id"].as_str().unwrap().parse::<Uuid>().unwrap());
        }
        match body["next_cursor"].as_str() {
            Some(c) => uri = format!("/api/v1/profiles/{name}/videos?limit=2&cursor={c}"),
            None => break,
        }
    }
    let mut expected = public.clone();
    expected.push(reel);
    expected.sort();
    let mut sorted = seen.clone();
    sorted.sort();
    assert_eq!(sorted, expected, "no duplicates, nothing hidden leaks");

    let (_, body) = h
        .call(
            Method::GET,
            &format!("/api/v1/profiles/{name}/videos?kind=reel"),
            None,
            None,
        )
        .await;
    let ids: Vec<&str> = body["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![reel.to_string()]);
}

#[tokio::test]
async fn concurrent_finalize_enqueues_one_job() {
    let h = Harness::new().await;
    let (uid, _, token) = h.user().await;
    let v = h.video(uid, "video", "uploaded", "public").await;
    let uri = format!("/api/v1/videos/{v}/finalize");

    // Fire the calls on separate tasks so they really race in Postgres.
    let tasks: Vec<_> = (0..8)
        .map(|_| {
            let app = h.app.clone();
            let req = Request::builder()
                .method(Method::POST)
                .uri(uri.clone())
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            tokio::spawn(async move { app.oneshot(req).await.unwrap().status() })
        })
        .collect();
    for t in tasks {
        assert_eq!(t.await.unwrap(), StatusCode::OK);
    }

    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM video_jobs WHERE video_id = $1")
        .bind(v)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(jobs, 1);
}

// ------------------------------------------------- visibility rule parity --

/// `visible_to` (SQL) and `can_view` (Rust) must agree for every visibility ×
/// status × viewer × scope combination: feeds and Studio reuse the SQL, unit
/// tests pin the Rust.
#[tokio::test]
async fn visible_to_sql_matches_can_view_for_every_combination() {
    use circleup_backend::features::videos::repository::{
        can_view, visible_to, AccessFacts, Scope,
    };

    let h = Harness::new().await;
    let (owner, _, _) = h.user().await;
    let (other, _, _) = h.user().await;

    let mut videos = Vec::new();
    for vis in ["public", "unlisted", "private"] {
        for st in ["uploaded", "processing", "ready", "failed"] {
            let id = h.video(owner, "video", st, vis).await;
            videos.push((
                id,
                AccessFacts {
                    author_id: owner,
                    visibility: vis.into(),
                    status: st.into(),
                },
            ));
        }
    }

    for scope in [Scope::Direct, Scope::Listed] {
        let sql = format!(
            "SELECT v.id FROM videos v WHERE v.author_id = $2 AND {}",
            visible_to("v", "$1", scope)
        );
        for viewer in [Some(owner), Some(other), None] {
            let mut got: Vec<Uuid> = sqlx::query_scalar(&sql)
                .bind(viewer)
                .bind(owner)
                .fetch_all(&h.db)
                .await
                .unwrap();
            got.sort();
            let mut want: Vec<Uuid> = videos
                .iter()
                .filter(|(_, f)| can_view(f, viewer, scope))
                .map(|(id, _)| *id)
                .collect();
            want.sort();
            assert_eq!(got, want, "scope {scope:?}, viewer {viewer:?}");
        }
    }
}
