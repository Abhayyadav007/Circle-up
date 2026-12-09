//! [`VideoProcessor`] backed by the `ffmpeg` / `ffprobe` binaries.
//!
//! One `ffprobe` call reads the source's metadata, then one `ffmpeg` call per
//! rung writes `<rung>/index.m3u8` + `.ts` segments, a single frame becomes the
//! thumbnail, and a hand-written master playlist ties the rungs together.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use serde::Deserialize;
use tokio::process::Command;

use super::processor::{ladder_for, ProcessedVideo, Rendition, VideoProcessor};
use crate::core::error::AppError;

/// Target HLS segment length (seconds); keyframes are forced on this grid so
/// every rung's segments line up for clean quality switches.
const SEGMENT_SECS: u32 = 4;

/// Audio bitrate for every rung (kbit/s) when the source has sound.
const AUDIO_KBPS: u32 = 128;

/// What `ffprobe` told us about a source, rotation already applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceInfo {
    pub duration_ms: i64,
    /// Display width/height (a phone video recorded rotated is reported as it
    /// is shown, not as it is stored).
    pub width: i32,
    pub height: i32,
    pub has_audio: bool,
}

impl SourceInfo {
    /// The edge the ladder is measured on: height for landscape, width for
    /// portrait, so a vertical reel gets the same rungs as a landscape video.
    pub fn short_edge(&self) -> i32 {
        self.width.min(self.height)
    }
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    #[serde(default)]
    format: ProbeFormat,
}

#[derive(Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    width: Option<i32>,
    height: Option<i32>,
    duration: Option<String>,
    #[serde(default)]
    side_data_list: Vec<ProbeSideData>,
    #[serde(default)]
    tags: ProbeTags,
}

#[derive(Deserialize)]
struct ProbeSideData {
    rotation: Option<f64>,
}

#[derive(Deserialize, Default)]
struct ProbeTags {
    rotate: Option<String>,
}

#[derive(Deserialize, Default)]
struct ProbeFormat {
    duration: Option<String>,
}

/// Parse `ffprobe -print_format json -show_format -show_streams` output. The
/// `Err` is a creator-readable reason.
pub fn parse_probe(json: &[u8]) -> Result<SourceInfo, String> {
    let probe: Probe =
        serde_json::from_slice(json).map_err(|_| "could not read the video file".to_string())?;

    let has_audio = probe
        .streams
        .iter()
        .any(|s| s.codec_type.as_deref() == Some("audio"));
    let video = probe
        .streams
        .iter()
        .find(|s| s.codec_type.as_deref() == Some("video"))
        .ok_or_else(|| "the file has no video stream".to_string())?;
    let (width, height) = match (video.width, video.height) {
        (Some(w), Some(h)) if w > 0 && h > 0 => (w, h),
        _ => return Err("could not read the video's dimensions".to_string()),
    };

    let duration_secs = probe
        .format
        .duration
        .as_deref()
        .or(video.duration.as_deref())
        .and_then(|d| d.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d >= 0.0)
        .ok_or_else(|| "could not read the video's duration".to_string())?;

    let rotation = video
        .side_data_list
        .iter()
        .find_map(|d| d.rotation)
        .or_else(|| video.tags.rotate.as_deref().and_then(|r| r.parse().ok()))
        .unwrap_or(0.0);
    let quarter_turns = ((rotation / 90.0).round() as i64).rem_euclid(4);
    let (width, height) = if quarter_turns % 2 == 1 {
        (height, width)
    } else {
        (width, height)
    };

    Ok(SourceInfo {
        duration_ms: (duration_secs * 1000.0).round() as i64,
        width,
        height,
        has_audio,
    })
}

/// Output frame size for `rung`: the short edge becomes `rung.height`, the
/// long edge keeps the aspect ratio, both even (libx264 + yuv420p needs that).
pub fn output_size(width: i32, height: i32, rung: Rendition) -> (i32, i32) {
    let scale = |long: i32, short: i32| {
        let v = (f64::from(long) * f64::from(rung.height) / f64::from(short)).round() as i32;
        (v & !1).max(2)
    };
    if width >= height {
        (scale(width, height), rung.height)
    } else {
        (rung.height, scale(height, width))
    }
}

/// HLS master playlist pointing at `<rung>/index.m3u8` for every rung.
pub fn master_playlist(rungs: &[(Rendition, (i32, i32))], has_audio: bool) -> String {
    let audio = if has_audio { AUDIO_KBPS } else { 0 };
    let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:3\n");
    for (rung, (w, h)) in rungs {
        let bandwidth = u64::from(rung.video_kbps + audio) * 1000;
        out.push_str(&format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={bandwidth},RESOLUTION={w}x{h}\n{}/index.m3u8\n",
            rung.name()
        ));
    }
    out
}

/// Where to grab the thumbnail: 1 s in, or halfway through a shorter clip.
pub fn thumbnail_at_secs(duration_ms: i64) -> f64 {
    (duration_ms as f64 / 2000.0).min(1.0)
}

/// Runs the system `ffmpeg` / `ffprobe`.
#[derive(Debug, Clone)]
pub struct FfmpegProcessor {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

impl FfmpegProcessor {
    pub fn new(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
        }
    }

    /// Whether `ffmpeg -version` runs, i.e. the worker can do anything at all.
    pub async fn is_available(&self) -> bool {
        Command::new(&self.ffmpeg)
            .arg("-version")
            .kill_on_drop(true)
            .output()
            .await
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    async fn probe(&self, source: &Path) -> Result<SourceInfo, AppError> {
        let out = run(
            &self.ffprobe,
            [
                OsStr::new("-v"),
                OsStr::new("error"),
                OsStr::new("-print_format"),
                OsStr::new("json"),
                OsStr::new("-show_format"),
                OsStr::new("-show_streams"),
                source.as_os_str(),
            ],
        )
        .await
        .map_err(|_| AppError::bad_request("could not read the video file"))?;
        parse_probe(&out).map_err(AppError::BadRequest)
    }

    async fn encode_rung(
        &self,
        source: &Path,
        dir: &Path,
        rung: Rendition,
        (w, h): (i32, i32),
        has_audio: bool,
    ) -> Result<(), AppError> {
        tokio::fs::create_dir_all(dir).await.map_err(io_error)?;
        let kbps = rung.video_kbps;
        let mut args: Vec<String> = vec![
            "-v".into(),
            "error".into(),
            "-y".into(),
            "-i".into(),
            source.to_string_lossy().into_owned(),
            "-map".into(),
            "0:v:0".into(),
            "-vf".into(),
            format!("scale={w}:{h}"),
            "-c:v".into(),
            "libx264".into(),
            "-preset".into(),
            "veryfast".into(),
            "-crf".into(),
            "23".into(),
            "-maxrate".into(),
            format!("{kbps}k"),
            "-bufsize".into(),
            format!("{}k", kbps * 2),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-force_key_frames".into(),
            format!("expr:gte(t,n_forced*{SEGMENT_SECS})"),
            "-sc_threshold".into(),
            "0".into(),
        ];
        if has_audio {
            args.extend(["-map", "0:a:0", "-c:a", "aac", "-ac", "2", "-b:a"].map(String::from));
            args.push(format!("{AUDIO_KBPS}k"));
        } else {
            args.push("-an".into());
        }
        args.extend(
            [
                "-f",
                "hls",
                "-hls_time",
                &SEGMENT_SECS.to_string(),
                "-hls_playlist_type",
                "vod",
                "-hls_segment_filename",
                &dir.join("seg_%03d.ts").to_string_lossy(),
                &dir.join("index.m3u8").to_string_lossy(),
            ]
            .map(String::from),
        );
        run(&self.ffmpeg, &args).await?;
        Ok(())
    }

    async fn thumbnail(
        &self,
        source: &Path,
        target: &Path,
        at_secs: f64,
        (w, h): (i32, i32),
    ) -> Result<(), AppError> {
        let args: Vec<String> = vec![
            "-v".into(),
            "error".into(),
            "-y".into(),
            "-ss".into(),
            format!("{at_secs:.3}"),
            "-i".into(),
            source.to_string_lossy().into_owned(),
            "-frames:v".into(),
            "1".into(),
            "-vf".into(),
            format!("scale={w}:{h}"),
            "-q:v".into(),
            "3".into(),
            target.to_string_lossy().into_owned(),
        ];
        run(&self.ffmpeg, &args).await?;
        if tokio::fs::metadata(target).await.is_err() {
            return Err(AppError::bad_request("could not extract a thumbnail"));
        }
        Ok(())
    }
}

#[async_trait]
impl VideoProcessor for FfmpegProcessor {
    async fn process(&self, source: &Path, out_dir: &Path) -> Result<ProcessedVideo, AppError> {
        let info = self.probe(source).await?;
        let renditions = ladder_for(info.short_edge());
        let sized: Vec<(Rendition, (i32, i32))> = renditions
            .iter()
            .map(|&r| (r, output_size(info.width, info.height, r)))
            .collect();

        let hls = out_dir.join("hls");
        for &(rung, size) in &sized {
            self.encode_rung(source, &hls.join(rung.name()), rung, size, info.has_audio)
                .await?;
        }

        let manifest = hls.join("master.m3u8");
        tokio::fs::write(&manifest, master_playlist(&sized, info.has_audio))
            .await
            .map_err(io_error)?;

        // Thumbnail at the largest rung's size (never above the source).
        let thumbnail = out_dir.join("thumbnail.jpg");
        let largest = sized.last().map(|(_, size)| *size).unwrap_or((2, 2));
        self.thumbnail(
            source,
            &thumbnail,
            thumbnail_at_secs(info.duration_ms),
            largest,
        )
        .await?;

        Ok(ProcessedVideo {
            duration_ms: info.duration_ms,
            width: info.width,
            height: info.height,
            renditions,
            thumbnail,
            manifest,
        })
    }
}

/// Run a binary to completion; `Err` carries the last line of its stderr.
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
        "transcoding failed: {}",
        last.trim()
    )))
}

fn io_error(e: std::io::Error) -> AppError {
    AppError::Unexpected(anyhow::anyhow!("transcode i/o error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(json: &str) -> Result<SourceInfo, String> {
        parse_probe(json.as_bytes())
    }

    #[test]
    fn parse_probe_reads_dimensions_duration_and_audio() {
        let info = probe(
            r#"{"streams":[
                {"codec_type":"video","width":1280,"height":720},
                {"codec_type":"audio"}],
               "format":{"duration":"3.021000"}}"#,
        )
        .unwrap();
        assert_eq!(
            info,
            SourceInfo {
                duration_ms: 3021,
                width: 1280,
                height: 720,
                has_audio: true
            }
        );
    }

    #[test]
    fn parse_probe_swaps_dimensions_for_rotated_phone_video() {
        let info = probe(
            r#"{"streams":[{"codec_type":"video","width":1920,"height":1080,
                "side_data_list":[{"side_data_type":"Display Matrix","rotation":-90}]}],
               "format":{"duration":"10"}}"#,
        )
        .unwrap();
        assert_eq!((info.width, info.height), (1080, 1920));
        assert!(!info.has_audio);
    }

    #[test]
    fn parse_probe_honours_legacy_rotate_tag() {
        let info = probe(
            r#"{"streams":[{"codec_type":"video","width":640,"height":360,
                "tags":{"rotate":"270"}}],"format":{"duration":"1"}}"#,
        )
        .unwrap();
        assert_eq!((info.width, info.height), (360, 640));
    }

    #[test]
    fn parse_probe_rejects_audio_only_source() {
        let err =
            probe(r#"{"streams":[{"codec_type":"audio"}],"format":{"duration":"2"}}"#).unwrap_err();
        assert_eq!(err, "the file has no video stream");
    }

    #[test]
    fn parse_probe_rejects_missing_duration() {
        let err = probe(r#"{"streams":[{"codec_type":"video","width":2,"height":2}],"format":{}}"#)
            .unwrap_err();
        assert_eq!(err, "could not read the video's duration");
    }

    #[test]
    fn parse_probe_rejects_garbage() {
        assert_eq!(
            probe("not json").unwrap_err(),
            "could not read the video file"
        );
    }

    #[test]
    fn short_edge_is_min_of_dimensions() {
        let info = SourceInfo {
            duration_ms: 1,
            width: 1080,
            height: 1920,
            has_audio: false,
        };
        assert_eq!(info.short_edge(), 1080);
    }

    #[test]
    fn output_size_keeps_aspect_with_even_dimensions() {
        let r = |h| Rendition {
            height: h,
            video_kbps: 1,
        };
        // Landscape: rung is the height.
        assert_eq!(output_size(1280, 720, r(360)), (640, 360));
        assert_eq!(output_size(426, 240, r(240)), (426, 240));
        // Portrait: rung is the width.
        assert_eq!(output_size(1080, 1920, r(720)), (720, 1280));
        // 4:3 at 360 -> 480x360; odd results round to even.
        assert_eq!(output_size(1440, 1080, r(360)), (480, 360));
        assert_eq!(output_size(1000, 562, r(360)), (640, 360));
    }

    #[test]
    fn master_playlist_lists_each_rung_with_bandwidth_and_resolution() {
        let rungs = [
            (
                Rendition {
                    height: 360,
                    video_kbps: 800,
                },
                (640, 360),
            ),
            (
                Rendition {
                    height: 720,
                    video_kbps: 2_800,
                },
                (1280, 720),
            ),
        ];
        let m3u8 = master_playlist(&rungs, true);
        assert_eq!(
            m3u8,
            "#EXTM3U\n#EXT-X-VERSION:3\n\
             #EXT-X-STREAM-INF:BANDWIDTH=928000,RESOLUTION=640x360\n360p/index.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=2928000,RESOLUTION=1280x720\n720p/index.m3u8\n"
        );
    }

    #[test]
    fn master_playlist_bandwidth_excludes_audio_when_silent() {
        let rungs = [(
            Rendition {
                height: 240,
                video_kbps: 800,
            },
            (426, 240),
        )];
        assert!(master_playlist(&rungs, false).contains("BANDWIDTH=800000,"));
    }

    #[test]
    fn thumbnail_is_taken_one_second_in_or_mid_clip_if_shorter() {
        assert_eq!(thumbnail_at_secs(10_000), 1.0);
        assert_eq!(thumbnail_at_secs(1_000), 0.5);
        assert_eq!(thumbnail_at_secs(0), 0.0);
    }
}
