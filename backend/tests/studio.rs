//! Integration tests for the `views` and `studio` slices: the real Axum router
//! against a real Postgres (`DATABASE_URL`, e.g. `circleup_test_06`).
//!
//! Videos are seeded with SQL so these tests do not depend on the videos
//! slice. Every test creates its own users, so tests run in parallel safely.
//!
//! Run with: `cargo test --test studio`

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use circleup_backend::core::auth::jwt::JwtService;
use circleup_backend::core::config::Config;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use circleup_backend::{app, core::error::AppError};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------- harness --

/// Storage stub: URLs are deterministic, nothing touches the network.
struct NullStorage;

#[async_trait::async_trait]
impl StorageService for NullStorage {
    async fn upload(&self, key: &str, _ct: &str, _bytes: Vec<u8>) -> Result<String, AppError> {
        Ok(key.to_string())
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        Ok(PresignedUpload {
            url: format!("https://example.test/{key}"),
            method: "PUT",
            headers: vec![("content-type".into(), ct.into())],
            key: key.to_string(),
            expires_in: 900,
        })
    }
    fn get_url(&self, key: &str) -> String {
        format!("https://cdn.example.test/{key}")
    }
    async fn delete(&self, _key: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct TestApp {
    router: Router,
    db: PgPool,
    jwt: JwtService,
}

struct User {
    id: Uuid,
    token: String,
}

impl TestApp {
    async fn new() -> Self {
        let _ = dotenvy::dotenv();
        let config = Config::from_env().expect("test env (DATABASE_URL, JWT_SECRET)");
        let db = circleup_backend::core::db::connect(&config)
            .await
            .expect("connect to test db");
        sqlx::migrate!("./migrations")
            .run(&db)
            .await
            .expect("migrations");
        let jwt = JwtService::new(config.jwt.clone());
        let state = AppState::from_parts(config, db.clone(), Arc::new(NullStorage));
        TestApp {
            router: app::router(state),
            db,
            jwt,
        }
    }

    async fn user(&self) -> User {
        let tag = Uuid::new_v4().simple().to_string();
        let username = format!("u{}", &tag[..12]);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash) VALUES ($1, $2, 'x') RETURNING id",
        )
        .bind(&username)
        .bind(format!("{username}@example.test"))
        .fetch_one(&self.db)
        .await
        .unwrap();
        let token = self.jwt.issue_pair(id).unwrap().access_token;
        User { id, token }
    }

    /// Seed a video row directly (the videos slice is built elsewhere).
    async fn video(&self, author: &User, kind: &str, visibility: &str, status: &str) -> Uuid {
        sqlx::query_scalar(
            r#"INSERT INTO videos (author_id, kind, title, status, visibility, thumbnail_key,
                                   duration_ms, published_at)
               VALUES ($1, $2, $3, $4, $5, $6, 600000,
                       CASE WHEN $4 = 'ready' THEN now() END)
               RETURNING id"#,
        )
        .bind(author.id)
        .bind(kind)
        .bind(format!("{kind} {visibility}"))
        .bind(status)
        .bind(visibility)
        .bind(format!("thumbs/{}.jpg", Uuid::new_v4()))
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn post(&self, author: &User, caption: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO posts (author_id, image_key, caption) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(author.id)
        .bind(format!("posts/{}.jpg", Uuid::new_v4()))
        .bind(caption)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn view_rows(&self, video_id: Uuid) -> Vec<(Option<Uuid>, i32)> {
        sqlx::query_as(
            "SELECT viewer_id, watched_ms FROM video_views WHERE video_id = $1 ORDER BY created_at",
        )
        .bind(video_id)
        .fetch_all(&self.db)
        .await
        .unwrap()
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        user: Option<&User>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(u) = user {
            req = req.header(header::AUTHORIZATION, format!("Bearer {}", u.token));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let json = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, json)
    }

    async fn record_view(
        &self,
        video: Uuid,
        user: Option<&User>,
        watched_ms: i64,
    ) -> (StatusCode, Value) {
        self.call(
            Method::POST,
            &format!("/api/v1/videos/{video}/views"),
            user,
            Some(json!({ "watched_ms": watched_ms })),
        )
        .await
    }
}

// ------------------------------------------------------------------ views --

#[tokio::test]
async fn view_deduped_within_window() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let viewer = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;

    let (s1, b1) = t.record_view(video, Some(&viewer), 1_000).await;
    let (s2, b2) = t.record_view(video, Some(&viewer), 5_000).await;

    assert_eq!(s1, StatusCode::OK);
    assert_eq!(b1["counted"], true);
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(b2["counted"], false);
    // One counted view; the later report raises its watch time.
    assert_eq!(t.view_rows(video).await, vec![(Some(viewer.id), 5_000)]);
}

#[tokio::test]
async fn view_counts_again_after_window_expires() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let viewer = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;
    sqlx::query(
        "INSERT INTO video_views (video_id, viewer_id, watched_ms, created_at)
         VALUES ($1, $2, 100, now() - interval '31 minutes')",
    )
    .bind(video)
    .bind(viewer.id)
    .execute(&t.db)
    .await
    .unwrap();

    let (_, body) = t.record_view(video, Some(&viewer), 2_000).await;

    assert_eq!(body["counted"], true);
    assert_eq!(t.view_rows(video).await.len(), 2);
}

#[tokio::test]
async fn anonymous_views_are_allowed_and_each_counted() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let video = t.video(&creator, "reel", "public", "ready").await;

    let (s1, b1) = t.record_view(video, None, 1_000).await;
    let (_, b2) = t.record_view(video, None, 1_000).await;

    assert_eq!(s1, StatusCode::OK);
    assert_eq!(b1["counted"], true);
    assert_eq!(b2["counted"], true);
    assert_eq!(t.view_rows(video).await, vec![(None, 1_000), (None, 1_000)]);
}

#[tokio::test]
async fn watched_ms_is_clamped_to_video_duration() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await; // 600 000 ms

    t.record_view(video, None, 9_999_999).await;

    assert_eq!(t.view_rows(video).await, vec![(None, 600_000)]);
}

#[tokio::test]
async fn private_video_view_404s_for_non_owner_but_counts_for_owner() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let stranger = t.user().await;
    let video = t.video(&creator, "video", "private", "ready").await;

    let (anon, _) = t.record_view(video, None, 1_000).await;
    let (other, _) = t.record_view(video, Some(&stranger), 1_000).await;
    let (owner, _) = t.record_view(video, Some(&creator), 1_000).await;

    assert_eq!(anon, StatusCode::NOT_FOUND);
    assert_eq!(other, StatusCode::NOT_FOUND);
    assert_eq!(owner, StatusCode::OK);
    assert_eq!(t.view_rows(video).await, vec![(Some(creator.id), 1_000)]);
}

#[tokio::test]
async fn unlisted_video_view_is_recorded() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let video = t.video(&creator, "video", "unlisted", "ready").await;

    let (status, _) = t.record_view(video, None, 1_000).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(t.view_rows(video).await.len(), 1);
}

#[tokio::test]
async fn view_of_unready_or_missing_video_404s() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let processing = t.video(&creator, "video", "public", "processing").await;

    let (s1, _) = t.record_view(processing, Some(&creator), 1_000).await;
    let (s2, _) = t.record_view(Uuid::new_v4(), None, 1_000).await;

    assert_eq!(s1, StatusCode::NOT_FOUND);
    assert_eq!(s2, StatusCode::NOT_FOUND);
    assert!(t.view_rows(processing).await.is_empty());
}

#[tokio::test]
async fn negative_watched_ms_is_rejected() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;

    let (status, body) = t.record_view(video, None, -5).await;

    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["code"], "bad_request");
    assert!(t.view_rows(video).await.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn concurrent_reports_from_one_viewer_count_once() {
    let t = Arc::new(TestApp::new().await);
    let creator = t.user().await;
    let viewer = Arc::new(t.user().await);
    let video = t.video(&creator, "video", "public", "ready").await;

    let calls = (0..8i64).map(|i| {
        let (t, viewer) = (t.clone(), viewer.clone());
        tokio::spawn(async move { t.record_view(video, Some(&viewer), 1_000 + i).await })
    });
    let results = futures_join(calls).await;

    let counted = results.iter().filter(|(_, b)| b["counted"] == true).count();
    assert_eq!(counted, 1);
    assert_eq!(t.view_rows(video).await, vec![(Some(viewer.id), 1_007)]);
}

async fn futures_join<T: Send + 'static>(
    handles: impl Iterator<Item = tokio::task::JoinHandle<T>>,
) -> Vec<T> {
    let mut out = Vec::new();
    for h in handles.collect::<Vec<_>>() {
        out.push(h.await.unwrap());
    }
    out
}

// ----------------------------------------------------------------- studio --

impl TestApp {
    async fn get(&self, uri: &str, user: &User) -> (StatusCode, Value) {
        self.call(Method::GET, uri, Some(user), None).await
    }

    async fn view_at(&self, video: Uuid, watched_ms: i32, days_ago: i32) {
        sqlx::query(
            "INSERT INTO video_views (video_id, watched_ms, created_at)
             VALUES ($1, $2, now() - make_interval(days => $3))",
        )
        .bind(video)
        .bind(watched_ms)
        .bind(days_ago)
        .execute(&self.db)
        .await
        .unwrap();
    }

    async fn follow(&self, follower: &User, followee: &User, days_ago: i32) {
        sqlx::query(
            "INSERT INTO follows (follower_id, followee_id, created_at)
             VALUES ($1, $2, now() - make_interval(days => $3))",
        )
        .bind(follower.id)
        .bind(followee.id)
        .bind(days_ago)
        .execute(&self.db)
        .await
        .unwrap();
    }

    async fn comment(
        &self,
        author: &User,
        post: Option<Uuid>,
        video: Option<Uuid>,
        body: &str,
    ) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO comments (author_id, post_id, video_id, body) VALUES ($1, $2, $3, $4)
             RETURNING id",
        )
        .bind(author.id)
        .bind(post)
        .bind(video)
        .bind(body)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    /// UTC date `days_ago` days back, as the API formats it.
    async fn utc_date(&self, days_ago: i32) -> String {
        sqlx::query_scalar("SELECT to_char((now() AT TIME ZONE 'UTC')::date - $1, 'YYYY-MM-DD')")
            .bind(days_ago)
            .fetch_one(&self.db)
            .await
            .unwrap()
    }
}

fn ids(items: &Value) -> Vec<String> {
    items
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn studio_endpoints_require_sign_in() {
    let t = TestApp::new().await;
    for uri in [
        "/api/v1/studio/dashboard",
        "/api/v1/studio/content",
        "/api/v1/studio/analytics",
        "/api/v1/studio/comments",
        "/api/v1/studio/settings",
    ] {
        let (status, _) = t.call(Method::GET, uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }
    let (status, _) = t
        .call(
            Method::PATCH,
            "/api/v1/studio/settings",
            None,
            Some(json!({"bio": "x"})),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn analytics_zero_state_returns_zeros() {
    let t = TestApp::new().await;
    let creator = t.user().await;

    let (status, body) = t.get("/api/v1/studio/analytics?range=7d", &creator).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["totals"],
        json!({"views": 0, "watch_time_ms": 0, "subscribers_gained": 0})
    );
    let series = body["series"].as_array().unwrap();
    assert_eq!(series.len(), 7);
    assert!(series
        .iter()
        .all(|d| d["views"] == 0 && d["watch_time_ms"] == 0));
    assert_eq!(series[0]["date"], t.utc_date(6).await);
    assert_eq!(series[6]["date"], t.utc_date(0).await);
    assert_eq!(body["top_content"], json!([]));
}

#[tokio::test]
async fn analytics_range_excludes_older_rows() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let fan = t.user().await;
    let old_fan = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;
    t.view_at(video, 1_000, 0).await;
    t.view_at(video, 2_000, 3).await;
    t.view_at(video, 4_000, 3).await;
    t.view_at(video, 8_000, 10).await; // outside 7d, inside 28d
    t.follow(&fan, &creator, 1).await;
    t.follow(&old_fan, &creator, 20).await;

    let (_, week) = t.get("/api/v1/studio/analytics?range=7d", &creator).await;
    let (_, month) = t.get("/api/v1/studio/analytics?range=28d", &creator).await;

    assert_eq!(
        week["totals"],
        json!({"views": 3, "watch_time_ms": 7_000, "subscribers_gained": 1})
    );
    let day3 = t.utc_date(3).await;
    let point = week["series"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["date"] == day3)
        .unwrap();
    assert_eq!(point["views"], 2);
    assert_eq!(point["watch_time_ms"], 6_000);

    assert_eq!(month["series"].as_array().unwrap().len(), 28);
    assert_eq!(
        month["totals"],
        json!({"views": 4, "watch_time_ms": 15_000, "subscribers_gained": 2})
    );
}

#[tokio::test]
async fn analytics_top_content_ranks_by_views_in_range() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let a = t.video(&creator, "video", "public", "ready").await;
    let b = t.video(&creator, "reel", "private", "ready").await;
    let quiet = t.video(&creator, "video", "public", "ready").await;
    t.view_at(a, 100, 1).await;
    for _ in 0..3 {
        t.view_at(b, 100, 2).await;
    }
    t.view_at(quiet, 100, 40).await; // only outside the range

    let (_, body) = t.get("/api/v1/studio/analytics?range=28d", &creator).await;

    let top = &body["top_content"];
    assert_eq!(ids(top), vec![b.to_string(), a.to_string()]);
    assert_eq!(top[0]["views"], 3);
    assert_eq!(top[0]["watch_time_ms"], 300);
    assert_eq!(top[0]["kind"], "reel");
    assert!(top[0]["thumbnail_url"]
        .as_str()
        .unwrap()
        .starts_with("https://cdn.example.test/thumbs/"));
}

#[tokio::test]
async fn analytics_rejects_unknown_range() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let (status, _) = t.get("/api/v1/studio/analytics?range=1y", &creator).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn dashboard_zero_state_returns_zeros() {
    let t = TestApp::new().await;
    let creator = t.user().await;

    let (status, body) = t.get("/api/v1/studio/dashboard", &creator).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["subscribers"], 0);
    assert_eq!(
        body["totals"],
        json!({"views": 0, "watch_time_ms": 0, "videos": 0, "posts": 0})
    );
    assert_eq!(
        body["last_28_days"],
        json!({"views": 0, "watch_time_ms": 0, "subscribers_gained": 0})
    );
    assert_eq!(body["recent_content"], json!([]));
    assert_eq!(body["latest_comments"], json!([]));
}

#[tokio::test]
async fn dashboard_summarises_the_creators_channel() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let fan = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;
    let reel = t.video(&creator, "reel", "unlisted", "ready").await;
    t.post(&creator, "a photo").await;
    t.view_at(video, 1_000, 1).await;
    t.view_at(reel, 500, 60).await; // lifetime only
    t.follow(&fan, &creator, 2).await;
    t.comment(&fan, None, Some(video), "nice").await;

    let (_, body) = t.get("/api/v1/studio/dashboard", &creator).await;

    assert_eq!(body["subscribers"], 1);
    assert_eq!(
        body["totals"],
        json!({"views": 2, "watch_time_ms": 1_500, "videos": 2, "posts": 1})
    );
    assert_eq!(
        body["last_28_days"],
        json!({"views": 1, "watch_time_ms": 1_000, "subscribers_gained": 1})
    );
    assert_eq!(
        ids(&body["recent_content"]),
        vec![reel.to_string(), video.to_string()]
    );
    assert_eq!(body["recent_content"][1]["view_count"], 1);
    assert_eq!(body["latest_comments"][0]["body"], "nice");
}

#[tokio::test]
async fn studio_content_includes_posts_as_deletable_only() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let fan = t.user().await;
    let video = t.video(&creator, "video", "private", "ready").await;
    let post = t.post(&creator, "sunset").await;
    t.comment(&fan, Some(post), None, "wow").await;
    sqlx::query("INSERT INTO likes (user_id, post_id) VALUES ($1, $2)")
        .bind(fan.id)
        .bind(post)
        .execute(&t.db)
        .await
        .unwrap();

    let (status, body) = t.get("/api/v1/studio/content", &creator).await;

    assert_eq!(status, StatusCode::OK);
    let items = &body["items"];
    assert_eq!(ids(items), vec![post.to_string(), video.to_string()]);
    let p = &items[0];
    assert_eq!(p["kind"], "post");
    assert_eq!(p["title"], "sunset");
    assert_eq!(p["visibility"], Value::Null);
    assert_eq!(p["status"], Value::Null);
    assert_eq!(p["view_count"], Value::Null);
    assert_eq!(p["like_count"], 1);
    assert_eq!(p["comment_count"], 1);
    assert_eq!(p["can_edit"], false);
    assert_eq!(p["can_delete"], true);
    let v = &items[1];
    assert_eq!(v["kind"], "video");
    assert_eq!(v["visibility"], "private");
    assert_eq!(v["status"], "ready");
    assert_eq!(v["view_count"], 0);
    assert_eq!(v["can_edit"], true);
    assert_eq!(v["can_delete"], true);
}

#[tokio::test]
async fn studio_content_filters_by_kind_and_visibility() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let reel = t.video(&creator, "reel", "public", "ready").await;
    let private_video = t.video(&creator, "video", "private", "ready").await;
    let post = t.post(&creator, "p").await;

    let (_, reels) = t.get("/api/v1/studio/content?kind=reel", &creator).await;
    let (_, posts) = t.get("/api/v1/studio/content?kind=post", &creator).await;
    let (_, private) = t
        .get("/api/v1/studio/content?visibility=private", &creator)
        .await;
    let (bad, _) = t.get("/api/v1/studio/content?kind=live", &creator).await;

    assert_eq!(ids(&reels["items"]), vec![reel.to_string()]);
    assert_eq!(ids(&posts["items"]), vec![post.to_string()]);
    assert_eq!(ids(&private["items"]), vec![private_video.to_string()]);
    assert_eq!(bad, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn studio_content_paginates_without_duplicates() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let mut expected = Vec::new();
    for i in 0..5 {
        if i % 2 == 0 {
            expected.push(t.post(&creator, "p").await.to_string());
        } else {
            expected.push(
                t.video(&creator, "video", "public", "ready")
                    .await
                    .to_string(),
            );
        }
    }
    expected.reverse();

    let (_, page1) = t.get("/api/v1/studio/content?limit=2", &creator).await;
    let cursor = page1["next_cursor"].as_str().unwrap();
    let (_, page2) = t
        .get(
            &format!("/api/v1/studio/content?limit=2&cursor={cursor}"),
            &creator,
        )
        .await;
    let cursor = page2["next_cursor"].as_str().unwrap();
    let (_, page3) = t
        .get(
            &format!("/api/v1/studio/content?limit=2&cursor={cursor}"),
            &creator,
        )
        .await;

    let mut seen = ids(&page1["items"]);
    seen.extend(ids(&page2["items"]));
    seen.extend(ids(&page3["items"]));
    assert_eq!(seen, expected);
    assert_eq!(page3["next_cursor"], Value::Null);
}

#[tokio::test]
async fn studio_content_shows_why_a_video_failed() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let video = t.video(&creator, "video", "public", "failed").await;
    sqlx::query(
        "INSERT INTO video_jobs (video_id, state, attempts, last_error)
         VALUES ($1, 'failed', 3, 'no video stream')",
    )
    .bind(video)
    .execute(&t.db)
    .await
    .unwrap();

    let (_, body) = t.get("/api/v1/studio/content", &creator).await;

    assert_eq!(body["items"][0]["status"], "failed");
    assert_eq!(body["items"][0]["failure_reason"], "no video stream");
}

#[tokio::test]
async fn studio_comments_lists_comments_across_own_content_newest_first() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let fan = t.user().await;
    let other = t.user().await;
    let video = t.video(&creator, "reel", "public", "ready").await;
    let post = t.post(&creator, "my post").await;
    let others_post = t.post(&other, "not mine").await;
    let first = t.comment(&fan, Some(post), None, "first").await;
    let second = t.comment(&fan, None, Some(video), "second").await;
    let reply = t.comment(&creator, None, Some(video), "thanks").await;
    sqlx::query("UPDATE comments SET parent_id = $1 WHERE id = $2")
        .bind(second)
        .bind(reply)
        .execute(&t.db)
        .await
        .unwrap();
    t.comment(&fan, Some(others_post), None, "elsewhere").await;

    let (status, body) = t.get("/api/v1/studio/comments", &creator).await;

    assert_eq!(status, StatusCode::OK);
    let items = &body["items"];
    assert_eq!(
        ids(items),
        vec![reply.to_string(), second.to_string(), first.to_string()]
    );
    assert_eq!(items[0]["parent_id"], second.to_string());
    assert_eq!(
        items[1]["target"],
        json!({"kind": "reel", "id": video.to_string(), "title": "reel public"})
    );
    assert_eq!(
        items[2]["target"],
        json!({"kind": "post", "id": post.to_string(), "title": "my post"})
    );
    assert_eq!(items[2]["author"]["id"], fan.id.to_string());
}

#[tokio::test]
async fn studio_endpoints_scoped_to_owner() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let other = t.user().await;
    let fan = t.user().await;
    let video = t.video(&creator, "video", "public", "ready").await;
    t.post(&creator, "mine").await;
    t.view_at(video, 1_000, 1).await;
    t.follow(&fan, &creator, 1).await;
    t.comment(&fan, None, Some(video), "hey").await;

    let (_, dash) = t.get("/api/v1/studio/dashboard", &other).await;
    let (_, content) = t.get("/api/v1/studio/content", &other).await;
    let (_, analytics) = t.get("/api/v1/studio/analytics", &other).await;
    let (_, comments) = t.get("/api/v1/studio/comments", &other).await;

    assert_eq!(dash["subscribers"], 0);
    assert_eq!(dash["totals"]["views"], 0);
    assert_eq!(dash["recent_content"], json!([]));
    assert_eq!(content["items"], json!([]));
    assert_eq!(analytics["totals"]["views"], 0);
    assert_eq!(analytics["totals"]["subscribers_gained"], 0);
    assert_eq!(comments["items"], json!([]));
}

#[tokio::test]
async fn studio_settings_get_returns_channel_defaults() {
    let t = TestApp::new().await;
    let creator = t.user().await;

    let (status, body) = t.get("/api/v1/studio/settings", &creator).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["display_name"], Value::Null);
    assert_eq!(body["bio"], "");
    assert_eq!(body["avatar_key"], Value::Null);
    assert_eq!(body["avatar_url"], Value::Null);
    assert_eq!(body["banner_key"], Value::Null);
    assert_eq!(body["banner_url"], Value::Null);
    assert_eq!(body["default_visibility"], "public");
}

#[tokio::test]
async fn studio_settings_patch_updates_only_given_fields() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    let other = t.user().await;

    let (status, body) = t
        .call(
            Method::PATCH,
            "/api/v1/studio/settings",
            Some(&creator),
            Some(json!({
                "display_name": "Creator",
                "bio": "I make videos",
                "avatar_key": "avatars/me.jpg",
                "banner_key": "banners/me.jpg",
                "default_visibility": "unlisted"
            })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["avatar_url"],
        "https://cdn.example.test/avatars/me.jpg"
    );
    assert_eq!(
        body["banner_url"],
        "https://cdn.example.test/banners/me.jpg"
    );

    let (_, body) = t
        .call(
            Method::PATCH,
            "/api/v1/studio/settings",
            Some(&creator),
            Some(json!({ "banner_key": null })),
        )
        .await;

    assert_eq!(body["display_name"], "Creator");
    assert_eq!(body["bio"], "I make videos");
    assert_eq!(body["avatar_key"], "avatars/me.jpg");
    assert_eq!(body["banner_key"], Value::Null);
    assert_eq!(body["default_visibility"], "unlisted");
    let (_, others) = t.get("/api/v1/studio/settings", &other).await;
    assert_eq!(others["default_visibility"], "public");
    assert_eq!(others["display_name"], Value::Null);
}

#[tokio::test]
async fn studio_settings_patch_rejects_invalid_values() {
    let t = TestApp::new().await;
    let creator = t.user().await;
    for bad in [
        json!({ "default_visibility": "friends" }),
        json!({ "avatar_key": "https://evil.test/x.jpg" }),
        json!({ "bio": "x".repeat(501) }),
    ] {
        let (status, _) = t
            .call(
                Method::PATCH,
                "/api/v1/studio/settings",
                Some(&creator),
                Some(bad.clone()),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let (_, body) = t.get("/api/v1/studio/settings", &creator).await;
    assert_eq!(body["default_visibility"], "public");
}
