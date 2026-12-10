//! The polling worker: claim a job, transcode, publish, record the outcome.
//!
//! Lifecycle of one job (see the slice README for the full picture):
//!
//! 1. claim (`queued`, or `running` with a lock older than [`LOCK_TIMEOUT`]),
//!    bumping `attempts`; the video becomes `processing`;
//! 2. download the original upload into a scratch dir;
//! 3. transcode via the [`VideoProcessor`], heartbeating the lock meanwhile;
//! 4. upload every output at a deterministic key (`videos/<id>/...`);
//! 5. mark the job `done` and the video `ready`, then delete the original.
//!
//! Any error sends the job back to `queued` with `last_error` set, until the
//! [`MAX_ATTEMPTS`]th failure marks job and video `failed`.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tokio::io::AsyncWriteExt;
use uuid::Uuid;

use super::ffmpeg::FfmpegProcessor;
use super::processor::{ProcessedVideo, VideoProcessor};
use super::repository::{self as repo, ClaimedJob, Published};
use crate::core::config::VideoLimits;
use crate::core::error::AppError;
use crate::core::media_token::{MediaOp, MediaSigner};
use crate::core::state::AppState;
use crate::core::storage::StorageService;
use crate::features::videos::dto::{check_duration, VideoKind};

/// Attempts before a job is given up on.
pub const MAX_ATTEMPTS: i32 = 3;
/// A `running` job whose lock is older than this is presumed dead.
pub const LOCK_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// How often a busy worker refreshes its lock (well inside `LOCK_TIMEOUT`).
const HEARTBEAT: Duration = Duration::from_secs(60);

const NOT_FOUND: &str = "the uploaded file was not found";
const ABANDONED: &str = "transcoding stopped unexpectedly; please upload again";

/// `last_error` is shown to the creator; ffmpeg can be chatty.
const MAX_ERROR_CHARS: usize = 500;

/// Object key for a file the processor wrote at `relative` inside its output
/// dir. Deterministic, so a retried job overwrites rather than duplicates.
fn output_key(video_id: Uuid, relative: &Path) -> String {
    let rel = relative
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/");
    format!("videos/{video_id}/{rel}")
}

fn content_type_for(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("ts") => "video/mp2t",
        Some("m4s") => "video/iso.segment",
        Some("mp4") => "video/mp4",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        _ => "application/octet-stream",
    }
}

fn error_message(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.chars().count() <= MAX_ERROR_CHARS {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(MAX_ERROR_CHARS - 1).collect();
    out.push('…');
    out
}

/// What one [`Worker::run_once`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    /// Transcoded and published; the video is `ready`.
    Ready { video_id: Uuid },
    /// This attempt failed; the job is queued again.
    Retrying { video_id: Uuid, error: String },
    /// Out of attempts; job and video are `failed`.
    Failed { video_id: Uuid, error: String },
    /// The job was reclaimed by another worker or its video deleted while we
    /// worked; nothing was recorded.
    Superseded { video_id: Uuid },
}

pub struct Worker {
    db: PgPool,
    storage: Arc<dyn StorageService>,
    processor: Arc<dyn VideoProcessor>,
    http: reqwest::Client,
    heartbeat: Duration,
    poll: Duration,
    limits: VideoLimits,
    /// Signs HTTP source downloads from a `/media` server, whose upload
    /// sources are never public.
    media_signer: Option<MediaSigner>,
}

/// Start the in-process worker for the app. If `ffmpeg` cannot run, logs an
/// error and returns without polling, so jobs wait in `queued` instead of
/// burning their attempts.
pub fn spawn(state: &AppState) -> tokio::task::JoinHandle<()> {
    let config = state.config();
    let processor = FfmpegProcessor::new(&config.ffmpeg_path, &config.ffprobe_path);
    let worker = Worker::new(
        state.db().clone(),
        state.storage().clone(),
        Arc::new(processor.clone()),
    )
    .with_poll_interval(Duration::from_secs(config.worker_poll_secs.max(1)))
    .with_limits(config.video.clone())
    .with_media_signer(state.media_signer().clone());
    tokio::spawn(async move {
        if !processor.is_available().await {
            tracing::error!(
                "video worker not started: ffmpeg not runnable (set FFMPEG_PATH/FFPROBE_PATH)"
            );
            return;
        }
        tracing::info!("video worker started");
        worker.run().await;
    })
}

impl Worker {
    pub fn new(
        db: PgPool,
        storage: Arc<dyn StorageService>,
        processor: Arc<dyn VideoProcessor>,
    ) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .build()
            .unwrap_or_default();
        Self {
            db,
            storage,
            processor,
            http,
            heartbeat: HEARTBEAT,
            poll: Duration::from_secs(5),
            limits: VideoLimits::default(),
            media_signer: None,
        }
    }

    /// Duration limits re-checked against the probed source (defaults to
    /// [`VideoLimits::default`]).
    pub fn with_limits(mut self, limits: VideoLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Override the lock-refresh interval (tests).
    pub fn with_heartbeat(mut self, every: Duration) -> Self {
        self.heartbeat = every;
        self
    }

    /// Sign source downloads (see [`Worker::download`]).
    pub fn with_media_signer(mut self, signer: MediaSigner) -> Self {
        self.media_signer = Some(signer);
        self
    }

    pub fn with_poll_interval(mut self, every: Duration) -> Self {
        self.poll = every;
        self
    }

    /// Poll forever: work while there are jobs, sleep `poll` when idle.
    pub async fn run(self) {
        loop {
            match self.run_once().await {
                Ok(Some(_)) => continue,
                Ok(None) => {}
                Err(e) => tracing::error!(error = %e, "video worker: queue error"),
            }
            tokio::time::sleep(self.poll).await;
        }
    }

    /// Handle at most one job. `Ok(None)` when there was nothing to do.
    /// `Err` only for queue (database) errors; transcode errors are recorded
    /// on the job and reported as an outcome.
    pub async fn run_once(&self) -> Result<Option<JobOutcome>, AppError> {
        if let Some(video_id) =
            repo::fail_abandoned(&self.db, MAX_ATTEMPTS, LOCK_TIMEOUT, ABANDONED).await?
        {
            tracing::warn!(%video_id, "video job abandoned on its last attempt");
            return Ok(Some(JobOutcome::Failed {
                video_id,
                error: ABANDONED.to_string(),
            }));
        }
        let Some(job) = repo::claim(&self.db, MAX_ATTEMPTS, LOCK_TIMEOUT).await? else {
            return Ok(None);
        };
        let video_id = job.video_id;
        tracing::info!(%video_id, attempt = job.attempt, "video job claimed");

        let scratch = Scratch::new(&job).await?;
        let result = tokio::select! {
            res = self.transcode_and_upload(&job, scratch.path()) => Some(res),
            () = self.keep_lock(&job) => None,
        };

        let outcome = match result {
            None => JobOutcome::Superseded { video_id },
            Some(Ok(uploaded)) => {
                if repo::complete(&self.db, &job, &uploaded.published).await? {
                    if let Some(key) = &job.source_key {
                        if let Err(e) = self.storage.delete(key).await {
                            tracing::warn!(%video_id, error = %e, "could not delete source");
                        }
                    }
                    JobOutcome::Ready { video_id }
                } else {
                    self.discard_outputs(&job, &uploaded).await?;
                    JobOutcome::Superseded { video_id }
                }
            }
            Some(Err(e)) => {
                let error = error_message(&e.to_string());
                match repo::record_failure(&self.db, &job, &error, MAX_ATTEMPTS).await? {
                    Some(true) => JobOutcome::Failed { video_id, error },
                    Some(false) => JobOutcome::Retrying { video_id, error },
                    None => JobOutcome::Superseded { video_id },
                }
            }
        };
        tracing::info!(?outcome, "video job finished");
        Ok(Some(outcome))
    }

    /// Resolves only when the job is lost (reclaimed or deleted).
    async fn keep_lock(&self, job: &ClaimedJob) {
        let mut tick = tokio::time::interval(self.heartbeat);
        tick.tick().await; // the first tick is immediate; we were just claimed
        loop {
            tick.tick().await;
            match repo::heartbeat(&self.db, job).await {
                Ok(true) => {}
                Ok(false) => return,
                Err(e) => tracing::warn!(error = %e, "video worker heartbeat failed"),
            }
        }
    }

    async fn transcode_and_upload(
        &self,
        job: &ClaimedJob,
        scratch: &Path,
    ) -> Result<Uploaded, AppError> {
        let key = job
            .source_key
            .as_deref()
            .ok_or_else(|| AppError::bad_request("no file was uploaded for this video"))?;
        let ext = Path::new(key)
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("bin");
        let source = scratch.join(format!("source.{ext}"));
        self.download(key, &source).await?;

        let out = scratch.join("out");
        tokio::fs::create_dir_all(&out).await.map_err(io_error)?;
        let video = self.processor.process(&source, &out).await?;
        // The upload-time check trusts a client-reported (optional) duration;
        // this one uses the measured duration, before anything is stored.
        let kind = if job.kind == "reel" {
            VideoKind::Reel
        } else {
            VideoKind::Video
        };
        check_duration(kind, video.duration_ms, &self.limits)?;
        self.upload_outputs(job.video_id, &out, &video).await
    }

    /// Fetch the original upload to `dest`: directly from storage when it
    /// serves media itself (local disk), else over HTTP from its public URL.
    async fn download(&self, key: &str, dest: &Path) -> Result<(), AppError> {
        if self.storage.serves_media() {
            let (bytes, _) = self
                .storage
                .fetch(key)
                .await?
                .ok_or_else(|| AppError::bad_request(NOT_FOUND))?;
            return tokio::fs::write(dest, bytes).await.map_err(io_error);
        }

        // Sources are restricted on a `/media` server: sign the download when
        // the storage can serve a signed URL (R2 cannot and uses its own URL).
        let url = self
            .media_signer
            .as_ref()
            .and_then(|signer| {
                let expires_at = crate::core::state::now_unix() + 15 * 60;
                let token = signer.sign(MediaOp::Get, key, expires_at);
                self.storage.signed_read_url(key, &token)
            })
            .unwrap_or_else(|| self.storage.get_url(key));
        let mut res = self.http.get(&url).send().await.map_err(|e| {
            AppError::Upstream(format!("could not download the uploaded file: {e}"))
        })?;
        if res.status() == reqwest::StatusCode::NOT_FOUND {
            return Err(AppError::bad_request(NOT_FOUND));
        }
        if !res.status().is_success() {
            return Err(AppError::Upstream(format!(
                "could not download the uploaded file (HTTP {})",
                res.status().as_u16()
            )));
        }
        let mut file = tokio::fs::File::create(dest).await.map_err(io_error)?;
        while let Some(chunk) = res
            .chunk()
            .await
            .map_err(|e| AppError::Upstream(format!("download interrupted: {e}")))?
        {
            file.write_all(&chunk).await.map_err(io_error)?;
        }
        file.flush().await.map_err(io_error)
    }

    async fn upload_outputs(
        &self,
        video_id: Uuid,
        out: &Path,
        video: &ProcessedVideo,
    ) -> Result<Uploaded, AppError> {
        let relative = |p: &Path| -> Result<PathBuf, AppError> {
            p.strip_prefix(out).map(Path::to_path_buf).map_err(|_| {
                AppError::Unexpected(anyhow::anyhow!("processor wrote {p:?} outside its out dir"))
            })
        };
        let mut keys = Vec::new();
        for file in files_under(out).await? {
            let rel = relative(&file)?;
            let key = output_key(video_id, &rel);
            let bytes = tokio::fs::read(&file).await.map_err(io_error)?;
            self.storage
                .upload(&key, content_type_for(&rel), bytes)
                .await?;
            keys.push(key);
        }
        let published = Published {
            hls_manifest_key: output_key(video_id, &relative(&video.manifest)?),
            thumbnail_key: output_key(video_id, &relative(&video.thumbnail)?),
            duration_ms: i32::try_from(video.duration_ms).unwrap_or(i32::MAX),
            width: video.width,
            height: video.height,
        };
        Ok(Uploaded { published, keys })
    }

    /// After losing the job: if the video is gone (deleted mid-transcode),
    /// remove what we uploaded and its original; if another worker took over,
    /// leave everything, since it writes the very same keys.
    async fn discard_outputs(&self, job: &ClaimedJob, uploaded: &Uploaded) -> Result<(), AppError> {
        if repo::job_exists(&self.db, job.job_id).await? {
            return Ok(());
        }
        for key in uploaded.keys.iter().chain(job.source_key.as_ref()) {
            if let Err(e) = self.storage.delete(key).await {
                tracing::warn!(%key, error = %e, "could not delete orphaned object");
            }
        }
        Ok(())
    }
}

/// Outputs of a transcode, uploaded to storage.
struct Uploaded {
    published: Published,
    /// Every object key written, for cleanup if the video was deleted.
    keys: Vec<String>,
}

/// Per-attempt scratch directory, removed when dropped.
struct Scratch(PathBuf);

impl Scratch {
    async fn new(job: &ClaimedJob) -> Result<Self, AppError> {
        let dir = std::env::temp_dir()
            .join("circleup-transcode")
            .join(format!("{}-{}", job.job_id, job.attempt));
        // A leftover from a crashed run of this very attempt is stale.
        let _ = tokio::fs::remove_dir_all(&dir).await;
        tokio::fs::create_dir_all(&dir).await.map_err(io_error)?;
        Ok(Self(dir))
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

/// Every regular file below `root`, recursively.
async fn files_under(root: &Path) -> Result<Vec<PathBuf>, AppError> {
    let mut files = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let mut entries = tokio::fs::read_dir(&dir).await.map_err(io_error)?;
        while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
            let kind = entry.file_type().await.map_err(io_error)?;
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Unexpected(anyhow::anyhow!("transcode i/o error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_types_cover_hls_outputs() {
        assert_eq!(
            content_type_for(Path::new("hls/master.m3u8")),
            "application/vnd.apple.mpegurl"
        );
        assert_eq!(
            content_type_for(Path::new("hls/720p/seg_000.ts")),
            "video/mp2t"
        );
        assert_eq!(
            content_type_for(Path::new("hls/720p/seg_000.m4s")),
            "video/iso.segment"
        );
        assert_eq!(
            content_type_for(Path::new("hls/720p/init.mp4")),
            "video/mp4"
        );
        assert_eq!(content_type_for(Path::new("thumbnail.jpg")), "image/jpeg");
        assert_eq!(
            content_type_for(Path::new("other.bin")),
            "application/octet-stream"
        );
    }

    #[test]
    fn output_keys_are_deterministic_per_video() {
        let id = Uuid::nil();
        assert_eq!(
            output_key(id, Path::new("hls/720p/seg_001.ts")),
            "videos/00000000-0000-0000-0000-000000000000/hls/720p/seg_001.ts"
        );
    }

    #[test]
    fn error_messages_are_trimmed_and_capped() {
        assert_eq!(error_message("  bad input \n"), "bad input");
        let long = "é".repeat(2_000);
        let msg = error_message(&long);
        assert_eq!(msg.chars().count(), MAX_ERROR_CHARS);
        assert!(msg.ends_with('…'));
    }
}
