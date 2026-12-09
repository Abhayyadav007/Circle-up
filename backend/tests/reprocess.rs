//! Integration tests for re-packaging existing videos (`reprocess`): a media
//! dir laid out like the old pipeline left it (MPEG-TS renditions) is rebuilt
//! in place with the current fMP4 packaging. Real ffmpeg, scratch dirs only.

use std::path::{Path, PathBuf};
use std::process::Command;

use circleup_backend::core::config::Config;
use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::reprocess::reprocess_media_dir;
use uuid::Uuid;

fn config() -> Config {
    let _ = dotenvy::dotenv();
    Config::from_env().expect("test env not configured")
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("circleup-reprocess-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ffmpeg_ok() -> bool {
    let ok = Command::new(config().ffmpeg_path)
        .arg("-version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !ok {
        eprintln!("SKIPPED: ffmpeg not available");
    }
    ok
}

fn processor() -> FfmpegProcessor {
    let c = config();
    FfmpegProcessor::new(&c.ffmpeg_path, &c.ffprobe_path)
}

fn ffmpeg(args: &[&str]) {
    let status = Command::new(config().ffmpeg_path)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()
        .unwrap();
    assert!(status.success(), "ffmpeg {args:?}");
}

/// What the old pipeline left behind for one video: TS renditions, a bare
/// master playlist and a thumbnail (the original upload is long gone).
fn legacy_video(media: &Path) -> (Uuid, PathBuf) {
    let id = Uuid::new_v4();
    let dir = media.join(format!("videos/{id}"));
    let rung = dir.join("hls/360p");
    std::fs::create_dir_all(&rung).unwrap();
    let src = dir.join("tmp_src.mp4");
    ffmpeg(&[
        "-f",
        "lavfi",
        "-i",
        "testsrc2=size=640x360:rate=24:duration=5",
        "-f",
        "lavfi",
        "-i",
        "sine=duration=5",
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-shortest",
        src.to_str().unwrap(),
    ]);
    ffmpeg(&[
        "-i",
        src.to_str().unwrap(),
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-c:a",
        "aac",
        "-f",
        "hls",
        "-hls_time",
        "4",
        "-hls_playlist_type",
        "vod",
        "-hls_segment_filename",
        rung.join("seg_%03d.ts").to_str().unwrap(),
        rung.join("index.m3u8").to_str().unwrap(),
    ]);
    std::fs::remove_file(&src).unwrap();
    std::fs::write(
        dir.join("hls/master.m3u8"),
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-STREAM-INF:BANDWIDTH=928000,RESOLUTION=640x360\n360p/index.m3u8\n",
    )
    .unwrap();
    std::fs::write(dir.join("thumbnail.jpg"), b"old").unwrap();
    (id, dir)
}

fn files_named(dir: &Path, ext: &str) -> usize {
    let mut n = 0;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().and_then(|x| x.to_str()) == Some(ext) {
                n += 1;
            }
        }
    }
    n
}

#[tokio::test]
async fn legacy_ts_video_is_repackaged_in_place_as_fmp4() {
    if !ffmpeg_ok() {
        return;
    }
    let media = Scratch::new();
    let (id, dir) = legacy_video(&media.0);

    let report = reprocess_media_dir(&processor(), &config().ffmpeg_path, &media.0)
        .await
        .unwrap();

    assert_eq!(report.done, vec![id], "{report:?}");
    assert!(report.failed.is_empty(), "{report:?}");
    let master = std::fs::read_to_string(dir.join("hls/master.m3u8")).unwrap();
    assert!(master.contains("#EXT-X-VERSION:7"), "{master}");
    assert!(
        master.contains("CODECS=\"avc1.64001e,mp4a.40.2\""),
        "{master}"
    );
    assert!(master.contains("FRAME-RATE=24.000"), "{master}");
    assert!(dir.join("hls/360p/init.mp4").exists());
    assert!(dir.join("hls/360p/seg_000.m4s").exists());
    assert_eq!(files_named(&dir, "ts"), 0, "old TS segments removed");
    let thumb = std::fs::read(dir.join("thumbnail.jpg")).unwrap();
    assert_eq!(&thumb[..2], &[0xFF, 0xD8], "thumbnail regenerated");
    assert!(!dir.join("hls.old").exists() && !dir.join("hls.new").exists());
}

#[tokio::test]
async fn reprocessing_twice_is_harmless() {
    if !ffmpeg_ok() {
        return;
    }
    let media = Scratch::new();
    let (id, dir) = legacy_video(&media.0);
    let p = processor();
    reprocess_media_dir(&p, &config().ffmpeg_path, &media.0)
        .await
        .unwrap();

    let again = reprocess_media_dir(&p, &config().ffmpeg_path, &media.0)
        .await
        .unwrap();

    assert_eq!(again.done, vec![id], "{again:?}");
    assert!(dir.join("hls/360p/seg_000.m4s").exists());
}

#[tokio::test]
async fn broken_video_is_reported_and_left_untouched() {
    if !ffmpeg_ok() {
        return;
    }
    let media = Scratch::new();
    let (good, _) = legacy_video(&media.0);
    let bad = Uuid::new_v4();
    let bad_dir = media.0.join(format!("videos/{bad}/hls/360p"));
    std::fs::create_dir_all(&bad_dir).unwrap();
    std::fs::write(
        bad_dir.join("index.m3u8"),
        "#EXTM3U\n#EXTINF:4,\nseg_000.ts\n#EXT-X-ENDLIST\n",
    )
    .unwrap();
    std::fs::write(bad_dir.join("seg_000.ts"), b"not video").unwrap();
    let master = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=640x360\n360p/index.m3u8\n";
    std::fs::write(
        media.0.join(format!("videos/{bad}/hls/master.m3u8")),
        master,
    )
    .unwrap();

    let report = reprocess_media_dir(&processor(), &config().ffmpeg_path, &media.0)
        .await
        .unwrap();

    assert_eq!(report.done, vec![good]);
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(report.failed[0].0, bad);
    assert_eq!(
        std::fs::read_to_string(media.0.join(format!("videos/{bad}/hls/master.m3u8"))).unwrap(),
        master,
        "a failed video keeps its old files"
    );
}

#[tokio::test]
async fn non_video_folders_are_ignored() {
    let media = Scratch::new();
    std::fs::create_dir_all(media.0.join("videos/not-a-uuid/hls")).unwrap();
    std::fs::write(
        media.0.join("videos/not-a-uuid/hls/master.m3u8"),
        "#EXTM3U\n",
    )
    .unwrap();
    std::fs::create_dir_all(media.0.join(format!("videos/{}", Uuid::new_v4()))).unwrap();
    std::fs::create_dir_all(media.0.join("posts/x")).unwrap();

    let report = reprocess_media_dir(&processor(), &config().ffmpeg_path, &media.0)
        .await
        .unwrap();

    assert!(
        report.done.is_empty() && report.failed.is_empty(),
        "{report:?}"
    );
}

#[tokio::test]
async fn missing_media_dir_is_an_error() {
    let missing = std::env::temp_dir().join(format!("circleup-missing-{}", Uuid::new_v4()));
    assert!(
        reprocess_media_dir(&processor(), &config().ffmpeg_path, &missing)
            .await
            .is_err()
    );
}
