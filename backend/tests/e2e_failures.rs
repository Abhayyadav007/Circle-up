//! End-to-end failure paths and pipeline edge cases from the plan's Review
//! Focus: bad uploads end `failed` with a reason (never stuck `processing`),
//! small sources are never upscaled, a dead worker's job is reclaimed without
//! duplicate renditions, deletes clean storage, limits hold server-side, and
//! the HLS files are served with playable content types.
//!
//! Run with: `cargo test --test e2e_failures`

mod common;

use axum::http::{header, Method, StatusCode};
use circleup_backend::features::video_pipeline::worker::{JobOutcome, MAX_ATTEMPTS};
use common::harness::{E2e, Session};
use common::media::Asset;
use uuid::Uuid;

async fn assert_bad_upload_fails(asset: Asset) {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e.upload(&ava, "video", "Broken upload", asset, None).await;

    let outcomes = e.drain_jobs().await;
    assert_eq!(
        outcomes.len() as i32,
        MAX_ATTEMPTS,
        "{asset:?}: {outcomes:?}"
    );
    assert!(
        matches!(outcomes.last(), Some(JobOutcome::Failed { video_id, .. }) if *video_id == id),
        "{asset:?}: {outcomes:?}"
    );
    let (state, attempts, last_error) = e.job_row(id).await;
    assert_eq!((state.as_str(), attempts), ("failed", MAX_ATTEMPTS));
    let reason = last_error.expect("a reason is recorded");
    assert!(!reason.trim().is_empty());

    // The watch page still loads: failed, no playable URL.
    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), ava.auth()).await;
    assert_eq!(dto["status"], "failed");
    assert!(dto["hls_url"].is_null() && dto["thumbnail_url"].is_null());
    // Others cannot see it, it is never listed, and Studio shows why.
    let (s, _) = e.get(&format!("/api/v1/videos/{id}"), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        e.get_ok("/api/v1/videos", None).await["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let content = e.get_ok("/api/v1/studio/content", ava.auth()).await;
    assert_eq!(content["items"][0]["failure_reason"], reason.as_str());
    // Views on a failed video are refused rather than crashing.
    let (s, _) = e
        .post(
            &format!("/api/v1/videos/{id}/views"),
            ava.auth(),
            serde_json::json!({"watched_ms": 1}),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn corrupt_upload_fails_with_reason() {
    assert_bad_upload_fails(Asset::Corrupt).await;
}

#[tokio::test]
async fn audio_only_upload_fails_with_reason() {
    assert_bad_upload_fails(Asset::AudioOnly).await;
}

#[tokio::test]
async fn zero_byte_upload_fails_with_reason() {
    assert_bad_upload_fails(Asset::ZeroByte).await;
}

#[tokio::test]
async fn source_below_360p_gets_one_rung_at_source_size() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e.upload(&ava, "video", "Tiny", Asset::Tiny, None).await;
    assert_eq!(
        e.drain_jobs().await,
        vec![JobOutcome::Ready { video_id: id }]
    );
    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), None).await;
    assert_eq!(
        (dto["width"].as_i64(), dto["height"].as_i64()),
        (Some(256), Some(144))
    );
    let master = e.fetch_media(dto["hls_url"].as_str().unwrap()).await;
    let text = String::from_utf8(master.body).unwrap();
    let streams: Vec<&str> = text
        .lines()
        .filter(|l| l.starts_with("#EXT-X-STREAM-INF"))
        .collect();
    assert_eq!(streams.len(), 1, "{text}");
    assert!(
        streams[0].contains("RESOLUTION=256x144"),
        "never upscaled: {text}"
    );
    e.finish().await;
}

/// Keys under the video's output prefix.
fn outputs(e: &E2e, id: Uuid) -> Vec<String> {
    e.stored_keys()
        .into_iter()
        .filter(|k| k.starts_with(&format!("videos/{id}/")))
        .collect()
}

#[tokio::test]
async fn dead_workers_job_is_reclaimed_without_duplicate_renditions() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;

    // Reference: a clean run of the same clip.
    let clean = e
        .upload(
            &ava,
            "video",
            "Clean",
            Asset::LongVideo { variant: 1 },
            None,
        )
        .await;
    e.drain_jobs().await;
    let clean_files: Vec<String> = outputs(&e, clean)
        .into_iter()
        .map(|k| k.replacen(&clean.to_string(), "ID", 1))
        .collect();

    // A worker "died" holding the job: running, lock 11 minutes old.
    let id = e
        .upload(
            &ava,
            "video",
            "Crashed",
            Asset::LongVideo { variant: 1 },
            None,
        )
        .await;
    sqlx::query(
        "UPDATE video_jobs SET state = 'running', attempts = 1,
                locked_at = now() - interval '11 minutes' WHERE video_id = $1",
    )
    .bind(id)
    .execute(&e.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE videos SET status = 'processing' WHERE id = $1")
        .bind(id)
        .execute(&e.pool)
        .await
        .unwrap();

    assert_eq!(
        e.drain_jobs().await,
        vec![JobOutcome::Ready { video_id: id }]
    );
    assert_eq!(e.job_row(id).await.1, 2, "reclaimed as attempt 2");
    // Run it once more (e.g. a second worker) — nothing left to do.
    assert!(e.drain_jobs().await.is_empty());
    let files: Vec<String> = outputs(&e, id)
        .into_iter()
        .map(|k| k.replacen(&id.to_string(), "ID", 1))
        .collect();
    assert_eq!(files, clean_files, "same set of renditions, no duplicates");
    e.finish().await;
}

#[tokio::test]
async fn deleting_a_ready_video_removes_all_its_files() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e
        .upload(
            &ava,
            "video",
            "Delete me",
            Asset::LongVideo { variant: 2 },
            None,
        )
        .await;
    e.drain_jobs().await;
    assert!(
        outputs(&e, id).len() > 3,
        "manifest, playlists, segments, thumbnail"
    );

    let (s, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/videos/{id}"),
            ava.auth(),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = e.get(&format!("/api/v1/videos/{id}"), ava.auth()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    assert_eq!(
        outputs(&e, id),
        Vec::<String>::new(),
        "no orphaned HLS files"
    );
    e.finish().await;
}

#[tokio::test]
async fn hls_files_are_served_with_playable_content_types() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e
        .upload(&ava, "reel", "Types", Asset::Reel { variant: 0 }, None)
        .await;
    e.drain_jobs().await;
    let keys = outputs(&e, id);
    let ct = |key: &str| {
        let key = key.to_string();
        let e = &e;
        async move {
            let res = e
                .raw(
                    Method::GET,
                    &format!("/media/{key}"),
                    None,
                    None,
                    Vec::new(),
                )
                .await;
            assert_eq!(res.status, StatusCode::OK);
            res.headers[header::CONTENT_TYPE]
                .to_str()
                .unwrap()
                .to_string()
        }
    };
    let m3u8 = keys.iter().find(|k| k.ends_with(".m3u8")).unwrap();
    let segment = keys.iter().find(|k| k.ends_with(".m4s")).unwrap();
    let init = keys.iter().find(|k| k.ends_with("init.mp4")).unwrap();
    let jpg = keys.iter().find(|k| k.ends_with(".jpg")).unwrap();
    assert_eq!(ct(m3u8).await, "application/vnd.apple.mpegurl");
    assert_eq!(ct(segment).await, "video/iso.segment");
    assert_eq!(ct(init).await, "video/mp4");
    assert_eq!(ct(jpg).await, "image/jpeg");
    e.finish().await;
}

async fn upload_reel_without_client_duration(e: &E2e, ava: &Session) -> Uuid {
    let bytes = e.media.bytes(Asset::Reel { variant: 0 }).unwrap();
    // Clients may omit duration_ms; only the server can then enforce it.
    let upload = e
        .begin_upload(
            ava,
            serde_json::json!({ "kind": "reel", "title": "Too long", "size_bytes": bytes.len() }),
        )
        .await;
    let id = upload["video_id"].as_str().unwrap().parse().unwrap();
    e.put_upload(&upload, bytes).await;
    assert_eq!(e.finalize(ava, id).await.0, StatusCode::OK);
    id
}

#[tokio::test]
async fn reel_over_the_limit_is_rejected_by_the_transcoder() {
    let media = require_ffmpeg!();
    // A 2-second reel limit makes the 3-second mock reel "too long".
    let mut e = E2e::with_config(media, |c| c.video.reel_max_secs = 2).await;
    let ava = e.signup(&E2e::username("ava")).await;

    // With the client's duration: rejected before any bytes move.
    let (s, body) = e
        .post(
            "/api/v1/videos/uploads",
            ava.auth(),
            serde_json::json!({ "kind": "reel", "title": "x", "size_bytes": 10, "duration_ms": 3000 }),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(
        body.to_string().contains("Reels can be up to 2 seconds."),
        "{body}"
    );

    // Without it: the app's own worker must fail it after probing.
    let id = upload_reel_without_client_duration(&e, &ava).await;
    e.spawn_worker();
    let dto = e
        .wait_for_status(
            &ava,
            id,
            &["ready", "failed"],
            std::time::Duration::from_secs(60),
        )
        .await;
    assert_eq!(
        dto["status"], "failed",
        "an over-long reel must not publish: {dto}"
    );
    let reason = e.job_row(id).await.2.unwrap();
    assert!(reason.contains("Reels can be up to 2 seconds."), "{reason}");
    e.finish().await;
}
