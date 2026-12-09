//! Re-package existing transcoded videos with the current HLS pipeline
//! (fMP4, CODECS/FRAME-RATE in the master playlist, fixed GOP, ...).
//!
//! ```sh
//! cargo run --bin reprocess -- --media-dir ./uploads --yes
//! ```
//!
//! Works on local-disk media only (`<media-dir>/videos/<uuid>/hls/`); object
//! keys do not change, so the database is not touched. See
//! `features/video_pipeline/reprocess.rs` and `tools/reprocess_videos.sh`.

use std::path::Path;

use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::reprocess::reprocess_media_dir;

const USAGE: &str = "usage: reprocess --media-dir <dir> --yes [--ffmpeg <path>] [--ffprobe <path>]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    media_dir: String,
    ffmpeg: Option<String>,
    ffprobe: Option<String>,
}

/// Parse CLI args (without the program name). The media dir must be given
/// explicitly and `--yes` must confirm the in-place rewrite.
fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Options, String> {
    let (mut media_dir, mut ffmpeg, mut ffprobe, mut yes) = (None, None, None, false);
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .filter(|v| !v.starts_with("--") && !v.trim().is_empty())
                .ok_or_else(|| format!("{name} needs a value\n{USAGE}"))
        };
        match arg.as_str() {
            "--media-dir" => media_dir = Some(value("--media-dir")?),
            "--ffmpeg" => ffmpeg = Some(value("--ffmpeg")?),
            "--ffprobe" => ffprobe = Some(value("--ffprobe")?),
            "--yes" => yes = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other:?}\n{USAGE}")),
        }
    }
    let media_dir =
        media_dir.ok_or_else(|| format!("refusing to run without --media-dir\n{USAGE}"))?;
    if !yes {
        return Err(format!(
            "refusing to rewrite videos under {media_dir:?} without --yes\n{USAGE}"
        ));
    }
    Ok(Options {
        media_dir,
        ffmpeg,
        ffprobe,
    })
}

#[tokio::main]
async fn main() {
    let opts = match parse_args(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    // `.env` only supplies FFMPEG_PATH / FFPROBE_PATH defaults.
    let _ = dotenvy::dotenv();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let ffmpeg = opts
        .ffmpeg
        .or_else(|| env("FFMPEG_PATH"))
        .unwrap_or_else(|| "ffmpeg".into());
    let ffprobe = opts
        .ffprobe
        .or_else(|| env("FFPROBE_PATH"))
        .unwrap_or_else(|| "ffprobe".into());
    let processor = FfmpegProcessor::new(&ffmpeg, &ffprobe);
    if !processor.is_available().await {
        eprintln!("reprocess: ffmpeg not runnable at {ffmpeg:?} (use --ffmpeg or FFMPEG_PATH)");
        std::process::exit(1);
    }

    println!("reprocess: {}", opts.media_dir);
    match reprocess_media_dir(&processor, &ffmpeg, Path::new(&opts.media_dir)).await {
        Ok(report) => {
            for (id, err) in &report.failed {
                eprintln!("reprocess: failed {id}: {err}");
            }
            println!(
                "reprocess: {} re-packaged, {} failed",
                report.done.len(),
                report.failed.len()
            );
            if !report.failed.is_empty() {
                std::process::exit(1);
            }
        }
        Err(e) => {
            eprintln!("reprocess: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn requires_an_explicit_media_dir() {
        let err = parse_args(args(&["--yes"])).unwrap_err();
        assert!(err.contains("--media-dir"), "{err}");
    }

    #[test]
    fn requires_yes() {
        let err = parse_args(args(&["--media-dir", "/tmp/m"])).unwrap_err();
        assert!(err.contains("--yes"), "{err}");
    }

    #[test]
    fn accepts_media_dir_yes_and_ffmpeg_override() {
        let opts = parse_args(args(&[
            "--media-dir",
            "/tmp/m",
            "--yes",
            "--ffmpeg",
            "/bin/ff",
        ]))
        .unwrap();
        assert_eq!(
            opts,
            Options {
                media_dir: "/tmp/m".into(),
                ffmpeg: Some("/bin/ff".into()),
                ffprobe: None,
            }
        );
    }

    #[test]
    fn rejects_unknown_flags_and_missing_values() {
        assert!(parse_args(args(&["--media-dir", "/m", "--yes", "--nope"])).is_err());
        assert!(parse_args(args(&["--media-dir", "--yes"])).is_err());
        assert!(parse_args(args(&["--media-dir", " ", "--yes"])).is_err());
    }
}
