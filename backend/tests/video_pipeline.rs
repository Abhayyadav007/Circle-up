//! Integration tests for the transcoding pipeline (Task 3).
//!
//! * `process_*` tests drive the real `FfmpegProcessor` against the fixtures in
//!   `tests/fixtures` (generated with ffmpeg itself, see `fixtures/README.md`).
//! * Worker tests run the real migrations in a private schema of the test DB
//!   (`DATABASE_URL`), upload sources through the real Axum router
//!   (`PUT /media/{key}`, local-disk storage), run the worker, and read the
//!   results back through the router (`GET /media/{key}`).
//!
//! Tests that need ffmpeg skip with a message when it is not installed.
//!
//! Run with: `cargo test --test video_pipeline`

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use circleup_backend::app;
use circleup_backend::core::config::Config;
use circleup_backend::core::error::AppError;
use circleup_backend::core::media_token::MediaOp;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::processor::{
    ladder_for, ProcessedVideo, VideoProcessor,
};
use circleup_backend::features::video_pipeline::worker::{JobOutcome, Worker};
use http_body_util::BodyExt;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::Executor;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------- helpers --

fn config() -> Config {
    let _ = dotenvy::dotenv();
    Config::from_env().expect("test env not configured (need DATABASE_URL, JWT_SECRET)")
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

/// A fresh, empty scratch directory, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("circleup-pipeline-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ffmpeg_processor() -> Option<FfmpegProcessor> {
    let cfg = config();
    let ok = std::process::Command::new(&cfg.ffmpeg_path)
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("SKIPPED: ffmpeg not found at {:?}", cfg.ffmpeg_path);
        return None;
    }
    Some(FfmpegProcessor::new(&cfg.ffmpeg_path, &cfg.ffprobe_path))
}

/// One fMP4 segment made playable on its own (init segment + media segment
/// concatenated into a temp file), so ffprobe can read it.
struct Segment {
    file: PathBuf,
}

impl Segment {
    fn open(hls_dir: &Path, rung: &str, n: usize) -> Self {
        let dir = hls_dir.join(rung);
        let mut bytes = std::fs::read(dir.join("init.mp4")).expect("init.mp4");
        bytes.extend(std::fs::read(dir.join(format!("seg_{n:03}.m4s"))).expect("segment"));
        let file = std::env::temp_dir().join(format!("circleup-seg-{}.mp4", Uuid::new_v4()));
        std::fs::write(&file, bytes).unwrap();
        Segment { file }
    }
    fn path(&self) -> &Path {
        &self.file
    }
}

impl Drop for Segment {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

/// Height of the first video stream of `file`, via ffprobe.
fn probe_height(file: &Path) -> i32 {
    let out = std::process::Command::new(config().ffprobe_path)
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=height", "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
}

/// Every connection of `pool` works inside a private schema, so tests running
/// in parallel never see each other's jobs.
struct TestDb {
    pool: PgPool,
    schema: String,
}

impl TestDb {
    async fn new() -> Self {
        let url = config().database_url;
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("connect to test db");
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

        let schema = format!("pipe_{}", Uuid::new_v4().simple());
        admin
            .execute(format!("CREATE SCHEMA {schema}").as_str())
            .await
            .unwrap();
        admin.close().await;

        let search_path = schema.clone();
        let pool = PgPoolOptions::new()
            .max_connections(4)
            .after_connect(move |conn, _| {
                let sql = format!("SET search_path TO {search_path}, public");
                Box::pin(async move {
                    conn.execute(sql.as_str()).await?;
                    Ok(())
                })
            })
            .connect(&url)
            .await
            .expect("connect to test schema");
        sqlx::migrate!("./migrations")
            .run(&pool)
            .await
            .expect("migrations");
        TestDb { pool, schema }
    }

    async fn drop(self) {
        self.pool.close().await;
        if let Ok(admin) = PgPool::connect(&config().database_url).await {
            let _ = admin
                .execute(format!("DROP SCHEMA {} CASCADE", self.schema).as_str())
                .await;
        }
    }
}

/// Router + worker over one test schema and one local-disk storage dir.
struct Harness {
    db: TestDb,
    storage: Arc<dyn StorageService>,
    state: AppState,
    _media: Scratch,
}

impl Harness {
    async fn new() -> Self {
        let db = TestDb::new().await;
        let media = Scratch::new();
        let storage: Arc<dyn StorageService> = Arc::new(LocalStorage::new(
            media.path().to_str().unwrap(),
            "http://media.test",
            900,
        ));
        Self::with_storage(db, storage, media)
    }

    fn with_storage(db: TestDb, storage: Arc<dyn StorageService>, media: Scratch) -> Self {
        let state = AppState::from_parts(config(), db.pool.clone(), storage.clone());
        Harness {
            db,
            storage,
            state,
            _media: media,
        }
    }

    fn pool(&self) -> &PgPool {
        &self.db.pool
    }

    fn worker(&self, processor: Arc<dyn VideoProcessor>) -> Worker {
        Worker::new(self.pool().clone(), self.storage.clone(), processor)
            .with_media_signer(self.state.media_signer().clone())
    }

    async fn request(&self, method: &str, uri: &str, body: Vec<u8>) -> (StatusCode, Vec<u8>) {
        let res = app::router(self.state.clone())
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(uri)
                    .header("content-type", "video/mp4")
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, bytes)
    }

    /// A user, a `videos` row in `uploaded` state pointing at `source_key`, and
    /// a queued job — what Task 2's finalize leaves behind.
    async fn queued_video(&self, source_key: &str) -> Uuid {
        let name = format!("u{}", &Uuid::new_v4().simple().to_string()[..12]);
        let author: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash)
             VALUES ($1, $1 || '@example.test', 'x') RETURNING id",
        )
        .bind(&name)
        .fetch_one(self.pool())
        .await
        .unwrap();
        let video: Uuid = sqlx::query_scalar(
            "INSERT INTO videos (author_id, kind, source_key) VALUES ($1, 'video', $2) RETURNING id",
        )
        .bind(author)
        .bind(source_key)
        .fetch_one(self.pool())
        .await
        .unwrap();
        sqlx::query("INSERT INTO video_jobs (video_id) VALUES ($1)")
            .bind(video)
            .execute(self.pool())
            .await
            .unwrap();
        video
    }

    /// Upload `fixture` through the real `PUT /media` route and queue a job.
    async fn uploaded_video(&self, fixture_name: &str) -> (Uuid, String) {
        let key = format!("videos/sources/{}.mp4", Uuid::new_v4());
        let bytes = std::fs::read(fixture(fixture_name)).unwrap();
        // Uploads to `/media` need a signed, exact-key put token.
        let token =
            self.state
                .media_signer()
                .sign(MediaOp::Put, &key, chrono::Utc::now().timestamp() + 60);
        let (status, _) = self
            .request("PUT", &format!("/media/s/{token}/{key}"), bytes)
            .await;
        assert_eq!(status, StatusCode::OK, "upload through router");
        (self.queued_video(&key).await, key)
    }

    async fn job(&self, video: Uuid) -> JobRow {
        sqlx::query_as("SELECT state, attempts, last_error FROM video_jobs WHERE video_id = $1")
            .bind(video)
            .fetch_one(self.pool())
            .await
            .unwrap()
    }

    async fn video(&self, id: Uuid) -> VideoRow {
        sqlx::query_as(
            "SELECT status, source_key, hls_manifest_key, thumbnail_key, duration_ms,
                    width, height, published_at IS NOT NULL AS published
             FROM videos WHERE id = $1",
        )
        .bind(id)
        .fetch_one(self.pool())
        .await
        .unwrap()
    }

    async fn set_job(&self, video: Uuid, state: &str, attempts: i32, locked_ago_secs: i64) {
        sqlx::query(
            "UPDATE video_jobs SET state = $2, attempts = $3,
                    locked_at = now() - make_interval(secs => $4)
             WHERE video_id = $1",
        )
        .bind(video)
        .bind(state)
        .bind(attempts)
        .bind(locked_ago_secs as f64)
        .execute(self.pool())
        .await
        .unwrap();
        sqlx::query("UPDATE videos SET status = 'processing' WHERE id = $1")
            .bind(video)
            .execute(self.pool())
            .await
            .unwrap();
    }

    /// Run the worker until the job reaches a terminal outcome.
    async fn run_to_end(&self, worker: &Worker) -> Vec<JobOutcome> {
        let mut outcomes = Vec::new();
        for _ in 0..10 {
            match worker.run_once().await.expect("run_once") {
                Some(o) => {
                    let done = matches!(o, JobOutcome::Ready { .. } | JobOutcome::Failed { .. });
                    outcomes.push(o);
                    if done {
                        return outcomes;
                    }
                }
                None => return outcomes,
            }
        }
        panic!("job never finished: {outcomes:?}");
    }
}

#[derive(sqlx::FromRow, Debug)]
struct JobRow {
    state: String,
    attempts: i32,
    last_error: Option<String>,
}

#[derive(sqlx::FromRow, Debug)]
struct VideoRow {
    status: String,
    source_key: Option<String>,
    hls_manifest_key: Option<String>,
    thumbnail_key: Option<String>,
    duration_ms: Option<i32>,
    width: Option<i32>,
    height: Option<i32>,
    published: bool,
}

/// A processor that writes a tiny fake HLS tree, optionally running a hook
/// first (to observe or tamper with the DB mid-job).
struct FakeProcessor<F> {
    hook: F,
}

#[async_trait]
impl<F, Fut> VideoProcessor for FakeProcessor<F>
where
    F: Fn() -> Fut + Send + Sync,
    Fut: std::future::Future<Output = ()> + Send,
{
    async fn process(&self, source: &Path, out_dir: &Path) -> Result<ProcessedVideo, AppError> {
        assert!(
            source.exists(),
            "worker must hand the processor a real file"
        );
        (self.hook)().await;
        let rung = out_dir.join("hls/360p");
        std::fs::create_dir_all(&rung).unwrap();
        std::fs::write(rung.join("index.m3u8"), "#EXTM3U\n").unwrap();
        std::fs::write(rung.join("init.mp4"), b"init").unwrap();
        std::fs::write(rung.join("seg_000.m4s"), b"m4s").unwrap();
        let manifest = out_dir.join("hls/master.m3u8");
        std::fs::write(&manifest, "#EXTM3U\n360p/index.m3u8\n").unwrap();
        let thumbnail = out_dir.join("thumbnail.jpg");
        std::fs::write(&thumbnail, b"jpg").unwrap();
        Ok(ProcessedVideo {
            duration_ms: 1_000,
            width: 640,
            height: 360,
            renditions: ladder_for(360),
            thumbnail,
            manifest,
        })
    }
}

fn fake() -> Arc<dyn VideoProcessor> {
    Arc::new(FakeProcessor { hook: || async {} })
}

// ------------------------------------------------ processor (real ffmpeg) --

#[tokio::test]
async fn process_sample_produces_manifest_and_thumbnail() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let out = Scratch::new();

    let video = processor
        .process(&fixture("sample_720p.mp4"), out.path())
        .await
        .expect("transcode sample");

    assert_eq!((video.width, video.height), (1280, 720));
    assert!(
        (2_900..=3_100).contains(&video.duration_ms),
        "{}",
        video.duration_ms
    );
    let rungs: Vec<i32> = video.renditions.iter().map(|r| r.height).collect();
    assert_eq!(rungs, vec![360, 720]);

    let master = std::fs::read_to_string(&video.manifest).unwrap();
    assert!(master.starts_with("#EXTM3U"));
    assert!(
        master.contains("RESOLUTION=640x360,") && master.contains("\n360p/index.m3u8\n"),
        "{master}"
    );
    assert!(
        master.contains("RESOLUTION=1280x720,") && master.contains("\n720p/index.m3u8\n"),
        "{master}"
    );
    assert!(!master.contains("1080p"));

    let dir = video.manifest.parent().unwrap();
    for rung in ["360p", "720p"] {
        let playlist = std::fs::read_to_string(dir.join(rung).join("index.m3u8")).unwrap();
        assert!(
            playlist.contains("#EXT-X-ENDLIST"),
            "{rung} is a complete VOD playlist"
        );
        assert!(
            dir.join(rung).join("init.mp4").exists(),
            "{rung} has an init segment"
        );
        assert!(
            dir.join(rung).join("seg_000.m4s").exists(),
            "{rung} has segments"
        );
    }
    let segment = Segment::open(dir, "360p", 0);
    assert_eq!(probe_height(segment.path()), 360);

    let thumb = std::fs::read(&video.thumbnail).unwrap();
    assert_eq!(&thumb[..2], &[0xFF, 0xD8], "thumbnail is a JPEG");
    assert!(video.thumbnail.starts_with(out.path()));
}

#[tokio::test]
async fn process_tiny_source_produces_one_rung_without_upscaling() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let out = Scratch::new();

    let video = processor
        .process(&fixture("tiny_240p.mp4"), out.path())
        .await
        .expect("transcode tiny");

    let rungs: Vec<i32> = video.renditions.iter().map(|r| r.height).collect();
    assert_eq!(rungs, vec![240]);
    let master = std::fs::read_to_string(&video.manifest).unwrap();
    assert!(
        master.contains("RESOLUTION=426x240,") && master.contains("240p/index.m3u8"),
        "{master}"
    );
    let segment = Segment::open(video.manifest.parent().unwrap(), "240p", 0);
    assert_eq!(probe_height(segment.path()), 240);
}

#[tokio::test]
async fn process_audio_only_source_errors_with_reason() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let out = Scratch::new();

    let err = processor
        .process(&fixture("audio_only.mp3"), out.path())
        .await
        .unwrap_err();

    assert!(err.to_string().contains("no video stream"), "{err}");
}

// ----------------------------------------------- worker + router + real DB --

#[tokio::test]
async fn transcoded_video_becomes_ready_and_playable_via_media_route() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let h = Harness::new().await;
    let (id, source_key) = h.uploaded_video("sample_720p.mp4").await;

    let outcome = h.worker(Arc::new(processor)).run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Ready { video_id }) if video_id == id));
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("done", 1));
    let v = h.video(id).await;
    assert_eq!(v.status, "ready");
    assert_eq!(v.source_key, None, "source key cleared");
    assert_eq!(
        v.hls_manifest_key.as_deref(),
        Some(format!("videos/{id}/hls/master.m3u8").as_str())
    );
    assert_eq!(
        v.thumbnail_key.as_deref(),
        Some(format!("videos/{id}/thumbnail.jpg").as_str())
    );
    assert_eq!((v.width, v.height), (Some(1280), Some(720)));
    assert!(v.duration_ms.unwrap() > 2_500);
    assert!(v.published);

    let (status, body) = h
        .request(
            "GET",
            &format!("/media/{}", v.hls_manifest_key.unwrap()),
            vec![],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("720p/index.m3u8"));
    let (status, body) = h
        .request(
            "GET",
            &format!("/media/videos/{id}/hls/720p/index.m3u8"),
            vec![],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8(body).unwrap().contains("seg_000.m4s"));
    let (status, _) = h
        .request(
            "GET",
            &format!("/media/videos/{id}/hls/720p/seg_000.m4s"),
            vec![],
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = h
        .request(
            "GET",
            &format!("/media/{}", v.thumbnail_key.unwrap()),
            vec![],
        )
        .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _) = h
        .request("GET", &format!("/media/{source_key}"), vec![])
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "original upload deleted");

    h.db.drop().await;
}

#[tokio::test]
async fn audio_only_job_fails_with_reason() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let h = Harness::new().await;
    let (id, source_key) = h.uploaded_video("audio_only.mp3").await;

    let outcomes = h.run_to_end(&h.worker(Arc::new(processor))).await;

    assert_eq!(outcomes.len(), 3, "{outcomes:?}");
    assert!(matches!(outcomes[0], JobOutcome::Retrying { .. }));
    assert!(matches!(outcomes[2], JobOutcome::Failed { .. }));
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("failed", 3));
    assert!(job.last_error.unwrap().contains("no video stream"));
    let v = h.video(id).await;
    assert_eq!(v.status, "failed");
    assert_eq!(
        v.source_key.as_deref(),
        Some(source_key.as_str()),
        "source kept on failure"
    );

    h.db.drop().await;
}

#[tokio::test]
async fn zero_byte_source_fails_after_three_attempts() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("empty.mp4").await;
    let worker = h.worker(Arc::new(processor));

    let first = worker.run_once().await.unwrap();
    assert!(
        matches!(first, Some(JobOutcome::Retrying { .. })),
        "{first:?}"
    );
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("queued", 1));
    assert_eq!(
        h.video(id).await.status,
        "processing",
        "not failed while retries remain"
    );

    let rest = h.run_to_end(&worker).await;
    assert!(
        matches!(rest.last(), Some(JobOutcome::Failed { .. })),
        "{rest:?}"
    );
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("failed", 3));
    assert!(!job.last_error.unwrap().is_empty());
    assert_eq!(h.video(id).await.status, "failed");
    assert_eq!(
        worker.run_once().await.unwrap(),
        None,
        "failed jobs are not reclaimed"
    );

    h.db.drop().await;
}

#[tokio::test]
async fn never_uploaded_source_fails_with_message() {
    let h = Harness::new().await;
    let id = h.queued_video("videos/sources/never-uploaded.mp4").await;

    let outcomes = h.run_to_end(&h.worker(fake())).await;

    assert!(matches!(outcomes.last(), Some(JobOutcome::Failed { .. })));
    let job = h.job(id).await;
    assert_eq!(job.state, "failed");
    assert_eq!(
        job.last_error.as_deref(),
        Some("the uploaded file was not found")
    );
    assert_eq!(h.video(id).await.status, "failed");

    h.db.drop().await;
}

#[tokio::test]
async fn expired_lock_is_reclaimed() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    // A worker claimed it 11 minutes ago and died.
    h.set_job(id, "running", 1, 11 * 60).await;

    let outcome = h.worker(fake()).run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Ready { video_id }) if video_id == id));
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("done", 2));
    assert_eq!(h.video(id).await.status, "ready");

    h.db.drop().await;
}

#[tokio::test]
async fn fresh_lock_is_not_reclaimed() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    h.set_job(id, "running", 1, 60).await;

    assert_eq!(h.worker(fake()).run_once().await.unwrap(), None);
    assert_eq!(h.job(id).await.state, "running");

    h.db.drop().await;
}

#[tokio::test]
async fn stale_job_on_its_last_attempt_fails_instead_of_sticking() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    h.set_job(id, "running", 3, 11 * 60).await;

    let outcome = h.worker(fake()).run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Failed { video_id, .. }) if video_id == id));
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("failed", 3));
    assert_eq!(
        job.last_error.as_deref(),
        Some("transcoding stopped unexpectedly; please upload again")
    );
    assert_eq!(h.video(id).await.status, "failed");

    h.db.drop().await;
}

#[tokio::test]
async fn superseded_attempt_does_not_publish() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    // While this worker is transcoding, another worker reclaims the job (its
    // lock looked expired), which bumps the attempt number.
    let pool = h.pool().clone();
    let processor = Arc::new(FakeProcessor {
        hook: move || {
            let pool = pool.clone();
            async move {
                sqlx::query("UPDATE video_jobs SET attempts = attempts + 1, locked_at = now()")
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        },
    });

    let outcome = h.worker(processor).run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Superseded { video_id }) if video_id == id));
    let job = h.job(id).await;
    assert_eq!((job.state.as_str(), job.attempts), ("running", 2));
    let v = h.video(id).await;
    assert_eq!(v.status, "processing");
    assert_eq!(v.hls_manifest_key, None);

    h.db.drop().await;
}

#[tokio::test]
async fn concurrent_workers_claim_a_job_once() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    let slow = || -> Arc<dyn VideoProcessor> {
        Arc::new(FakeProcessor {
            hook: || tokio::time::sleep(Duration::from_millis(200)),
        })
    };
    let (a, b) = (h.worker(slow()), h.worker(slow()));

    let (ra, rb) = tokio::join!(a.run_once(), b.run_once());

    let outcomes: Vec<_> = [ra.unwrap(), rb.unwrap()].into_iter().flatten().collect();
    assert_eq!(outcomes.len(), 1, "{outcomes:?}");
    assert_eq!(h.job(id).await.attempts, 1);

    h.db.drop().await;
}

#[tokio::test]
async fn heartbeat_keeps_a_long_job_locked() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    let pool = h.pool().clone();
    let processor = Arc::new(FakeProcessor {
        hook: move || {
            let pool = pool.clone();
            async move {
                let locked_at = || async {
                    sqlx::query_scalar::<_, chrono::DateTime<chrono::Utc>>(
                        "SELECT locked_at FROM video_jobs",
                    )
                    .fetch_one(&pool)
                    .await
                    .unwrap()
                };
                let before = locked_at().await;
                tokio::time::sleep(Duration::from_millis(300)).await;
                assert!(locked_at().await > before, "heartbeat refreshed locked_at");
            }
        },
    });

    let worker = h
        .worker(processor)
        .with_heartbeat(Duration::from_millis(50));
    let outcome = worker.run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Ready { video_id }) if video_id == id));
    h.db.drop().await;
}

/// Storage like R2: does not serve media itself, objects are fetched from
/// their public URL. Here the "public URL" is a real HTTP server running our
/// router over the same local disk.
struct RemoteStorage {
    inner: LocalStorage,
    base: String,
}

#[async_trait]
impl StorageService for RemoteStorage {
    async fn upload(&self, key: &str, ct: &str, bytes: Vec<u8>) -> Result<String, AppError> {
        self.inner.upload(key, ct, bytes).await
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        self.inner.presign_upload(key, ct).await
    }
    fn get_url(&self, key: &str) -> String {
        format!("{}/media/{key}", self.base)
    }
    // A remote `/media` server: upload sources are only readable signed.
    fn signed_read_url(&self, key: &str, token: &str) -> Option<String> {
        Some(format!("{}/media/s/{token}/{key}", self.base))
    }
    async fn delete(&self, key: &str) -> Result<(), AppError> {
        self.inner.delete(key).await
    }
}

#[tokio::test]
async fn source_is_downloaded_over_http_when_storage_does_not_serve_media() {
    let db = TestDb::new().await;
    let media = Scratch::new();
    let local = LocalStorage::new(media.path().to_str().unwrap(), "http://unused.test", 900);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let serving = AppState::from_parts(config(), db.pool.clone(), Arc::new(local.clone()));
    tokio::spawn(async move {
        axum::serve(listener, app::router(serving)).await.unwrap();
    });
    let h = Harness::with_storage(
        db,
        Arc::new(RemoteStorage {
            inner: local.clone(),
            base,
        }),
        media,
    );
    let key = format!("videos/sources/{}.mp4", Uuid::new_v4());
    local
        .upload(
            &key,
            "video/mp4",
            std::fs::read(fixture("tiny_240p.mp4")).unwrap(),
        )
        .await
        .unwrap();
    let id = h.queued_video(&key).await;

    let outcome = h.worker(fake()).run_once().await.unwrap();
    assert!(matches!(outcome, Some(JobOutcome::Ready { video_id }) if video_id == id));

    // And a missing object over HTTP is a clear "not found", not a hang.
    let missing = h.queued_video("videos/sources/nope.mp4").await;
    let outcomes = h.run_to_end(&h.worker(fake())).await;
    assert!(matches!(outcomes.last(), Some(JobOutcome::Failed { .. })));
    assert_eq!(
        h.job(missing).await.last_error.as_deref(),
        Some("the uploaded file was not found")
    );

    h.db.drop().await;
}

#[tokio::test]
async fn video_deleted_mid_transcode_leaves_no_files_behind() {
    let h = Harness::new().await;
    let (id, source_key) = h.uploaded_video("tiny_240p.mp4").await;
    let pool = h.pool().clone();
    let processor = Arc::new(FakeProcessor {
        hook: move || {
            let pool = pool.clone();
            async move {
                sqlx::query("DELETE FROM videos")
                    .execute(&pool)
                    .await
                    .unwrap();
            }
        },
    });

    let outcome = h.worker(processor).run_once().await.unwrap();

    assert!(matches!(outcome, Some(JobOutcome::Superseded { video_id }) if video_id == id));
    for key in [
        format!("videos/{id}/hls/master.m3u8"),
        format!("videos/{id}/hls/360p/seg_000.m4s"),
        format!("videos/{id}/thumbnail.jpg"),
        source_key,
    ] {
        let (status, _) = h.request("GET", &format!("/media/{key}"), vec![]).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{key} removed");
    }

    h.db.drop().await;
}

#[tokio::test]
async fn claim_skips_a_job_row_locked_by_another_worker() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    // Another worker is mid-claim: it holds the job row's lock.
    let mut other = h.pool().begin().await.unwrap();
    sqlx::query("SELECT id FROM video_jobs WHERE video_id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut *other)
        .await
        .unwrap();

    let claim = tokio::time::timeout(Duration::from_secs(3), h.worker(fake()).run_once()).await;

    let outcome = claim.expect("claim must skip the locked row, not wait on it");
    assert_eq!(outcome.unwrap(), None);
    other.rollback().await.unwrap();
    assert_eq!(h.job(id).await.attempts, 0);

    h.db.drop().await;
}

// ------------------------------------------------------------ QA (task 12) --

/// Processor fake whose source reports `duration_ms` (as ffprobe would).
struct DurationProcessor {
    duration_ms: i64,
}

#[async_trait]
impl VideoProcessor for DurationProcessor {
    async fn process(&self, _source: &Path, out_dir: &Path) -> Result<ProcessedVideo, AppError> {
        let manifest = out_dir.join("hls/master.m3u8");
        std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
        std::fs::write(&manifest, "#EXTM3U\n").unwrap();
        let thumbnail = out_dir.join("thumbnail.jpg");
        std::fs::write(&thumbnail, b"jpg").unwrap();
        Ok(ProcessedVideo {
            duration_ms: self.duration_ms,
            width: 360,
            height: 640,
            renditions: ladder_for(360),
            thumbnail,
            manifest,
        })
    }
}

impl Harness {
    async fn set_kind(&self, video: Uuid, kind: &str) {
        sqlx::query("UPDATE videos SET kind = $2 WHERE id = $1")
            .bind(video)
            .bind(kind)
            .execute(self.pool())
            .await
            .unwrap();
    }

    async fn author_token(&self, video: Uuid) -> String {
        let author: Uuid = sqlx::query_scalar("SELECT author_id FROM videos WHERE id = $1")
            .bind(video)
            .fetch_one(self.pool())
            .await
            .unwrap();
        circleup_backend::core::auth::jwt::JwtService::new(config().jwt)
            .issue_pair(author)
            .unwrap()
            .access_token
    }

    async fn raw(
        &self,
        method: &str,
        uri: &str,
        token: Option<&str>,
    ) -> (StatusCode, axum::http::HeaderMap) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let res = app::router(self.state.clone())
            .oneshot(req.body(Body::empty()).unwrap())
            .await
            .unwrap();
        (res.status(), res.headers().clone())
    }
}

fn files_below(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    out
}

#[tokio::test]
async fn reel_longer_than_the_limit_fails_after_probe_and_is_never_published() {
    // The client may omit (or misreport) duration_ms at upload; the worker
    // must re-check the real duration (Global Constraints: reels <= 90 s).
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    h.set_kind(id, "reel").await;
    let worker = h.worker(Arc::new(DurationProcessor {
        duration_ms: 120_000,
    }));

    let outcomes = h.run_to_end(&worker).await;

    assert!(
        matches!(outcomes.last(), Some(JobOutcome::Failed { .. })),
        "{outcomes:?}"
    );
    let job = h.job(id).await;
    assert_eq!(job.state, "failed");
    assert_eq!(
        job.last_error.as_deref(),
        Some("Reels can be up to 90 seconds.")
    );
    let v = h.video(id).await;
    assert_eq!(v.status, "failed");
    assert_eq!(v.hls_manifest_key, None);
    assert!(
        files_below(&h._media.path().join(format!("videos/{id}"))).is_empty(),
        "no renditions may be stored for a rejected upload"
    );

    h.db.drop().await;
}

#[tokio::test]
async fn long_video_over_15_minutes_fails_after_probe() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    let worker = h.worker(Arc::new(DurationProcessor {
        duration_ms: 15 * 60 * 1000 + 1,
    }));

    let outcomes = h.run_to_end(&worker).await;

    assert!(matches!(outcomes.last(), Some(JobOutcome::Failed { .. })));
    assert_eq!(
        h.job(id).await.last_error.as_deref(),
        Some("Videos can be up to 15 minutes.")
    );
    assert_eq!(h.video(id).await.status, "failed");

    h.db.drop().await;
}

#[tokio::test]
async fn reel_at_exactly_the_limit_is_published() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    h.set_kind(id, "reel").await;
    let worker = h.worker(Arc::new(DurationProcessor {
        duration_ms: 90_000,
    }));

    let outcome = worker.run_once().await.unwrap();

    assert!(
        matches!(outcome, Some(JobOutcome::Ready { .. })),
        "{outcome:?}"
    );
    assert_eq!(h.video(id).await.duration_ms, Some(90_000));

    h.db.drop().await;
}

#[tokio::test]
async fn deleting_a_ready_video_removes_every_rendition_from_storage() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    let outcome = h.worker(fake()).run_once().await.unwrap();
    assert!(matches!(outcome, Some(JobOutcome::Ready { .. })));
    let dir = h._media.path().join(format!("videos/{id}"));
    assert!(dir.join("hls/360p/seg_000.m4s").exists(), "precondition");
    let token = h.author_token(id).await;

    let (status, _) = h
        .raw("DELETE", &format!("/api/v1/videos/{id}"), Some(&token))
        .await;

    assert_eq!(status, StatusCode::NO_CONTENT);
    let left = files_below(&dir);
    assert!(left.is_empty(), "orphaned objects after delete: {left:?}");

    h.db.drop().await;
}

#[tokio::test]
async fn media_route_serves_hls_outputs_with_streaming_content_types() {
    let h = Harness::new().await;
    let (id, _) = h.uploaded_video("tiny_240p.mp4").await;
    let outcome = h.worker(fake()).run_once().await.unwrap();
    assert!(matches!(outcome, Some(JobOutcome::Ready { .. })));

    for (path, expected) in [
        ("hls/master.m3u8", "application/vnd.apple.mpegurl"),
        ("hls/360p/index.m3u8", "application/vnd.apple.mpegurl"),
        ("hls/360p/init.mp4", "video/mp4"),
        ("hls/360p/seg_000.m4s", "video/iso.segment"),
        ("thumbnail.jpg", "image/jpeg"),
    ] {
        let (status, headers) = h
            .raw("GET", &format!("/media/videos/{id}/{path}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(
            headers.get("content-type").unwrap().to_str().unwrap(),
            expected,
            "{path}"
        );
    }

    h.db.drop().await;
}

// ------------------------------------------- HLS compliance (real ffmpeg) --
//
// iOS AVPlayer is the strictest HLS client. These pin the packaging to
// Apple's HLS authoring spec: fMP4 segments that each open on an IDR frame at
// a fixed 4 s grid, timestamps from ~0, constant frame rate, High profile
// yuv420p bt709, and a master playlist declaring CODECS / RESOLUTION /
// FRAME-RATE / BANDWIDTH (measured peak) / AVERAGE-BANDWIDTH.

/// Synthesize a source clip with ffmpeg.
fn generate_source(
    dir: &Path,
    name: &str,
    size: &str,
    fps: &str,
    secs: u32,
    audio: bool,
    extra: &[&str],
) -> PathBuf {
    let out = dir.join(name);
    let mut cmd = std::process::Command::new(config().ffmpeg_path);
    cmd.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=size={size}:rate={fps}:duration={secs}"));
    if audio {
        cmd.args(["-f", "lavfi", "-i"])
            .arg(format!("sine=frequency=440:duration={secs}"));
    }
    cmd.args([
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
    ]);
    cmd.args(extra);
    if audio {
        cmd.args(["-c:a", "aac", "-shortest"]);
    }
    let status = cmd.arg(&out).status().unwrap();
    assert!(status.success(), "generate {name}");
    out
}

/// Transcode a generated source; returns (scratch, hls dir, master text).
async fn transcode_generated(
    processor: &FfmpegProcessor,
    size: &str,
    fps: &str,
    secs: u32,
    audio: bool,
    extra: &[&str],
) -> (Scratch, PathBuf, String) {
    let scratch = Scratch::new();
    let src = generate_source(scratch.path(), "src.mp4", size, fps, secs, audio, extra);
    let out = scratch.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let video = processor.process(&src, &out).await.expect("transcode");
    let master = std::fs::read_to_string(&video.manifest).unwrap();
    let hls = video.manifest.parent().unwrap().to_path_buf();
    (scratch, hls, master)
}

fn ffprobe(file: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new(config().ffprobe_path)
        .args(["-v", "error"])
        .args(args)
        .arg(file)
        .output()
        .unwrap();
    assert!(out.status.success(), "ffprobe {file:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `(attributes, uri)` for every `#EXT-X-STREAM-INF` in a master playlist.
fn variants(master: &str) -> Vec<(std::collections::HashMap<String, String>, String)> {
    let lines: Vec<&str> = master.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(attrs) = line.strip_prefix("#EXT-X-STREAM-INF:") else {
            continue;
        };
        let mut map = std::collections::HashMap::new();
        let (mut key, mut val, mut in_key, mut quoted) =
            (String::new(), String::new(), true, false);
        for c in attrs.chars().chain(std::iter::once(',')) {
            match c {
                '=' if in_key => in_key = false,
                '"' => quoted = !quoted,
                ',' if !quoted => {
                    map.insert(std::mem::take(&mut key), std::mem::take(&mut val));
                    in_key = true;
                }
                _ if in_key => key.push(c),
                _ => val.push(c),
            }
        }
        out.push((map, lines[i + 1].to_string()));
    }
    out
}

/// `(duration, uri)` per segment of a rendition playlist.
fn segments(hls: &Path, rung: &str) -> Vec<(f64, String)> {
    let text = std::fs::read_to_string(hls.join(rung).join("index.m3u8")).unwrap();
    let mut out = Vec::new();
    let mut dur = None;
    for line in text.lines() {
        if let Some(d) = line.strip_prefix("#EXTINF:") {
            dur = d.trim_end_matches(',').parse::<f64>().ok();
        } else if !line.starts_with('#') && !line.is_empty() {
            out.push((dur.take().unwrap(), line.to_string()));
        }
    }
    out
}

/// First video frame of segment `n`: (key_frame, pict_type, pts seconds).
fn first_frame(hls: &Path, rung: &str, n: usize) -> (bool, String, f64) {
    let seg = Segment::open(hls, rung, n);
    let csv = ffprobe(
        seg.path(),
        &[
            "-select_streams",
            "v",
            "-read_intervals",
            "%+#1",
            "-show_entries",
            "frame=key_frame,pict_type,pts_time",
            "-of",
            "csv=p=0",
        ],
    );
    let f: Vec<&str> = csv.lines().next().unwrap().split(',').collect();
    (f[0] == "1", f[2].to_string(), f[1].parse().unwrap())
}

#[tokio::test]
async fn hls_master_declares_codecs_resolution_frame_rate_and_measured_bandwidth() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let (_s, hls, master) = transcode_generated(&processor, "1280x720", "30", 10, true, &[]).await;

    assert!(
        master.starts_with("#EXTM3U\n#EXT-X-VERSION:7\n"),
        "{master}"
    );
    assert!(master.contains("#EXT-X-INDEPENDENT-SEGMENTS\n"), "{master}");
    let vs = variants(&master);
    assert_eq!(vs.len(), 2, "{master}");
    for (attrs, uri) in vs {
        let rung = uri.trim_end_matches("/index.m3u8");
        let seg = Segment::open(&hls, rung, 0);
        let kv = ffprobe(
            seg.path(),
            &[
                "-select_streams",
                "v",
                "-show_entries",
                "stream=width,height,profile,level",
                "-of",
                "default=nw=1",
            ],
        );
        let field = |k: &str| {
            kv.lines()
                .find_map(|l| l.strip_prefix(&format!("{k}=")))
                .unwrap_or_else(|| panic!("no {k} in {kv}"))
                .to_string()
        };
        let (profile, width, height) = (field("profile"), field("width"), field("height"));
        let level: u8 = field("level").parse().unwrap();
        assert_eq!(profile, "High", "{rung}");
        assert_eq!(attrs["RESOLUTION"], format!("{width}x{height}"), "{rung}");
        assert_eq!(
            attrs["CODECS"],
            format!("avc1.6400{level:02x},mp4a.40.2"),
            "{rung}"
        );
        assert_eq!(attrs["FRAME-RATE"], "30.000", "{rung}");

        let peak = segments(&hls, rung)
            .iter()
            .map(|(d, name)| {
                std::fs::metadata(hls.join(rung).join(name)).unwrap().len() as f64 * 8.0 / d
            })
            .fold(0.0, f64::max);
        let bandwidth: f64 = attrs["BANDWIDTH"].parse().unwrap();
        let average: f64 = attrs["AVERAGE-BANDWIDTH"].parse().unwrap();
        assert!(
            bandwidth >= peak,
            "{rung}: BANDWIDTH {bandwidth} < measured peak {peak}"
        );
        assert!(
            average > 0.0 && average <= bandwidth,
            "{rung}: AVERAGE-BANDWIDTH {average}"
        );
    }
}

#[tokio::test]
async fn hls_segments_are_fmp4_and_each_opens_on_an_idr_frame_at_its_grid_time() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let (_s, hls, _) = transcode_generated(&processor, "1280x720", "30", 10, true, &[]).await;

    for rung in ["360p", "720p"] {
        let playlist = std::fs::read_to_string(hls.join(rung).join("index.m3u8")).unwrap();
        assert!(
            playlist.contains("#EXT-X-MAP:URI=\"init.mp4\""),
            "{rung}: {playlist}"
        );
        let segs = segments(&hls, rung);
        let names: Vec<&str> = segs.iter().map(|(_, n)| n.as_str()).collect();
        assert_eq!(
            names,
            ["seg_000.m4s", "seg_001.m4s", "seg_002.m4s"],
            "{rung}"
        );
        for n in 0..segs.len() {
            let (key, pict, pts) = first_frame(&hls, rung, n);
            assert!(
                key && pict == "I",
                "{rung} seg {n} opens on {pict} (key={key})"
            );
            let grid = 4.0 * n as f64;
            assert!(
                (grid..grid + 0.1).contains(&pts),
                "{rung} seg {n} starts at {pts}, want ~{grid}"
            );
        }
    }
    let seg = Segment::open(&hls, "360p", 0);
    let audio_start: f64 = ffprobe(
        seg.path(),
        &[
            "-select_streams",
            "a",
            "-show_entries",
            "stream=start_time",
            "-of",
            "csv=p=0",
        ],
    )
    .parse()
    .unwrap();
    assert!(audio_start < 0.1, "audio starts at {audio_start}");
}

#[tokio::test]
async fn hls_gop_and_frame_rate_follow_a_24fps_silent_source() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let (_s, hls, master) = transcode_generated(&processor, "640x360", "24", 9, false, &[]).await;

    let vs = variants(&master);
    assert_eq!(vs.len(), 1);
    assert_eq!(vs[0].0["FRAME-RATE"], "24.000");
    assert!(
        !vs[0].0["CODECS"].contains("mp4a"),
        "no audio codec for a silent source"
    );
    for n in 0..segments(&hls, "360p").len() {
        let seg = Segment::open(&hls, "360p", n);
        let flags = ffprobe(
            seg.path(),
            &[
                "-select_streams",
                "v",
                "-show_entries",
                "packet=flags",
                "-of",
                "csv=p=0",
            ],
        );
        let keyframes = flags.lines().filter(|f| f.starts_with('K')).count();
        assert_eq!(
            keyframes, 1,
            "segment {n} has exactly one keyframe (fixed closed GOP)"
        );
    }
}

#[tokio::test]
async fn hls_variable_frame_rate_source_becomes_constant() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    // Jitter every timestamp by up to 8 ms, as phone recordings do.
    let vfr = [
        "-vf",
        "setpts=PTS+0.004*mod(N\\,3)/TB",
        "-fps_mode",
        "passthrough",
        "-video_track_timescale",
        "90000",
    ];
    let (_s, hls, master) = transcode_generated(&processor, "640x360", "30", 5, false, &vfr).await;

    assert_eq!(variants(&master)[0].0["FRAME-RATE"], "30.000");
    let seg = Segment::open(&hls, "360p", 0);
    let pts: Vec<f64> = ffprobe(
        seg.path(),
        &[
            "-select_streams",
            "v",
            "-show_entries",
            "frame=pts_time",
            "-of",
            "csv=p=0",
        ],
    )
    .lines()
    .map(|l| l.parse().unwrap())
    .collect();
    assert!(pts.len() > 30);
    for w in pts.windows(2) {
        assert!(
            (w[1] - w[0] - 1.0 / 30.0).abs() < 1e-3,
            "uneven frame step {} -> {}",
            w[0],
            w[1]
        );
    }
}

#[tokio::test]
async fn hls_video_is_yuv420p_bt709_with_square_pixels() {
    let Some(processor) = ffmpeg_processor() else {
        return;
    };
    let (_s, hls, _) = transcode_generated(&processor, "640x360", "30", 2, false, &[]).await;

    let seg = Segment::open(&hls, "360p", 0);
    let csv = ffprobe(
        seg.path(),
        &[
            "-select_streams",
            "v",
            "-show_entries",
            "stream=pix_fmt,sample_aspect_ratio,color_space,color_transfer,color_primaries",
            "-of",
            "default=nw=1",
        ],
    );
    for want in [
        "pix_fmt=yuv420p",
        "sample_aspect_ratio=1:1",
        "color_space=bt709",
        "color_transfer=bt709",
        "color_primaries=bt709",
    ] {
        assert!(csv.contains(want), "missing {want} in\n{csv}");
    }
}
