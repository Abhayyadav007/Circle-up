//! Tests of the shared mock-data module (`tests/common`): the catalogue is
//! deterministic and well-formed, the generated media are what they claim to
//! be (checked with ffprobe), and `MockWorld` builds a consistent world.
//!
//! Run with: `cargo test --test e2e_mock_data`

mod common;

use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use common::catalog::{self, Rng, Role, PERSONAS};
use common::harness::E2e;
use common::media::{corrupt_bytes, Asset};
use common::world::MockWorld;

// ------------------------------------------------------- catalogue (unit) --

#[test]
fn personas_are_unique_valid_usernames_with_both_roles() {
    let names: HashSet<_> = PERSONAS.iter().map(|p| p.username).collect();
    assert_eq!(names.len(), PERSONAS.len(), "usernames are unique");
    for p in PERSONAS {
        assert!((3..=30).contains(&p.username.len()), "{}", p.username);
        assert!(p.username.starts_with("mock_"), "{}", p.username);
        assert_eq!(p.username, p.username.to_lowercase());
    }
    assert!(catalog::creators().count() >= 2);
    assert!(catalog::viewers().count() >= 2);
    assert!(PERSONAS.iter().any(|p| p.role == Role::Creator));
}

#[test]
fn mock_emails_use_the_removable_domain_only() {
    let email = catalog::mock_email("mock_ava");
    assert_eq!(email, "mock_ava@mock.circleup.test");
    assert!(catalog::is_mock_email(&email));
    assert!(!catalog::is_mock_email("someone@circleup.test"));
    assert!(!catalog::is_mock_email("x@mock.circleup.test.evil.com"));
    assert!(!catalog::is_mock_email("@mock.circleup.test"));
    assert_eq!(catalog::mock_email_like(), "%@mock.circleup.test");
}

#[test]
fn titles_fit_the_api_limits() {
    for t in catalog::REEL_TITLES.iter().chain(&catalog::VIDEO_TITLES) {
        assert!(!t.trim().is_empty() && t.chars().count() <= 100, "{t}");
    }
    for c in catalog::COMMENTS.iter().chain(&catalog::REPLIES) {
        assert!(!c.trim().is_empty() && c.chars().count() <= 1000, "{c}");
    }
    for t in catalog::LIVE_TITLES {
        assert!(
            circleup_backend::features::live::rules::validate_title(t).is_ok(),
            "{t}"
        );
    }
    for c in catalog::LIVE_CHAT {
        assert!(
            circleup_backend::features::live::rules::validate_chat(c).is_ok(),
            "{c}"
        );
    }
}

#[test]
fn rng_is_deterministic_and_in_range() {
    let a: Vec<u32> = {
        let mut r = Rng::new(7);
        (0..50).map(|_| r.range(3, 9)).collect()
    };
    let b: Vec<u32> = {
        let mut r = Rng::new(7);
        (0..50).map(|_| r.range(3, 9)).collect()
    };
    assert_eq!(a, b);
    assert!(a.iter().all(|v| (3..=9).contains(v)));
    assert!(a.iter().collect::<HashSet<_>>().len() > 1, "not constant");
    assert_ne!(Rng::new(1).next_u64(), Rng::new(2).next_u64());
}

#[test]
fn view_schedule_covers_every_day_and_stays_in_bounds() {
    let plan = catalog::view_schedule(42, 28, 4_000);
    let days: HashSet<u32> = plan.iter().map(|v| v.days_ago).collect();
    assert_eq!(days, (0..28).collect(), "at least one view every day");
    for v in &plan {
        assert!(v.minute_of_day < 24 * 60);
        assert!((1_000..=4_000).contains(&v.watched_ms), "{v:?}");
    }
    assert_eq!(plan, catalog::view_schedule(42, 28, 4_000), "deterministic");
    assert_ne!(plan, catalog::view_schedule(43, 28, 4_000));
    // Recent days are at least as busy as the oldest on average.
    let count = |d: std::ops::Range<u32>| plan.iter().filter(|v| d.contains(&v.days_ago)).count();
    assert!(count(0..7) >= count(21..28));
}

#[test]
fn zero_day_schedule_is_empty() {
    assert!(catalog::view_schedule(1, 0, 1_000).is_empty());
}

#[test]
fn corrupt_bytes_look_like_mp4_but_are_not() {
    let bytes = corrupt_bytes();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert!(bytes.len() >= 64 * 1024);
    assert_eq!(bytes, corrupt_bytes(), "deterministic");
}

// ------------------------------------------------- generated media (real) --

fn probe(ffmpeg: &Path, file: &Path, entries: &str, stream: &str) -> String {
    let ffprobe = ffmpeg.with_file_name("ffprobe");
    let ffprobe = if ffprobe.exists() {
        ffprobe
    } else {
        "ffprobe".into()
    };
    let out = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", stream])
        .args(["-show_entries", entries, "-of", "csv=p=0"])
        .arg(file)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn generated_clips_have_the_promised_shape() {
    let media = require_ffmpeg!();
    for asset in [
        Asset::Reel { variant: 0 },
        Asset::LongVideo { variant: 0 },
        Asset::Tiny,
        Asset::PostImage { variant: 3 },
    ] {
        let path = media.path(asset).unwrap();
        let (w, h) = asset.dimensions().unwrap();
        assert_eq!(
            probe(media.ffmpeg(), &path, "stream=width,height", "v:0"),
            format!("{w},{h}"),
            "{asset:?}"
        );
    }
    // Reels and long videos carry audio; the tiny clip has none.
    let reel = media.path(Asset::Reel { variant: 0 }).unwrap();
    assert_eq!(
        probe(media.ffmpeg(), &reel, "stream=codec_type", "a:0"),
        "audio"
    );
    let tiny = media.path(Asset::Tiny).unwrap();
    assert_eq!(probe(media.ffmpeg(), &tiny, "stream=codec_type", "a:0"), "");
    // Duration is the nominal one (within a frame or two).
    let secs: f64 = probe(media.ffmpeg(), &reel, "format=duration", "v:0")
        .parse()
        .unwrap();
    assert!((secs - 3.0).abs() < 0.2, "reel lasts {secs}s");
}

#[test]
fn audio_only_clip_has_no_video_stream() {
    let media = require_ffmpeg!();
    let path = media.path(Asset::AudioOnly).unwrap();
    assert_eq!(probe(media.ffmpeg(), &path, "stream=codec_type", "v"), "");
    assert_eq!(
        probe(media.ffmpeg(), &path, "stream=codec_type", "a:0"),
        "audio"
    );
}

#[test]
fn variants_produce_different_files_and_cache_is_reused() {
    let media = require_ffmpeg!();
    let a = media.bytes(Asset::Reel { variant: 4 }).unwrap();
    let b = media.bytes(Asset::Reel { variant: 5 }).unwrap();
    assert_ne!(a, b);
    let p1 = media.path(Asset::Reel { variant: 4 }).unwrap();
    let modified = std::fs::metadata(&p1).unwrap().modified().unwrap();
    let p2 = media.path(Asset::Reel { variant: 4 }).unwrap();
    assert_eq!(p1, p2);
    assert_eq!(
        modified,
        std::fs::metadata(&p2).unwrap().modified().unwrap()
    );
    assert!(media.bytes(Asset::ZeroByte).unwrap().is_empty());
}

// ------------------------------------------------------------- MockWorld --

#[tokio::test]
async fn mock_world_is_consistent() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;

    // Every mock user has a removable mock email.
    let emails: Vec<String> = sqlx::query_scalar("SELECT email::text FROM users")
        .fetch_all(&e.pool)
        .await
        .unwrap();
    assert_eq!(emails.len(), 5);
    assert!(
        emails.iter().all(|m| catalog::is_mock_email(m)),
        "{emails:?}"
    );

    // Every video is ready, with a manifest and a thumbnail.
    let rows: Vec<(String, bool, bool)> = sqlx::query_as(
        "SELECT status, hls_manifest_key IS NOT NULL, thumbnail_key IS NOT NULL FROM videos",
    )
    .fetch_all(&e.pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 6 - 1, "five videos (the sixth item is a post)");
    assert!(
        rows.iter().all(|r| r == &("ready".into(), true, true)),
        "{rows:?}"
    );

    // Views are spread across the 28 days plus the 40-day-old ones.
    let days: i64 = sqlx::query_scalar(
        "SELECT count(DISTINCT (created_at AT TIME ZONE 'UTC')::date) FROM video_views",
    )
    .fetch_one(&e.pool)
    .await
    .unwrap();
    assert_eq!(days, 29, "28 recent days + the 40-days-ago day");
    let total: i64 = sqlx::query_scalar("SELECT count(*) FROM video_views")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(
        total,
        w.video_views_within(90) + w.reel_views_within(90),
        "recorded views match the plan"
    );
    assert_eq!(w.reply_to_reply["parent_id"], w.thread.to_string());

    e.finish().await;
}
