//! Re-package already transcoded videos with the current pipeline.
//!
//! Originals are deleted after a successful transcode, so the best remaining
//! source of a video is its highest rendition. For every
//! `<media>/videos/<uuid>/hls/master.m3u8` this rebuilds an MP4 from that
//! rendition (stream copy), runs it through a [`VideoProcessor`], and swaps
//! the new `hls/` tree and `thumbnail.jpg` into place. Object keys do not
//! change (`hls/master.m3u8`, `thumbnail.jpg`), so no database update is
//! needed. Re-encoding from a rendition loses a little quality; it is meant
//! for dev/mock media (see `tools/reprocess_videos.sh`).

use std::path::{Path, PathBuf};

use tokio::process::Command;
use uuid::Uuid;

use super::processor::VideoProcessor;
use crate::core::error::AppError;

/// Outcome of [`reprocess_media_dir`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ReprocessReport {
    /// Videos re-packaged, in id order.
    pub done: Vec<Uuid>,
    /// Videos that could not be re-packaged (their old files are kept).
    pub failed: Vec<(Uuid, String)>,
}

/// URI of the highest-resolution variant in a master playlist, if it is a
/// safe relative path (no `..`, no absolute path, no remote URL).
pub fn top_variant_uri(master: &str) -> Option<String> {
    let lines: Vec<&str> = master.lines().map(str::trim).collect();
    lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| {
            let attrs = line.strip_prefix("#EXT-X-STREAM-INF:")?;
            let uri = lines
                .get(i + 1)
                .filter(|u| !u.is_empty() && !u.starts_with('#'))?;
            let pixels = attrs
                .split(',')
                .find_map(|a| a.strip_prefix("RESOLUTION="))
                .and_then(|r| r.split_once('x'))
                .and_then(|(w, h)| Some(w.parse::<u64>().ok()? * h.parse::<u64>().ok()?))
                .unwrap_or(0);
            Some((pixels, *uri))
        })
        .max_by_key(|(pixels, _)| *pixels)
        .map(|(_, uri)| uri)
        .filter(|uri| {
            !uri.contains("..")
                && !uri.starts_with('/')
                && !uri.contains(':')
                && !uri.contains('\\')
        })
        .map(str::to_string)
}

/// Re-package every video under `<root>/videos/<uuid>/hls/`. Fails only if
/// `root` is not a directory; per-video problems land in the report.
pub async fn reprocess_media_dir(
    processor: &dyn VideoProcessor,
    ffmpeg: impl AsRef<Path>,
    root: &Path,
) -> Result<ReprocessReport, AppError> {
    if !tokio::fs::metadata(root)
        .await
        .map(|m| m.is_dir())
        .unwrap_or(false)
    {
        return Err(AppError::bad_request(format!(
            "media dir {root:?} not found"
        )));
    }
    let mut report = ReprocessReport::default();
    for (id, dir) in video_dirs(&root.join("videos")).await? {
        if tokio::fs::metadata(dir.join("hls/master.m3u8"))
            .await
            .is_err()
        {
            continue;
        }
        match reprocess_one(processor, ffmpeg.as_ref(), &dir).await {
            Ok(()) => report.done.push(id),
            Err(e) => report.failed.push((id, e.to_string())),
        }
    }
    Ok(report)
}

/// `(id, path)` of every `<videos>/<uuid>` directory, sorted by id.
async fn video_dirs(videos: &Path) -> Result<Vec<(Uuid, PathBuf)>, AppError> {
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(videos).await else {
        return Ok(out);
    };
    while let Some(entry) = entries.next_entry().await.map_err(io_error)? {
        let id = entry
            .file_name()
            .to_str()
            .and_then(|n| Uuid::parse_str(n).ok());
        if let (Some(id), true) = (id, entry.path().is_dir()) {
            out.push((id, entry.path()));
        }
    }
    out.sort_by_key(|(id, _)| *id);
    Ok(out)
}

async fn reprocess_one(
    processor: &dyn VideoProcessor,
    ffmpeg: &Path,
    dir: &Path,
) -> Result<(), AppError> {
    let hls = dir.join("hls");
    let master = tokio::fs::read_to_string(hls.join("master.m3u8"))
        .await
        .map_err(io_error)?;
    let top = top_variant_uri(&master)
        .ok_or_else(|| AppError::bad_request("no playable rendition in master.m3u8"))?;

    // Work inside the video's own dir so the final swap is a same-disk rename.
    let work = dir.join(".reprocess");
    let _ = tokio::fs::remove_dir_all(&work).await;
    tokio::fs::create_dir_all(work.join("out"))
        .await
        .map_err(io_error)?;
    let result = rebuild_and_swap(processor, ffmpeg, dir, &hls.join(&top), &work).await;
    let _ = tokio::fs::remove_dir_all(&work).await;
    result
}

async fn rebuild_and_swap(
    processor: &dyn VideoProcessor,
    ffmpeg: &Path,
    dir: &Path,
    rendition: &Path,
    work: &Path,
) -> Result<(), AppError> {
    let source = work.join("source.mp4");
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(rendition)
        .args(["-c", "copy", "-movflags", "+faststart"])
        .arg(&source)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(io_error)?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let last = err
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("unknown error");
        return Err(AppError::bad_request(format!(
            "could not rebuild a source from the rendition: {}",
            last.trim()
        )));
    }

    let video = processor.process(&source, &work.join("out")).await?;
    let new_hls = video
        .manifest
        .parent()
        .ok_or_else(|| AppError::bad_request("processor returned no hls dir"))?;

    // Swap: old tree aside, new tree in, then drop the old one. A failed move
    // puts the old tree back.
    let hls = dir.join("hls");
    let old = dir.join("hls.old");
    let _ = tokio::fs::remove_dir_all(&old).await;
    tokio::fs::rename(&hls, &old).await.map_err(io_error)?;
    if let Err(e) = tokio::fs::rename(new_hls, &hls).await {
        let _ = tokio::fs::rename(&old, &hls).await;
        return Err(io_error(e));
    }
    tokio::fs::rename(&video.thumbnail, dir.join("thumbnail.jpg"))
        .await
        .map_err(io_error)?;
    let _ = tokio::fs::remove_dir_all(&old).await;
    Ok(())
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Unexpected(anyhow::anyhow!("reprocess i/o error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn top_variant_is_the_highest_resolution() {
        let master =
            "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=1280x720\n720p/index.m3u8\n\
                      #EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\n360p/index.m3u8\n";
        assert_eq!(top_variant_uri(master).as_deref(), Some("720p/index.m3u8"));
    }

    #[test]
    fn top_variant_handles_portrait_and_quoted_attributes() {
        let master = "#EXTM3U\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.64001e,mp4a.40.2\",RESOLUTION=360x640,FRAME-RATE=30.000\n360p/index.m3u8\n\
            #EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"avc1.64001f,mp4a.40.2\",RESOLUTION=720x1280,FRAME-RATE=30.000\n720p/index.m3u8\n";
        assert_eq!(top_variant_uri(master).as_deref(), Some("720p/index.m3u8"));
    }

    #[test]
    fn top_variant_rejects_unsafe_or_missing_uris() {
        assert_eq!(top_variant_uri("#EXTM3U\n"), None);
        let escape = "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=2x2\n../../etc/index.m3u8\n";
        assert_eq!(top_variant_uri(escape), None);
        let absolute = "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=2x2\n/etc/index.m3u8\n";
        assert_eq!(top_variant_uri(absolute), None);
        let remote = "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=2x2\nhttps://x.test/a.m3u8\n";
        assert_eq!(top_variant_uri(remote), None);
    }
}
