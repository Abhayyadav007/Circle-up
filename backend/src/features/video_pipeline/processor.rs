//! The transcoding abstraction. The worker only knows this trait, so `ffmpeg`
//! can later be swapped for a managed service (Mux, Cloudflare Stream).

use std::path::{Path, PathBuf};

use async_trait::async_trait;

use crate::core::error::AppError;

/// One rung of the HLS ladder. `height` is the short edge of the output (so a
/// vertical 1080x1920 reel's "1080p" rung is 1080 px wide).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rendition {
    pub height: i32,
    /// Peak video bitrate (kbit/s); the encoder runs capped-CRF under it.
    pub video_kbps: u32,
}

impl Rendition {
    /// Folder / label for this rung, e.g. `720p`.
    pub fn name(&self) -> String {
        format!("{}p", self.height)
    }
}

/// Standard rungs, smallest first.
const LADDER: [Rendition; 3] = [
    Rendition {
        height: 360,
        video_kbps: 800,
    },
    Rendition {
        height: 720,
        video_kbps: 2_800,
    },
    Rendition {
        height: 1080,
        video_kbps: 5_000,
    },
];

/// The renditions to produce for a source whose short edge is
/// `source_height` px: the standard rungs at or below the source, never an
/// upscale. A source smaller than the lowest rung gets exactly one rung at its
/// own (even-rounded) size.
pub fn ladder_for(source_height: i32) -> Vec<Rendition> {
    let rungs: Vec<Rendition> = LADDER
        .iter()
        .copied()
        .filter(|r| r.height <= source_height)
        .collect();
    if !rungs.is_empty() {
        return rungs;
    }
    vec![Rendition {
        height: (source_height & !1).max(2),
        video_kbps: LADDER[0].video_kbps,
    }]
}

/// What a successful transcode produced, all paths inside the `out_dir` that
/// was passed to [`VideoProcessor::process`].
#[derive(Debug, Clone)]
pub struct ProcessedVideo {
    pub duration_ms: i64,
    /// Display dimensions of the source (rotation applied).
    pub width: i32,
    pub height: i32,
    pub renditions: Vec<Rendition>,
    pub thumbnail: PathBuf,
    /// HLS master playlist.
    pub manifest: PathBuf,
}

#[async_trait]
pub trait VideoProcessor: Send + Sync {
    /// Transcode `source` into HLS renditions + a thumbnail under `out_dir`.
    /// An `Err` is recorded as the job's `last_error`, so its message must be
    /// fit for the creator to read.
    async fn process(&self, source: &Path, out_dir: &Path) -> Result<ProcessedVideo, AppError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heights(source: i32) -> Vec<i32> {
        ladder_for(source).iter().map(|r| r.height).collect()
    }

    #[test]
    fn ladder_never_upscales() {
        assert_eq!(heights(1080), vec![360, 720, 1080]);
        assert_eq!(heights(720), vec![360, 720]);
        assert_eq!(heights(1000), vec![360, 720]);
        assert_eq!(heights(2160), vec![360, 720, 1080]);
    }

    #[test]
    fn ladder_below_360_has_one_rung_at_source_height() {
        assert_eq!(heights(240), vec![240]);
    }

    #[test]
    fn ladder_rounds_odd_source_height_down_to_even() {
        // libx264 with yuv420p needs even dimensions.
        assert_eq!(heights(241), vec![240]);
    }

    #[test]
    fn ladder_bitrates_grow_with_height() {
        let ladder = ladder_for(1080);
        assert!(ladder.windows(2).all(|w| w[0].video_kbps < w[1].video_kbps));
    }

    #[test]
    fn rendition_name_is_height_with_p() {
        assert_eq!(ladder_for(720)[1].name(), "720p");
    }
}
