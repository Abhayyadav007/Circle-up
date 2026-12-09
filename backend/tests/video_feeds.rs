//! Integration tests for the reels/videos feeds, the mixed home feed and video
//! title search: the real Axum router against a real Postgres (`DATABASE_URL`).
//!
//! Tests share the `public` schema with other test binaries running in
//! parallel, so global lists (reels, videos, anonymous feed) are always read in
//! full and filtered down to the rows this test created.
//!
//! Run with: `cargo test --test video_feeds`

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::{DateTime, Duration, Utc};
use circleup_backend::app;
use circleup_backend::core::auth::jwt::JwtService;
use circleup_backend::core::config::Config;
use circleup_backend::core::error::AppError;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use http_body_util::BodyExt;
use serde_json::Value;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------- harness --

struct NullStorage;

#[async_trait::async_trait]
impl StorageService for NullStorage {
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
    async fn delete(&self, _key: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct Harness {
    app: Router,
    db: PgPool,
    jwt: JwtService,
}

impl Harness {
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
        Harness {
            app: app::router(state),
            db,
            jwt,
        }
    }

    /// Insert a user and return `(id, access_token)`.
    async fn user(&self) -> (Uuid, String) {
        let name = format!("f{}", &Uuid::new_v4().simple().to_string()[..12]);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash)
             VALUES ($1, $1 || '@example.test', 'x') RETURNING id",
        )
        .bind(&name)
        .fetch_one(&self.db)
        .await
        .unwrap();
        (id, self.jwt.issue_pair(id).unwrap().access_token)
    }

    async fn follow(&self, follower: Uuid, followee: Uuid) {
        sqlx::query("INSERT INTO follows (follower_id, followee_id) VALUES ($1, $2)")
            .bind(follower)
            .bind(followee)
            .execute(&self.db)
            .await
            .unwrap();
    }

    async fn post_at(&self, author: Uuid, at: DateTime<Utc>) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO posts (author_id, image_key, created_at)
             VALUES ($1, 'posts/x/y.jpg', $2) RETURNING id",
        )
        .bind(author)
        .bind(at)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    /// A video published at `at` (if ready). `created_at` is set one hour
    /// earlier, so tests notice if a feed orders by creation instead.
    async fn video_at(
        &self,
        author: Uuid,
        kind: &str,
        status: &str,
        visibility: &str,
        title: &str,
        at: DateTime<Utc>,
    ) -> Uuid {
        let ready = status == "ready";
        sqlx::query_scalar(
            "INSERT INTO videos (author_id, kind, title, status, visibility,
                                 hls_manifest_key, thumbnail_key, created_at, published_at)
             VALUES ($1, $2, $3, $4, $5,
                     CASE WHEN $6 THEN 'videos/x/hls/master.m3u8' END,
                     CASE WHEN $6 THEN 'videos/x/thumb.jpg' END,
                     $7 - interval '1 hour',
                     CASE WHEN $6 THEN $7 END)
             RETURNING id",
        )
        .bind(author)
        .bind(kind)
        .bind(title)
        .bind(status)
        .bind(visibility)
        .bind(ready)
        .bind(at)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn get(&self, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
        let mut req = Request::builder().uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = self
            .app
            .clone()
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// Follow `next_cursor` to the end; returns every item in order.
    async fn all_pages(&self, base: &str, limit: i64, token: Option<&str>) -> Vec<Value> {
        let sep = if base.contains('?') { '&' } else { '?' };
        let mut items = Vec::new();
        let mut uri = format!("{base}{sep}limit={limit}");
        loop {
            let (status, body) = self.get(&uri, token).await;
            assert_eq!(status, StatusCode::OK, "{uri}: {body}");
            items.extend(body["items"].as_array().unwrap().iter().cloned());
            match body["next_cursor"].as_str() {
                Some(c) => uri = format!("{base}{sep}limit={limit}&cursor={c}"),
                None => return items,
            }
        }
    }
}

fn id_of(item: &Value) -> Uuid {
    item["id"].as_str().unwrap().parse().unwrap()
}

/// The ids in `items` that are in `mine`, in feed order.
fn only(items: &[Value], mine: &[Uuid]) -> Vec<Uuid> {
    items
        .iter()
        .map(id_of)
        .filter(|id| mine.contains(id))
        .collect()
}

fn token() -> String {
    format!("tok{}", &Uuid::new_v4().simple().to_string()[..10])
}

// ------------------------------------------------------------------ reels --

#[tokio::test]
async fn reels_feed_excludes_non_ready_and_non_public() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let now = Utc::now();
    let older = h
        .video_at(a, "reel", "ready", "public", "", now - Duration::minutes(5))
        .await;
    let newer = h.video_at(a, "reel", "ready", "public", "", now).await;
    let hidden = vec![
        h.video_at(a, "reel", "ready", "unlisted", "", now).await,
        h.video_at(a, "reel", "ready", "private", "", now).await,
        h.video_at(a, "reel", "processing", "public", "", now).await,
        h.video_at(a, "reel", "failed", "public", "", now).await,
        h.video_at(a, "video", "ready", "public", "long", now).await,
    ];
    let mut mine = vec![older, newer];
    mine.extend(&hidden);

    let items = h.all_pages("/api/v1/reels", 50, None).await;

    assert_eq!(
        only(&items, &mine),
        vec![newer, older],
        "newest published first"
    );
    assert!(items.iter().all(|i| i["kind"] == "reel"));
    let item = items.iter().find(|i| id_of(i) == newer).unwrap();
    assert_eq!(
        item["hls_url"],
        "https://cdn.example.test/videos/x/hls/master.m3u8"
    );
}

#[tokio::test]
async fn reels_feed_rejects_a_bad_cursor() {
    let h = Harness::new().await;
    let (status, _) = h.get("/api/v1/reels?cursor=not-a-cursor", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

// ----------------------------------------------------------------- videos --

#[tokio::test]
async fn videos_feed_search_by_title() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let tok = token();
    let now = Utc::now();
    let cooking = h
        .video_at(
            a,
            "video",
            "ready",
            "public",
            &format!("{tok} Cooking"),
            now - Duration::minutes(1),
        )
        .await;
    let travel = h
        .video_at(
            a,
            "video",
            "ready",
            "public",
            &format!("Travel {}", tok.to_uppercase()),
            now,
        )
        .await;
    h.video_at(a, "video", "ready", "public", "Unrelated", now)
        .await;
    h.video_at(
        a,
        "video",
        "ready",
        "private",
        &format!("{tok} secret"),
        now,
    )
    .await;
    h.video_at(a, "video", "ready", "unlisted", &format!("{tok} link"), now)
        .await;
    h.video_at(a, "reel", "ready", "public", &format!("{tok} reel"), now)
        .await;

    let items = h
        .all_pages(&format!("/api/v1/videos?q={tok}"), 50, None)
        .await;

    let ids: Vec<Uuid> = items.iter().map(id_of).collect();
    assert_eq!(
        ids,
        vec![travel, cooking],
        "case-insensitive, listed videos only"
    );
}

#[tokio::test]
async fn videos_search_treats_wildcards_literally() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let tok = token();
    let now = Utc::now();
    let pct = h
        .video_at(
            a,
            "video",
            "ready",
            "public",
            &format!("{tok} 100% done"),
            now,
        )
        .await;
    h.video_at(
        a,
        "video",
        "ready",
        "public",
        &format!("{tok} 1000 done"),
        now,
    )
    .await;
    h.video_at(a, "video", "ready", "public", &format!("{tok}_x"), now)
        .await;

    let items = h
        .all_pages(&format!("/api/v1/videos?q={tok}%20100%25"), 50, None)
        .await;
    assert_eq!(items.iter().map(id_of).collect::<Vec<_>>(), vec![pct]);

    let items = h
        .all_pages(&format!("/api/v1/videos?q={tok}_"), 50, None)
        .await;
    assert_eq!(items.len(), 1, "underscore is literal: {items:?}");
}

#[tokio::test]
async fn videos_feed_without_query_lists_ready_public_long_videos() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let now = Utc::now();
    let shown = h
        .video_at(a, "video", "ready", "public", "Shown", now)
        .await;
    let mine = vec![
        shown,
        h.video_at(a, "video", "ready", "private", "Private", now)
            .await,
        h.video_at(a, "video", "uploaded", "public", "Uploading", now)
            .await,
        h.video_at(a, "reel", "ready", "public", "A reel", now)
            .await,
    ];

    let items = h.all_pages("/api/v1/videos", 50, None).await;

    assert_eq!(only(&items, &mine), vec![shown]);
    assert!(items.iter().all(|i| i["kind"] == "video"));
}

#[tokio::test]
async fn search_videos_endpoint_matches_titles() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let tok = token();
    let v = h
        .video_at(
            a,
            "video",
            "ready",
            "public",
            &format!("How to {tok}"),
            Utc::now(),
        )
        .await;
    h.video_at(
        a,
        "video",
        "ready",
        "private",
        &format!("{tok} private"),
        Utc::now(),
    )
    .await;

    let (status, body) = h.get(&format!("/api/v1/search/videos?q={tok}"), None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let ids: Vec<Uuid> = body.as_array().unwrap().iter().map(id_of).collect();
    assert_eq!(ids, vec![v]);

    let (status, body) = h.get("/api/v1/search/videos?q=a", None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, Value::Array(vec![]), "too-short terms return nothing");
}

// ------------------------------------------------------------- home feed --

#[tokio::test]
async fn home_feed_mixes_kinds_in_time_order() {
    let h = Harness::new().await;
    let (me, my_token) = h.user().await;
    let (friend, _) = h.user().await;
    let (stranger, _) = h.user().await;
    h.follow(me, friend).await;
    let t = Utc::now() - Duration::hours(1);

    let post = h.post_at(friend, t).await;
    let reel = h
        .video_at(
            friend,
            "reel",
            "ready",
            "public",
            "",
            t + Duration::minutes(1),
        )
        .await;
    let video = h
        .video_at(
            friend,
            "video",
            "ready",
            "public",
            "Long one",
            t + Duration::minutes(2),
        )
        .await;
    h.video_at(
        friend,
        "video",
        "ready",
        "private",
        "Hidden",
        t + Duration::minutes(3),
    )
    .await;
    h.video_at(
        friend,
        "video",
        "ready",
        "unlisted",
        "Link",
        t + Duration::minutes(3),
    )
    .await;
    h.video_at(
        friend,
        "video",
        "processing",
        "public",
        "Soon",
        t + Duration::minutes(3),
    )
    .await;
    h.post_at(stranger, t + Duration::minutes(3)).await;
    h.video_at(
        stranger,
        "video",
        "ready",
        "public",
        "Not followed",
        t + Duration::minutes(3),
    )
    .await;
    let own = h.post_at(me, t + Duration::minutes(4)).await;

    let items = h.all_pages("/api/v1/feed", 20, Some(&my_token)).await;

    let got: Vec<(String, Uuid)> = items
        .iter()
        .map(|i| (i["kind"].as_str().unwrap().to_string(), id_of(i)))
        .collect();
    assert_eq!(
        got,
        vec![
            ("post".to_string(), own),
            ("video".to_string(), video),
            ("reel".to_string(), reel),
            ("post".to_string(), post),
        ]
    );
    // Post cards keep every field old post-only clients read.
    let p = &items[0];
    for field in [
        "caption",
        "image_url",
        "created_at",
        "author",
        "like_count",
        "comment_count",
        "liked_by_me",
    ] {
        assert!(p.get(field).is_some(), "post card lost {field}: {p}");
    }
    assert_eq!(items[1]["title"], "Long one");
    assert!(items[1]["hls_url"].is_string());
}

#[tokio::test]
async fn feed_pagination_has_no_duplicates_across_pages() {
    let h = Harness::new().await;
    let (me, my_token) = h.user().await;
    let (friend, _) = h.user().await;
    h.follow(me, friend).await;
    let t = Utc::now() - Duration::hours(2);

    // Several items share a timestamp so the id tie-break is exercised
    // across kinds and page boundaries.
    let mut expected = vec![
        h.post_at(friend, t).await,
        h.post_at(friend, t).await,
        h.video_at(friend, "reel", "ready", "public", "", t).await,
        h.video_at(friend, "video", "ready", "public", "v", t).await,
        h.post_at(me, t + Duration::seconds(1)).await,
        h.video_at(me, "reel", "ready", "public", "", t + Duration::seconds(2))
            .await,
        h.video_at(
            friend,
            "video",
            "ready",
            "public",
            "w",
            t + Duration::seconds(2),
        )
        .await,
    ];

    let items = h.all_pages("/api/v1/feed", 2, Some(&my_token)).await;
    let got: Vec<Uuid> = items.iter().map(id_of).collect();

    let mut unique = got.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), got.len(), "duplicate across pages: {got:?}");
    expected.sort();
    assert_eq!(unique, expected, "every item exactly once");

    // Strictly descending by (time, id).
    let keys: Vec<(String, String)> = items
        .iter()
        .map(|i| {
            let at = i["published_at"]
                .as_str()
                .or(i["created_at"].as_str())
                .unwrap();
            let at = DateTime::parse_from_rfc3339(at)
                .unwrap()
                .with_timezone(&Utc);
            (at.to_rfc3339(), i["id"].as_str().unwrap().to_string())
        })
        .collect();
    for pair in keys.windows(2) {
        assert!(pair[0] > pair[1], "not descending: {pair:?}");
    }
}

#[tokio::test]
async fn signed_out_feed_is_global_and_still_hides_private() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let now = Utc::now() + Duration::days(365); // keep ours near the top
    let public = h
        .video_at(a, "video", "ready", "public", "Public", now)
        .await;
    let private = h
        .video_at(a, "video", "ready", "private", "Private", now)
        .await;
    let post = h.post_at(a, now - Duration::seconds(1)).await;

    let (status, body) = h.get("/api/v1/feed?limit=50", None).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    let got = only(items, &[public, private, post]);
    assert_eq!(got, vec![public, post]);
}

#[tokio::test]
async fn explore_feed_still_returns_posts_only() {
    let h = Harness::new().await;
    let (a, _) = h.user().await;
    let at = Utc::now() + Duration::days(366);
    let post = h.post_at(a, at).await;
    let video = h.video_at(a, "video", "ready", "public", "v", at).await;

    let (status, body) = h.get("/api/v1/feed/explore?limit=50", None).await;

    assert_eq!(status, StatusCode::OK);
    let items = body["items"].as_array().unwrap();
    assert_eq!(only(items, &[post, video]), vec![post]);
    assert!(items.iter().all(|i| i.get("image_url").is_some()));
}
