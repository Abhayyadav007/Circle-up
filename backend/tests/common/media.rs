//! Real, tiny media files for mock data, generated with `ffmpeg` on first use.
//!
//! Every clip is a synthetic test pattern (`testsrc2` + a sine tone), so no
//! third-party media is ever involved. Files are cached in a temp directory
//! keyed by [`CACHE_VERSION`] and written atomically (temp file + rename), so
//! parallel tests and repeated seeder runs share them safely.
//!
//! This file depends only on `std`: it is shared verbatim with the dev seeder
//! (`src/bin/seed.rs` includes it with `#[path]`).

use std::path::{Path, PathBuf};
use std::process::Command;

/// Bump when the recipes below change, so stale cached files are not reused.
pub const CACHE_VERSION: &str = "v1";

/// Where Homebrew installs ffmpeg on Apple Silicon (the project default).
pub const DEFAULT_FFMPEG: &str = "/opt/homebrew/bin/ffmpeg";

/// One mock media file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Asset {
    /// Vertical 360x640 reel, 3 s, with audio.
    Reel { variant: u8 },
    /// Landscape 1280x720 long video, 4 s, with audio.
    LongVideo { variant: u8 },
    /// 256x144, 2 s, no audio: smaller than the lowest (360p) rung.
    Tiny,
    /// An MP4 that holds only an audio track.
    AudioOnly,
    /// Bytes that start like an MP4 but are garbage.
    Corrupt,
    /// An empty file.
    ZeroByte,
    /// Square 640x640 JPEG for image posts.
    PostImage { variant: u8 },
}

impl Asset {
    pub fn file_name(self) -> String {
        match self {
            Asset::Reel { variant } => format!("reel_{variant}.mp4"),
            Asset::LongVideo { variant } => format!("long_{variant}.mp4"),
            Asset::Tiny => "tiny_144p.mp4".into(),
            Asset::AudioOnly => "audio_only.mp4".into(),
            Asset::Corrupt => "corrupt.mp4".into(),
            Asset::ZeroByte => "zero_byte.mp4".into(),
            Asset::PostImage { variant } => format!("post_{variant}.jpg"),
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Asset::PostImage { .. } => "image/jpeg",
            _ => "video/mp4",
        }
    }

    /// `(width, height)` of the video stream ffmpeg is asked to produce, for
    /// assets that have one.
    pub fn dimensions(self) -> Option<(i32, i32)> {
        match self {
            Asset::Reel { .. } => Some((360, 640)),
            Asset::LongVideo { .. } => Some((1280, 720)),
            Asset::Tiny => Some((256, 144)),
            Asset::PostImage { .. } => Some((640, 640)),
            Asset::AudioOnly | Asset::Corrupt | Asset::ZeroByte => None,
        }
    }

    /// Nominal duration in ms, for assets that have one.
    pub fn duration_ms(self) -> Option<i64> {
        match self {
            Asset::Reel { .. } => Some(3_000),
            Asset::LongVideo { .. } => Some(4_000),
            Asset::Tiny | Asset::AudioOnly => Some(2_000),
            _ => None,
        }
    }

    /// Whether producing this asset needs ffmpeg.
    pub fn needs_ffmpeg(self) -> bool {
        !matches!(self, Asset::Corrupt | Asset::ZeroByte)
    }
}

/// Hue rotation per variant, so seeded clips do not all look identical.
fn hue(variant: u8) -> u32 {
    (u32::from(variant) * 47) % 360
}

/// Tone per variant (Hz).
fn tone(variant: u8) -> u32 {
    330 + (u32::from(variant) % 8) * 55
}

/// Deterministic garbage that starts with an MP4 `ftyp` box header, so naive
/// sniffing thinks it is a video while ffprobe rejects it.
pub fn corrupt_bytes() -> Vec<u8> {
    let mut out = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2".to_vec();
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    while out.len() < 64 * 1024 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        out.extend_from_slice(&state.to_le_bytes());
    }
    out
}

/// ffmpeg arguments (after `-y -loglevel error`) that write `asset` to `out`.
pub fn ffmpeg_args(asset: Asset, out: &Path) -> Vec<String> {
    let s = |v: &str| v.to_string();
    let out = out.to_string_lossy().to_string();
    let video = |size: &str, secs: u32, variant: u8| {
        vec![
            s("-f"),
            s("lavfi"),
            s("-i"),
            format!(
                "testsrc2=size={size}:rate=24:duration={secs},hue=h={}",
                hue(variant)
            ),
        ]
    };
    let audio = |secs: u32, variant: u8| {
        vec![
            s("-f"),
            s("lavfi"),
            s("-i"),
            format!("sine=frequency={}:duration={secs}", tone(variant)),
        ]
    };
    let h264 = || {
        vec![
            s("-c:v"),
            s("libx264"),
            s("-preset"),
            s("veryfast"),
            s("-crf"),
            s("35"),
            s("-pix_fmt"),
            s("yuv420p"),
        ]
    };
    let aac = || vec![s("-c:a"), s("aac"), s("-b:a"), s("32k"), s("-shortest")];
    let mp4 = |o: &str| vec![s("-movflags"), s("+faststart"), s(o)];

    match asset {
        Asset::Reel { variant } => [
            video("360x640", 3, variant),
            audio(3, variant),
            h264(),
            aac(),
            mp4(&out),
        ]
        .concat(),
        Asset::LongVideo { variant } => [
            video("1280x720", 4, variant),
            audio(4, variant),
            h264(),
            aac(),
            mp4(&out),
        ]
        .concat(),
        Asset::Tiny => [video("256x144", 2, 0), h264(), vec![s("-an")], mp4(&out)].concat(),
        Asset::AudioOnly => [audio(2, 0), vec![s("-vn")], aac(), mp4(&out)].concat(),
        Asset::PostImage { variant } => [
            vec![
                s("-f"),
                s("lavfi"),
                s("-i"),
                format!("testsrc2=size=640x640:rate=1,hue=h={}", hue(variant)),
            ],
            vec![s("-frames:v"), s("1"), s("-q:v"), s("5"), out],
        ]
        .concat(),
        Asset::Corrupt | Asset::ZeroByte => Vec::new(),
    }
}

/// Generator + cache for mock media.
#[derive(Debug, Clone)]
pub struct MockMedia {
    ffmpeg: PathBuf,
    dir: PathBuf,
}

impl MockMedia {
    pub fn new(ffmpeg: impl Into<PathBuf>, dir: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            dir: dir.into(),
        }
    }

    /// The shared cache directory for this [`CACHE_VERSION`].
    pub fn default_dir() -> PathBuf {
        std::env::temp_dir().join(format!("circleup-mock-media-{CACHE_VERSION}"))
    }

    /// Find a runnable ffmpeg (`$FFMPEG_PATH`, then [`DEFAULT_FFMPEG`], then
    /// `ffmpeg` on `PATH`). `None` when there is none.
    pub fn locate() -> Option<Self> {
        let candidates = std::env::var("FFMPEG_PATH")
            .ok()
            .into_iter()
            .chain([DEFAULT_FFMPEG.to_string(), "ffmpeg".to_string()]);
        for candidate in candidates {
            if ffmpeg_runs(Path::new(&candidate)) {
                return Some(Self::new(candidate, Self::default_dir()));
            }
        }
        None
    }

    pub fn ffmpeg(&self) -> &Path {
        &self.ffmpeg
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Path of `asset`, generating it first if it is not cached yet.
    pub fn path(&self, asset: Asset) -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&self.dir)?;
        let target = self.dir.join(asset.file_name());
        if target.exists() {
            return Ok(target);
        }
        // Unique temp name in the same dir, so the final rename is atomic.
        let tmp = self.dir.join(format!(
            ".{}.{}.{}.tmp{}",
            asset.file_name(),
            std::process::id(),
            unique_suffix(),
            Path::new(&asset.file_name())
                .extension()
                .map(|e| format!(".{}", e.to_string_lossy()))
                .unwrap_or_default()
        ));
        match asset {
            Asset::ZeroByte => std::fs::write(&tmp, [])?,
            Asset::Corrupt => std::fs::write(&tmp, corrupt_bytes())?,
            _ => {
                let out = Command::new(&self.ffmpeg)
                    .args(["-y", "-loglevel", "error"])
                    .args(ffmpeg_args(asset, &tmp))
                    .output()?;
                if !out.status.success() {
                    let _ = std::fs::remove_file(&tmp);
                    return Err(std::io::Error::other(format!(
                        "ffmpeg failed for {asset:?}: {}",
                        String::from_utf8_lossy(&out.stderr).trim()
                    )));
                }
            }
        }
        std::fs::rename(&tmp, &target)?;
        Ok(target)
    }

    /// Bytes of `asset` (generated on first use).
    pub fn bytes(&self, asset: Asset) -> std::io::Result<Vec<u8>> {
        std::fs::read(self.path(asset)?)
    }
}

fn ffmpeg_runs(path: &Path) -> bool {
    Command::new(path)
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

fn unique_suffix() -> u128 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    nanos ^ u128::from(COUNTER.fetch_add(1, Ordering::Relaxed))
}
