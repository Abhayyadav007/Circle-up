//! Chunk → MPEG-TS conversion and recording concatenation, behind a trait so
//! the ingest service can be tested without ffmpeg.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use tokio::process::Command;

use crate::core::config::Config;
use crate::core::error::AppError;

#[async_trait]
pub trait LiveConverter: Send + Sync {
    /// Convert one uploaded chunk at `chunk` into an MPEG-TS segment at `out`;
    /// returns the segment's duration in milliseconds. Undecodable input is a
    /// `BadRequest`.
    async fn to_segment(&self, chunk: &Path, out: &Path) -> Result<i32, AppError>;

    /// Join stored segments (in order) into one MP4 at `out`, without
    /// re-encoding.
    async fn concat(&self, segments: &[PathBuf], out: &Path) -> Result<(), AppError>;
}

/// Longest edge kept for the short side of live video (720p).
pub const MAX_SHORT_EDGE: u32 = 720;
/// Constant output frame rate; a keyframe every 2 s.
pub const FPS: u32 = 30;

/// Video filter: short edge ≤ 720 (even sizes, aspect kept), constant 30 fps,
/// 4:2:0 and square pixels so every chunk joins cleanly.
pub fn video_filter() -> String {
    format!(
        "scale=w='if(gt(iw,ih),-2,trunc(min({e},iw)/2)*2)':h='if(gt(iw,ih),trunc(min({e},ih)/2)*2,-2)',\
         fps={FPS},format=yuv420p,setsar=1",
        e = MAX_SHORT_EDGE
    )
}

/// ffmpeg arguments turning `chunk` into a TS segment. Chunks without audio get
/// a silent track so every segment (and the joined recording) has one.
pub fn segment_args(chunk: &Path, out: &Path, has_audio: bool) -> Vec<OsString> {
    let mut a: Vec<OsString> = Vec::new();
    let mut push = |s: &str| a.push(OsString::from(s));
    for s in ["-v", "error", "-nostdin", "-y", "-i"] {
        push(s);
    }
    a.push(chunk.into());
    if has_audio {
        a.extend(["-map", "0:v:0", "-map", "0:a:0"].map(OsString::from));
    } else {
        a.extend(
            [
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:cl=stereo",
                "-map",
                "0:v:0",
                "-map",
                "1:a:0",
                "-shortest",
            ]
            .map(OsString::from),
        );
    }
    let gop = (FPS * 2).to_string();
    a.extend(
        [
            "-vf",
            &video_filter(),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-profile:v",
            "main",
            "-g",
            &gop,
            "-keyint_min",
            &gop,
            "-sc_threshold",
            "0",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-ar",
            "48000",
            "-ac",
            "2",
            "-f",
            "mpegts",
        ]
        .map(OsString::from),
    );
    a.push(out.into());
    a
}

/// ffmpeg concat-demuxer list for `segments` (single quotes escaped).
pub fn concat_list(segments: &[PathBuf]) -> String {
    segments
        .iter()
        .map(|p| format!("file '{}'\n", p.to_string_lossy().replace('\'', "'\\''")))
        .collect()
}

/// The real converter: `ffmpeg` / `ffprobe` from config.
pub struct FfmpegLiveConverter {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl FfmpegLiveConverter {
    pub fn new(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
        }
    }

    pub fn from_config(config: &Config) -> Self {
        Self::new(&config.ffmpeg_path, &config.ffprobe_path)
    }

    /// Stream kinds in `file` (`video`, `audio`, …).
    async fn stream_kinds(&self, file: &Path) -> Result<Vec<String>, AppError> {
        let out = run(
            &self.ffprobe,
            [
                OsStr::new("-v"),
                OsStr::new("error"),
                OsStr::new("-show_entries"),
                OsStr::new("stream=codec_type"),
                OsStr::new("-of"),
                OsStr::new("csv=p=0"),
                file.as_os_str(),
            ],
        )
        .await?;
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .map(|l| l.trim().trim_end_matches(',').to_string())
            .filter(|l| !l.is_empty())
            .collect())
    }

    async fn duration_ms(&self, file: &Path) -> Result<i32, AppError> {
        let out = run(
            &self.ffprobe,
            [
                OsStr::new("-v"),
                OsStr::new("error"),
                OsStr::new("-show_entries"),
                OsStr::new("format=duration"),
                OsStr::new("-of"),
                OsStr::new("csv=p=0"),
                file.as_os_str(),
            ],
        )
        .await?;
        let secs: f64 = String::from_utf8_lossy(&out)
            .trim()
            .parse()
            .map_err(|_| AppError::bad_request("segment has no duration"))?;
        Ok((secs * 1000.0).round().clamp(0.0, f64::from(i32::MAX)) as i32)
    }
}

#[async_trait]
impl LiveConverter for FfmpegLiveConverter {
    async fn to_segment(&self, chunk: &Path, out: &Path) -> Result<i32, AppError> {
        let kinds = self.stream_kinds(chunk).await?;
        if !kinds.iter().any(|k| k == "video") {
            return Err(AppError::bad_request("segment has no video"));
        }
        let has_audio = kinds.iter().any(|k| k == "audio");
        run(&self.ffmpeg, segment_args(chunk, out, has_audio)).await?;
        self.duration_ms(out).await
    }

    async fn concat(&self, segments: &[PathBuf], out: &Path) -> Result<(), AppError> {
        let list = out.with_extension("txt");
        tokio::fs::write(&list, concat_list(segments))
            .await
            .map_err(io_error)?;
        let args: Vec<OsString> = vec![
            "-v".into(),
            "error".into(),
            "-nostdin".into(),
            "-y".into(),
            "-f".into(),
            "concat".into(),
            "-safe".into(),
            "0".into(),
            "-i".into(),
            list.clone().into(),
            "-c".into(),
            "copy".into(),
            "-bsf:a".into(),
            "aac_adtstoasc".into(),
            "-movflags".into(),
            "+faststart".into(),
            out.into(),
        ];
        let result = run(&self.ffmpeg, args).await.map(|_| ());
        let _ = tokio::fs::remove_file(&list).await;
        result
    }
}

/// Run a binary; `Err` (400) carries the last line of its stderr.
async fn run<I, S>(program: &Path, args: I) -> Result<Vec<u8>, AppError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let out = Command::new(program)
        .args(args)
        .kill_on_drop(true)
        .output()
        .await
        .map_err(|e| AppError::Unexpected(anyhow::anyhow!("could not run {program:?}: {e}")))?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let last = stderr
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("unknown error");
    Err(AppError::bad_request(format!(
        "could not read the segment: {}",
        last.trim()
    )))
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Unexpected(anyhow::anyhow!("live i/o error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strs(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    }

    fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
        let i = args
            .iter()
            .position(|a| a == flag)
            .unwrap_or_else(|| panic!("{flag}"));
        &args[i + 1]
    }

    #[test]
    fn segment_args_encode_h264_aac_mpegts_with_a_fixed_gop() {
        let a = strs(&segment_args(
            Path::new("in.mp4"),
            Path::new("out.ts"),
            true,
        ));
        assert_eq!(after(&a, "-i"), "in.mp4");
        assert_eq!(after(&a, "-c:v"), "libx264");
        assert_eq!(after(&a, "-c:a"), "aac");
        assert_eq!(after(&a, "-f"), "mpegts");
        assert_eq!(after(&a, "-g"), "60");
        assert_eq!(after(&a, "-sc_threshold"), "0");
        assert_eq!(a.last().unwrap(), "out.ts");
        assert!(!a.iter().any(|s| s.contains("anullsrc")));
    }

    #[test]
    fn silent_chunks_get_a_silent_audio_track() {
        let a = strs(&segment_args(
            Path::new("in.mp4"),
            Path::new("out.ts"),
            false,
        ));
        assert!(a.iter().any(|s| s == "anullsrc=r=48000:cl=stereo"));
        assert!(a.contains(&"1:a:0".to_string()) && a.contains(&"-shortest".to_string()));
    }

    #[test]
    fn filter_caps_the_short_edge_and_fixes_the_frame_rate() {
        let f = video_filter();
        assert!(
            f.contains("min(720,iw)") && f.contains("min(720,ih)"),
            "{f}"
        );
        assert!(f.contains("fps=30") && f.contains("format=yuv420p") && f.contains("setsar=1"));
    }

    #[test]
    fn concat_list_quotes_paths() {
        let list = concat_list(&[PathBuf::from("/a/seg 0.ts"), PathBuf::from("/b/it's.ts")]);
        assert_eq!(list, "file '/a/seg 0.ts'\nfile '/b/it'\\''s.ts'\n");
    }
}
