//! End-to-end harness: the real Axum router, a real Postgres, local-disk
//! storage and the real ffmpeg transcoding worker.
//!
//! Each [`E2e`] runs the migrations in its own private schema of the test
//! database (`DATABASE_URL`), so tests run in parallel without seeing each
//! other's users, feeds or queued jobs (the worker claims *any* queued job, so
//! sharing a schema would let tests steal each other's work).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use circleup_backend::app;
use circleup_backend::core::config::Config;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::StorageService;
use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::worker::{self, JobOutcome, Worker};
use circleup_backend::features::wallet::chain::ChainVerifier;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Executor;
use tower::ServiceExt;
use uuid::Uuid;

use super::catalog;
use super::media::{Asset, MockMedia};

/// Base URL the local storage hands out; stripped again to route `PUT`s and
/// `GET`s for `/media/...` through the in-process router.
pub const PUBLIC_URL: &str = "http://media.e2e.test";

pub fn base_config() -> Config {
    let _ = dotenvy::dotenv();
    Config::from_env().expect("test env not configured (need DATABASE_URL, JWT_SECRET)")
}

/// Skip the current test (return early) when ffmpeg is not installed.
#[macro_export]
macro_rules! require_ffmpeg {
    () => {
        match $crate::common::media::MockMedia::locate() {
            Some(m) => m,
            None => {
                eprintln!("SKIPPED: ffmpeg not found; install it to run this test");
                return;
            }
        }
    };
}

/// A fresh scratch directory, removed on drop.
pub struct Scratch(PathBuf);

impl Scratch {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("circleup-e2e-{tag}-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A signed-in user.
#[derive(Debug, Clone)]
pub struct Session {
    pub id: Uuid,
    pub username: String,
    pub email: String,
    pub token: String,
}

impl Session {
    pub fn auth(&self) -> Option<&str> {
        Some(&self.token)
    }
}

/// A raw HTTP response from the router.
pub struct Raw {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Vec<u8>,
}

pub struct E2e {
    pub pool: PgPool,
    schema: String,
    pub config: Config,
    pub state: AppState,
    pub storage: Arc<dyn StorageService>,
    pub media: MockMedia,
    media_root: Scratch,
    background: Vec<tokio::task::JoinHandle<()>>,
}

impl E2e {
    pub async fn new(media: MockMedia) -> Self {
        Self::with_config(media, |_| {}).await
    }

    /// A harness for tests that never transcode (pods, auth, ...): ffmpeg is
    /// not required.
    pub async fn bare() -> Self {
        Self::bare_with(|_| {}).await
    }

    /// [`E2e::bare`] with a config hook.
    pub async fn bare_with(adjust: impl FnOnce(&mut Config)) -> Self {
        let media = MockMedia::new("/nonexistent/ffmpeg", std::env::temp_dir());
        Self::with_config(media, adjust).await
    }

    /// Like [`E2e::new`], with a hook to adjust the config (e.g. limits).
    pub async fn with_config(media: MockMedia, adjust: impl FnOnce(&mut Config)) -> Self {
        Self::build(media, adjust, local_storage, None).await
    }

    /// Like [`E2e::with_config`], with an injected chain verifier (wallet tests).
    pub async fn with_chain_verifier(
        media: MockMedia,
        adjust: impl FnOnce(&mut Config),
        chain: Arc<dyn ChainVerifier>,
    ) -> Self {
        Self::build(media, adjust, local_storage, Some(chain)).await
    }

    /// Like [`E2e::new`], with a custom storage backend built over the
    /// harness's scratch media directory (see [`E2e::media_root`]).
    pub async fn with_storage(
        media: MockMedia,
        make_storage: impl FnOnce(&Path) -> Arc<dyn StorageService>,
    ) -> Self {
        Self::build(media, |_| {}, make_storage, None).await
    }

    async fn build(
        media: MockMedia,
        adjust: impl FnOnce(&mut Config),
        make_storage: impl FnOnce(&Path) -> Arc<dyn StorageService>,
        chain: Option<Arc<dyn ChainVerifier>>,
    ) -> Self {
        let mut config = base_config();
        config.worker_poll_secs = 1;
        config.ffmpeg_path = media.ffmpeg().to_string_lossy().into_owned();
        if let Some(probe) = sibling_ffprobe(media.ffmpeg()) {
            config.ffprobe_path = probe;
        }
        adjust(&mut config);

        let (pool, schema) = private_schema(&config.database_url).await;
        let media_root = Scratch::new("media");
        let storage = make_storage(media_root.path());
        let state = match chain {
            Some(chain) => AppState::from_parts_with_chain(
                config.clone(),
                pool.clone(),
                storage.clone(),
                chain,
            ),
            None => AppState::from_parts(config.clone(), pool.clone(), storage.clone()),
        };
        E2e {
            pool,
            schema,
            config,
            state,
            storage,
            media,
            media_root,
            background: Vec::new(),
        }
    }

    /// The private schema this harness's pool uses.
    pub fn schema(&self) -> &str {
        &self.schema
    }

    /// The scratch directory local storage writes to.
    pub fn media_root(&self) -> &Path {
        self.media_root.path()
    }

    pub async fn finish(mut self) {
        for task in self.background.drain(..) {
            task.abort();
            let _ = task.await;
        }
        self.pool.close().await;
        if let Ok(admin) = PgPool::connect(&self.config.database_url).await {
            let _ = admin
                .execute(format!("DROP SCHEMA {} CASCADE", self.schema).as_str())
                .await;
            admin.close().await;
        }
    }

    // ------------------------------------------------------------- HTTP --

    pub async fn raw(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        body: Vec<u8>,
    ) -> Raw {
        self.raw_with(method, uri, token, content_type, &[], body)
            .await
    }

    /// [`E2e::raw`] with extra request headers.
    pub async fn raw_with(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        content_type: Option<&str>,
        headers: &[(&str, &str)],
        body: Vec<u8>,
    ) -> Raw {
        let mut req = Request::builder().method(method).uri(uri);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        if let Some(t) = token {
            req = req.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        if let Some(ct) = content_type {
            req = req.header(header::CONTENT_TYPE, ct);
        }
        let res = app::router(self.state.clone())
            .oneshot(req.body(Body::from(body)).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Raw {
            status,
            headers,
            body,
        }
    }

    /// A request with arbitrary extra headers (e.g. `Range`, `If-Range`).
    pub async fn request(&self, method: Method, uri: &str, headers: &[(&str, &str)]) -> Raw {
        let mut req = Request::builder().method(method).uri(uri);
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        let res = app::router(self.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let body = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Raw {
            status,
            headers,
            body,
        }
    }

    /// JSON request; the response body parsed as JSON (`Null` when empty).
    pub async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let (ct, bytes) = match body {
            Some(b) => (Some("application/json"), serde_json::to_vec(&b).unwrap()),
            None => (None, Vec::new()),
        };
        let res = self.raw(method, uri, token, ct, bytes).await;
        let json = if res.body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&res.body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&res.body).into_owned()))
        };
        (res.status, json)
    }

    pub async fn get(&self, uri: &str, token: Option<&str>) -> (StatusCode, Value) {
        self.call(Method::GET, uri, token, None).await
    }

    /// GET that must succeed; returns the body.
    pub async fn get_ok(&self, uri: &str, token: Option<&str>) -> Value {
        let (status, body) = self.get(uri, token).await;
        assert_eq!(status, StatusCode::OK, "GET {uri}: {body}");
        body
    }

    pub async fn post(&self, uri: &str, token: Option<&str>, body: Value) -> (StatusCode, Value) {
        self.call(Method::POST, uri, token, Some(body)).await
    }

    /// Path part of a URL the local storage handed out (`/media/...`).
    pub fn media_path(url: &str) -> String {
        url.strip_prefix(PUBLIC_URL)
            .unwrap_or_else(|| panic!("not a local media url: {url}"))
            .to_string()
    }

    /// Fetch a stored object through the router, as a client would.
    pub async fn fetch_media(&self, url: &str) -> Raw {
        self.raw(Method::GET, &Self::media_path(url), None, None, Vec::new())
            .await
    }

    // ------------------------------------------------------------ users --

    /// Sign up through the API (`POST /auth/signup`) with a mock email.
    pub async fn signup(&self, username: &str) -> Session {
        let email = catalog::mock_email(username);
        let (status, tokens) = self
            .post(
                "/api/v1/auth/signup",
                None,
                json!({
                    "email": email,
                    "username": username,
                    "password": catalog::MOCK_PASSWORD,
                    "display_name": format!("{username} (mock)"),
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "signup {username}: {tokens}");
        let token = tokens["access_token"].as_str().unwrap().to_string();
        let me = self.get_ok("/api/v1/profiles/me", Some(&token)).await;
        Session {
            id: me["id"].as_str().unwrap().parse().unwrap(),
            username: username.to_string(),
            email,
            token,
        }
    }

    /// A unique username for this test (`<prefix>_<random>`, ≤ 30 chars).
    pub fn username(prefix: &str) -> String {
        let tag = Uuid::new_v4().simple().to_string();
        format!("{prefix}_{}", &tag[..8])
    }

    // ----------------------------------------------------------- videos --

    /// `POST /videos/uploads`; returns the response (status asserted 201).
    pub async fn begin_upload(&self, who: &Session, body: Value) -> Value {
        let (status, res) = self.post("/api/v1/videos/uploads", who.auth(), body).await;
        assert_eq!(status, StatusCode::CREATED, "create upload: {res}");
        res
    }

    /// `PUT` bytes to the presigned upload URL from [`E2e::begin_upload`].
    pub async fn put_upload(&self, upload: &Value, bytes: Vec<u8>) {
        let url = upload["upload_url"].as_str().unwrap();
        let ct = upload["upload_headers"]
            .as_array()
            .and_then(|h| {
                h.iter()
                    .find(|kv| kv[0].as_str() == Some("content-type"))
                    .and_then(|kv| kv[1].as_str())
            })
            .unwrap_or("video/mp4")
            .to_string();
        let res = self
            .raw(Method::PUT, &Self::media_path(url), None, Some(&ct), bytes)
            .await;
        assert_eq!(res.status, StatusCode::OK, "PUT upload");
    }

    pub async fn finalize(&self, who: &Session, video_id: Uuid) -> (StatusCode, Value) {
        self.post(
            &format!("/api/v1/videos/{video_id}/finalize"),
            who.auth(),
            json!({}),
        )
        .await
    }

    /// The full client upload flow: create the upload, PUT the mock asset,
    /// finalize. Returns the video id (status `uploaded`/queued for the worker).
    pub async fn upload(
        &self,
        who: &Session,
        kind: &str,
        title: &str,
        asset: Asset,
        visibility: Option<&str>,
    ) -> Uuid {
        let bytes = self.media.bytes(asset).expect("mock media");
        let mut body = json!({
            "kind": kind,
            "title": title,
            "size_bytes": bytes.len().max(1),
            "content_type": "video/mp4",
        });
        if let Some(ms) = asset.duration_ms() {
            body["duration_ms"] = json!(ms);
        }
        if let Some(v) = visibility {
            body["visibility"] = json!(v);
        }
        let upload = self.begin_upload(who, body).await;
        let id: Uuid = upload["video_id"].as_str().unwrap().parse().unwrap();
        self.put_upload(&upload, bytes).await;
        let (status, video) = self.finalize(who, id).await;
        assert_eq!(status, StatusCode::OK, "finalize: {video}");
        id
    }

    /// The real worker over this schema and storage, with the real ffmpeg.
    pub fn worker(&self) -> Worker {
        Worker::new(
            self.pool.clone(),
            self.storage.clone(),
            Arc::new(FfmpegProcessor::new(
                &self.config.ffmpeg_path,
                &self.config.ffprobe_path,
            )),
        )
    }

    /// Run the worker until the queue is empty; every outcome, in order.
    pub async fn drain_jobs(&self) -> Vec<JobOutcome> {
        let worker = self.worker();
        let mut outcomes = Vec::new();
        while let Some(outcome) = worker.run_once().await.expect("queue error") {
            outcomes.push(outcome);
            assert!(outcomes.len() < 100, "worker never drained the queue");
        }
        outcomes
    }

    /// Start the app's own background worker (`worker::spawn`, as `main`
    /// does). It is stopped by [`E2e::finish`].
    pub fn spawn_worker(&mut self) {
        self.background.push(worker::spawn(&self.state));
    }

    /// Poll `GET /videos/{id}` as `who` until its status is one of `want`.
    pub async fn wait_for_status(
        &self,
        who: &Session,
        id: Uuid,
        want: &[&str],
        timeout: Duration,
    ) -> Value {
        let start = Instant::now();
        loop {
            let (status, video) = self.get(&format!("/api/v1/videos/{id}"), who.auth()).await;
            assert_eq!(status, StatusCode::OK, "GET video {id}: {video}");
            if want.contains(&video["status"].as_str().unwrap_or_default()) {
                return video;
            }
            assert!(
                start.elapsed() < timeout,
                "video {id} stuck in {} after {timeout:?}",
                video["status"]
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    pub async fn job_row(&self, video_id: Uuid) -> (String, i32, Option<String>) {
        sqlx::query_as("SELECT state, attempts, last_error FROM video_jobs WHERE video_id = $1")
            .bind(video_id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }

    // ------------------------------------------------------------ posts --

    /// Create an image post through the API with a mock JPEG.
    pub async fn create_post(&self, who: &Session, caption: &str, variant: u8) -> Uuid {
        let asset = Asset::PostImage { variant };
        let (status, upload) = self
            .post(
                "/api/v1/posts/uploads",
                who.auth(),
                json!({ "content_type": asset.content_type() }),
            )
            .await;
        assert!(status.is_success(), "post upload url: {upload}");
        let url = upload["url"].as_str().unwrap();
        let key = upload["key"].as_str().unwrap().to_string();
        let res = self
            .raw(
                Method::PUT,
                &Self::media_path(url),
                None,
                Some(asset.content_type()),
                self.media.bytes(asset).unwrap(),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK);
        let (status, post) = self
            .post(
                "/api/v1/posts",
                who.auth(),
                json!({ "image_key": key, "caption": caption }),
            )
            .await;
        assert!(status.is_success(), "create post: {post}");
        post["id"].as_str().unwrap().parse().unwrap()
    }

    // ------------------------------------------------------- engagement --

    pub async fn like_video(&self, who: &Session, id: Uuid) -> StatusCode {
        self.post(&format!("/api/v1/videos/{id}/like"), who.auth(), json!({}))
            .await
            .0
    }

    pub async fn comment_video(&self, who: &Session, id: Uuid, body: &str) -> Uuid {
        let (status, c) = self
            .post(
                &format!("/api/v1/videos/{id}/comments"),
                who.auth(),
                json!({ "body": body }),
            )
            .await;
        assert!(status.is_success(), "comment: {c}");
        c["id"].as_str().unwrap().parse().unwrap()
    }

    pub async fn reply(&self, who: &Session, comment: Uuid, body: &str) -> Value {
        let (status, c) = self
            .post(
                &format!("/api/v1/comments/{comment}/replies"),
                who.auth(),
                json!({ "body": body }),
            )
            .await;
        assert!(status.is_success(), "reply: {c}");
        c
    }

    /// `POST /videos/{id}/views`; the `counted` flag.
    pub async fn view(&self, who: Option<&Session>, id: Uuid, watched_ms: i64) -> bool {
        let (status, res) = self
            .post(
                &format!("/api/v1/videos/{id}/views"),
                who.and_then(|s| s.auth()),
                json!({ "watched_ms": watched_ms }),
            )
            .await;
        assert!(status.is_success(), "view: {status} {res}");
        res["counted"].as_bool().unwrap()
    }

    /// Insert one backdated view (the API only records "now").
    pub async fn backdated_view(
        &self,
        video: Uuid,
        viewer: Option<Uuid>,
        view: catalog::PlannedView,
    ) {
        let sql = format!(
            "INSERT INTO video_views (video_id, viewer_id, watched_ms, created_at)
             VALUES ($1, $2, $3, {})",
            catalog::planned_view_at_sql("$4", "$5")
        );
        sqlx::query(&sql)
            .bind(video)
            .bind(viewer)
            .bind(view.watched_ms)
            .bind(view.days_ago as i32)
            .bind(view.minute_of_day as i32)
            .execute(&self.pool)
            .await
            .unwrap();
    }

    // ---------------------------------------------------------- storage --

    /// Every object key currently in local storage, sorted.
    pub fn stored_keys(&self) -> Vec<String> {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let rel = path.strip_prefix(root).unwrap();
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
        let mut out = Vec::new();
        walk(self.media_root.path(), self.media_root.path(), &mut out);
        out.sort();
        out
    }
}

fn local_storage(root: &Path) -> Arc<dyn StorageService> {
    Arc::new(LocalStorage::new(root.to_str().unwrap(), PUBLIC_URL, 900))
}

/// `ffprobe` next to the given `ffmpeg`, if it exists.
fn sibling_ffprobe(ffmpeg: &Path) -> Option<String> {
    let probe = ffmpeg.with_file_name("ffprobe");
    probe.exists().then(|| probe.to_string_lossy().into_owned())
}

/// Create a private schema, run the migrations in it, and return a pool whose
/// every connection uses it.
async fn private_schema(url: &str) -> (PgPool, String) {
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(url)
        .await
        .expect("connect to test db");
    {
        // Extensions are database-wide; create them once, serialized.
        let mut tx = admin.begin().await.unwrap();
        tx.execute("SELECT pg_advisory_xact_lock(7000001)")
            .await
            .unwrap();
        tx.execute("CREATE EXTENSION IF NOT EXISTS citext SCHEMA public")
            .await
            .unwrap();
        tx.execute("CREATE EXTENSION IF NOT EXISTS pgcrypto SCHEMA public")
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let schema = format!("e2e_{}", Uuid::new_v4().simple());
    admin
        .execute(format!("CREATE SCHEMA {schema}").as_str())
        .await
        .unwrap();
    admin.close().await;

    let search_path = schema.clone();
    let pool = PgPoolOptions::new()
        .max_connections(8)
        .after_connect(move |conn, _| {
            let sql = format!("SET search_path TO {search_path}, public");
            Box::pin(async move {
                conn.execute(sql.as_str()).await?;
                Ok(())
            })
        })
        .connect(url)
        .await
        .expect("connect to test schema");
    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .expect("migrations");
    (pool, schema)
}
