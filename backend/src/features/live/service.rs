//! Orchestration for the live slice: chunk ingest, ending a stream and
//! building its recording. Handlers stay thin; tests drive these with a fake
//! [`LiveConverter`].

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Bytes;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use uuid::Uuid;

use crate::core::error::{AppError, FieldError};
use crate::core::state::AppState;
use crate::features::videos::repository as videos;

use super::converter::{FfmpegLiveConverter, LiveConverter};
use super::playlist::{live_playlist, segment_file, TARGET_SECS};
use super::repository::{self as repo, LockedStream};
use super::rules::{segment_decision, SegmentDecision};

/// Largest accepted chunk body (`413` above it).
pub const MAX_SEGMENT_BYTES: usize = 16 * 1024 * 1024;
/// Longest accepted chunk: its EXTINF must round to ≤ TARGETDURATION.
pub const MAX_SEGMENT_MS: i32 = TARGET_SECS as i32 * 1000 + 499;
/// Chunks per stream (≈ 1 hour of 4 s chunks); bounds storage and the VOD.
pub const MAX_SEGMENTS: i32 = 900;
/// Chat messages one person may send per [`CHAT_WINDOW_SECS`].
pub const CHAT_BURST: i64 = 5;
pub const CHAT_WINDOW_SECS: i32 = 10;

pub const PLAYLIST_TYPE: &str = "application/vnd.apple.mpegurl";

pub fn playlist_key(stream: Uuid) -> String {
    format!("live/{stream}/index.m3u8")
}

fn segment_key(stream: Uuid, seq: i32) -> String {
    format!("live/{stream}/{}", segment_file(seq))
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Result of a chunk upload.
#[derive(Debug, Clone, serde::Serialize)]
pub struct SegmentOutcome {
    pub seq: i32,
    pub duration_ms: i32,
    /// `false` for an idempotent replay.
    pub created: bool,
}

/// A scratch directory under the system temp dir, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Result<Self, AppError> {
        let dir = std::env::temp_dir().join(format!("circleup-live-{}", Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).map_err(io_error)?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Unexpected(anyhow::anyhow!("live i/o error: {e}"))
}

fn too_long(ms: i32) -> AppError {
    AppError::Validation(vec![FieldError {
        field: "segment".into(),
        message: format!(
            "segments must be between 0 and {TARGET_SECS} seconds long (got {:.1} s)",
            f64::from(ms) / 1000.0
        ),
    }])
}

/// Accept chunk `seq` of `owner`'s stream. The stream row stays locked from
/// the decision to the commit, so concurrent uploads serialize.
pub async fn ingest_segment(
    state: &AppState,
    converter: &dyn LiveConverter,
    owner: Uuid,
    stream_id: Uuid,
    seq: i64,
    bytes: Bytes,
) -> Result<SegmentOutcome, AppError> {
    if bytes.is_empty() {
        return Err(AppError::bad_request("empty segment"));
    }
    let hash = sha256_hex(&bytes);

    let mut tx = state.db().begin().await?;
    let stream = repo::lock_owned(&mut tx, stream_id, owner)
        .await?
        .ok_or(AppError::NotFound("live stream"))?;
    if stream.status != "live" {
        return Err(AppError::conflict("this stream has ended"));
    }

    // Out-of-range seqs can't be stored; report them like any other gap.
    let expected = stream.last_seq.map_or(0, |s| s + 1);
    let Ok(seq) = i32::try_from(seq) else {
        return Err(AppError::conflict(format!(
            "expected segment {expected}, got {seq}"
        )));
    };
    let stored = if seq >= 0 {
        repo::stored_segment(&mut tx, stream_id, seq).await?
    } else {
        None
    };
    match segment_decision(
        stream.last_seq,
        seq,
        stored.as_ref().map(|s| s.0.as_str()),
        &hash,
    ) {
        SegmentDecision::AlreadyStored => {
            let duration_ms = stored.map_or(0, |s| s.1);
            tx.commit().await?;
            return Ok(SegmentOutcome {
                seq,
                duration_ms,
                created: false,
            });
        }
        SegmentDecision::Conflict(msg) => return Err(AppError::conflict(msg)),
        SegmentDecision::Accept => {}
    }
    if seq >= MAX_SEGMENTS {
        return Err(AppError::conflict(format!(
            "streams are limited to {MAX_SEGMENTS} segments; end this one and go live again"
        )));
    }

    let dir = TempDir::new()?;
    let chunk = dir.path().join("chunk.mp4");
    let out = dir.path().join("segment.ts");
    tokio::fs::write(&chunk, &bytes).await.map_err(io_error)?;
    let duration_ms = converter.to_segment(&chunk, &out).await?;
    if duration_ms <= 0 || duration_ms > MAX_SEGMENT_MS {
        return Err(too_long(duration_ms));
    }
    let segment = tokio::fs::read(&out).await.map_err(io_error)?;

    let key = segment_key(stream_id, seq);
    state.storage().upload(&key, "video/mp2t", segment).await?;
    repo::insert_segment(&mut tx, stream_id, seq, &key, duration_ms, &hash).await?;
    write_playlist(state, &mut tx, stream_id, false).await?;
    tx.commit().await?;

    Ok(SegmentOutcome {
        seq,
        duration_ms,
        created: true,
    })
}

async fn write_playlist(
    state: &AppState,
    conn: &mut PgConnection,
    stream: Uuid,
    ended: bool,
) -> Result<(), AppError> {
    let window = repo::window(conn, stream).await?;
    if window.is_empty() {
        return Ok(());
    }
    state
        .storage()
        .upload(
            &playlist_key(stream),
            PLAYLIST_TYPE,
            live_playlist(&window, ended).into_bytes(),
        )
        .await?;
    Ok(())
}

/// End a locked live stream inside `conn`'s transaction: mark it ended, close
/// its playlist and, when it has chunks, create the recording's video row.
/// Returns the VOD video id; the caller spawns [`spawn_vod`] after commit.
async fn end_locked(
    state: &AppState,
    conn: &mut PgConnection,
    stream: &LockedStream,
) -> Result<Option<Uuid>, AppError> {
    let vod = stream.last_seq.map(|_| Uuid::new_v4());
    let source_key = vod.map(|v| format!("videos/{}/{v}/source.mp4", stream.owner_id));
    repo::mark_ended(conn, stream, vod.zip(source_key.as_deref())).await?;
    write_playlist(state, conn, stream.id, true).await?;
    Ok(vod)
}

/// Start a stream for `owner`. A previous stream with no recent activity (the
/// phone died) is ended first; a fresh one is a 409.
pub async fn create_stream(state: &AppState, owner: Uuid, title: &str) -> Result<Uuid, AppError> {
    let mut tx = state.db().begin().await?;
    let mut stale_vod = None;
    if let Some(current) = repo::lock_current(&mut tx, owner).await? {
        if current.fresh {
            return Err(AppError::conflict("you are already live"));
        }
        stale_vod = end_locked(state, &mut tx, &current)
            .await?
            .map(|v| (current.id, v));
    }
    let id = repo::insert_stream(&mut tx, owner, title).await?;
    tx.commit().await?;
    if let Some((stream, _)) = stale_vod {
        spawn_vod(state, stream);
    }
    Ok(id)
}

/// End `owner`'s stream. Idempotent; `false` when missing or not theirs.
pub async fn end_stream(state: &AppState, owner: Uuid, stream_id: Uuid) -> Result<bool, AppError> {
    let mut tx = state.db().begin().await?;
    let Some(stream) = repo::lock_owned(&mut tx, stream_id, owner).await? else {
        return Ok(false);
    };
    if stream.status != "live" {
        return Ok(true);
    }
    let vod = end_locked(state, &mut tx, &stream).await?;
    tx.commit().await?;
    if vod.is_some() {
        spawn_vod(state, stream_id);
    }
    Ok(true)
}

/// Build the recording in the background with the real converter.
pub fn spawn_vod(state: &AppState, stream: Uuid) {
    let state = state.clone();
    tokio::spawn(async move {
        let converter: Arc<dyn LiveConverter> =
            Arc::new(FfmpegLiveConverter::from_config(state.config()));
        if let Err(err) = build_vod(&state, converter.as_ref(), stream).await {
            tracing::error!(%stream, error = %err, "live recording failed");
        }
    });
}

/// Join a stream's stored segments into its video's source and hand it to the
/// transcoding queue. On failure the video is marked `failed`.
pub async fn build_vod(
    state: &AppState,
    converter: &dyn LiveConverter,
    stream: Uuid,
) -> Result<(), AppError> {
    let row: Option<(Uuid, Uuid, Option<String>)> = sqlx::query_as(
        "SELECT v.id, v.author_id, v.source_key
           FROM live_streams s JOIN videos v ON v.id = s.vod_video_id
          WHERE s.id = $1 AND v.status = 'uploaded'",
    )
    .bind(stream)
    .fetch_optional(state.db())
    .await?;
    let Some((video, owner, Some(source_key))) = row else {
        return Ok(());
    };
    let result = async {
        let dir = TempDir::new()?;
        let mut files = Vec::new();
        for (i, key) in repo::all_segment_keys(state.db(), stream)
            .await?
            .iter()
            .enumerate()
        {
            let bytes = state
                .storage()
                .download(key)
                .await?
                .ok_or_else(|| AppError::Storage(format!("missing live segment {key}")))?;
            let path = dir.path().join(format!("{i:05}.ts"));
            tokio::fs::write(&path, bytes).await.map_err(io_error)?;
            files.push(path);
        }
        let out = dir.path().join("recording.mp4");
        converter.concat(&files, &out).await?;
        let bytes = tokio::fs::read(&out).await.map_err(io_error)?;
        state
            .storage()
            .upload(&source_key, "video/mp4", bytes)
            .await?;
        videos::finalize_owned(state.db(), video, owner).await?;
        Ok::<_, AppError>(())
    }
    .await;
    if result.is_err() {
        sqlx::query("UPDATE videos SET status = 'failed' WHERE id = $1 AND status = 'uploaded'")
            .bind(video)
            .execute(state.db())
            .await?;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_live_under_the_stream_prefix() {
        let id = Uuid::from_u128(7);
        assert_eq!(playlist_key(id), format!("live/{id}/index.m3u8"));
        assert_eq!(segment_key(id, 3), format!("live/{id}/seg_00003.ts"));
    }

    #[test]
    fn sha256_is_lowercase_hex() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn segment_length_limit_allows_rounding_to_the_target() {
        assert_eq!(MAX_SEGMENT_MS, 6499);
    }
}
