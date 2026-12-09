//! End-to-end: the creator journey through the real router, real Postgres,
//! local storage and the real ffmpeg worker (the app's own background
//! `worker::spawn`, as `main` runs it).
//!
//! signup/login -> upload reel + long video -> finalize -> worker transcodes
//! to HLS -> playable media -> reels/videos/home/search/profile listings ->
//! like, comment, reply (flattened) -> views recorded and deduped -> Studio.
//!
//! Run with: `cargo test --test e2e_upload_flow`

mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use circleup_backend::features::video_pipeline::worker::JobOutcome;
use common::catalog;
use common::harness::E2e;
use common::media::Asset;
use serde_json::{json, Value};
use uuid::Uuid;

const READY_TIMEOUT: Duration = Duration::from_secs(90);

fn ids(items: &Value) -> Vec<Uuid> {
    items
        .as_array()
        .unwrap_or_else(|| panic!("not an array: {items}"))
        .iter()
        .map(|i| i["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

fn page_ids(page: &Value) -> Vec<Uuid> {
    ids(&page["items"])
}

/// Variant playlists listed in a master playlist (relative URIs).
fn variants(master: &str) -> Vec<String> {
    master
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(str::to_string)
        .collect()
}

/// Resolve `rel` against the URL of the playlist that referenced it.
fn sibling_url(base: &str, rel: &str) -> String {
    let dir = base.rsplit_once('/').unwrap().0;
    format!("{dir}/{rel}")
}

#[tokio::test]
async fn full_creator_journey_through_the_running_worker() {
    let media = require_ffmpeg!();
    let mut e = E2e::new(media).await;
    e.spawn_worker();

    // --- accounts -------------------------------------------------------
    let ava = e.signup(&E2e::username("ava")).await;
    let fan = e.signup(&E2e::username("fan")).await;
    let (status, tokens) = e
        .post(
            "/api/v1/auth/login",
            None,
            json!({ "email": ava.email, "password": catalog::MOCK_PASSWORD }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "login: {tokens}");
    assert!(tokens["access_token"].as_str().is_some());
    let (status, _) = e
        .post(
            "/api/v1/auth/login",
            None,
            json!({ "email": ava.email, "password": "wrong-password" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // --- upload -> worker -> ready -------------------------------------
    let reel = e
        .upload(
            &ava,
            "reel",
            "Golden hour",
            Asset::Reel { variant: 0 },
            None,
        )
        .await;
    let video = e
        .upload(
            &ava,
            "video",
            "Film day in the old town",
            Asset::LongVideo { variant: 0 },
            None,
        )
        .await;
    let reel_dto = e
        .wait_for_status(&ava, reel, &["ready", "failed"], READY_TIMEOUT)
        .await;
    let video_dto = e
        .wait_for_status(&ava, video, &["ready", "failed"], READY_TIMEOUT)
        .await;
    assert_eq!(reel_dto["status"], "ready", "{reel_dto}");
    assert_eq!(video_dto["status"], "ready", "{video_dto}");
    assert_eq!(reel_dto["kind"], "reel");
    assert_eq!(video_dto["kind"], "video");
    assert_eq!(
        (reel_dto["width"].as_i64(), reel_dto["height"].as_i64()),
        (Some(360), Some(640))
    );
    assert_eq!(
        (video_dto["width"].as_i64(), video_dto["height"].as_i64()),
        (Some(1280), Some(720))
    );
    let ms = video_dto["duration_ms"].as_i64().unwrap();
    assert!((3_800..=4_200).contains(&ms), "duration {ms}");
    assert!(video_dto["published_at"].is_string());

    // --- media is playable through /media -------------------------------
    let master_url = video_dto["hls_url"].as_str().unwrap().to_string();
    let master = e.fetch_media(&master_url).await;
    assert_eq!(master.status, StatusCode::OK);
    let master_text = String::from_utf8(master.body).unwrap();
    assert!(master_text.starts_with("#EXTM3U"), "{master_text}");
    let rungs = variants(&master_text);
    assert_eq!(
        rungs.len(),
        2,
        "720p source -> 360p + 720p, never 1080p: {master_text}"
    );
    assert!(!master_text.contains("1080"), "{master_text}");
    for rung in &rungs {
        let playlist_url = sibling_url(&master_url, rung);
        let playlist = e.fetch_media(&playlist_url).await;
        assert_eq!(playlist.status, StatusCode::OK, "{playlist_url}");
        let text = String::from_utf8(playlist.body).unwrap();
        let segment = variants(&text).into_iter().next().expect("a segment");
        let seg = e.fetch_media(&sibling_url(&playlist_url, &segment)).await;
        assert_eq!(seg.status, StatusCode::OK);
        assert_eq!(&seg.body[4..8], b"styp", "fMP4 media segment: {segment}");
        assert!(text.contains("#EXT-X-MAP:URI=\"init.mp4\""), "{text}");
        let init = e.fetch_media(&sibling_url(&playlist_url, "init.mp4")).await;
        assert_eq!(init.status, StatusCode::OK);
        assert_eq!(&init.body[4..8], b"ftyp", "fMP4 init segment");
    }
    let reel_master = e.fetch_media(reel_dto["hls_url"].as_str().unwrap()).await;
    let reel_rungs = variants(&String::from_utf8(reel_master.body).unwrap());
    assert_eq!(reel_rungs.len(), 1, "360-wide reel -> one 360p rung");
    let thumb = e
        .fetch_media(video_dto["thumbnail_url"].as_str().unwrap())
        .await;
    assert_eq!(thumb.status, StatusCode::OK);
    assert_eq!(&thumb.body[..3], &[0xFF, 0xD8, 0xFF], "JPEG thumbnail");

    // The original upload is deleted after a successful transcode.
    let keys = e.stored_keys();
    assert!(!keys.iter().any(|k| k.ends_with("source.mp4")), "{keys:?}");
    // Nothing waits in the queue any more.
    assert_eq!(e.job_row(video).await.0, "done");

    // --- listings ------------------------------------------------------
    let reels = e.get_ok("/api/v1/reels", fan.auth()).await;
    assert_eq!(page_ids(&reels), vec![reel], "reels feed has only the reel");
    let videos = e.get_ok("/api/v1/videos", fan.auth()).await;
    assert_eq!(
        page_ids(&videos),
        vec![video],
        "videos feed has only the long video"
    );
    let found = e.get_ok("/api/v1/videos?q=old%20town", None).await;
    assert_eq!(page_ids(&found), vec![video]);
    let searched = e.get_ok("/api/v1/search/videos?q=golden", None).await;
    assert_eq!(ids(&searched), vec![reel]);
    let channel = e
        .get_ok(&format!("/api/v1/profiles/{}/videos", ava.username), None)
        .await;
    assert_eq!(page_ids(&channel).len(), 2);

    // Home feed: signed-out sees both; the fan sees them once following.
    let home = e.get_ok("/api/v1/feed", None).await;
    let home_ids = page_ids(&home);
    assert!(
        home_ids.contains(&reel) && home_ids.contains(&video),
        "{home}"
    );
    let (status, _) = e
        .call(
            Method::PUT,
            &format!("/api/v1/profiles/{}/follow", ava.username),
            fan.auth(),
            None,
        )
        .await;
    assert!(status.is_success());
    let home = e.get_ok("/api/v1/feed", fan.auth()).await;
    let kinds: Vec<&str> = home["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, vec!["video", "reel"], "newest first: {home}");

    // --- engagement ----------------------------------------------------
    assert!(e.like_video(&fan, video).await.is_success());
    assert!(e.like_video(&fan, video).await.is_success(), "idempotent");
    let thread = e
        .comment_video(&fan, video, "How long did this take?")
        .await;
    let ava_reply = e.reply(&ava, thread, "Two hours").await;
    assert_eq!(ava_reply["parent_id"], thread.to_string());
    let nested = e
        .reply(
            &fan,
            ava_reply["id"].as_str().unwrap().parse().unwrap(),
            "Wow",
        )
        .await;
    assert_eq!(
        nested["parent_id"],
        thread.to_string(),
        "reply to a reply is flattened"
    );

    let comments = e
        .get_ok(&format!("/api/v1/videos/{video}/comments"), fan.auth())
        .await;
    let top = comments["items"].as_array().unwrap();
    assert_eq!(top.len(), 1, "only top-level comments listed: {comments}");
    assert_eq!(top[0]["reply_count"], 2);
    let replies = e
        .get_ok(&format!("/api/v1/comments/{thread}/replies"), fan.auth())
        .await;
    assert_eq!(replies["items"].as_array().unwrap().len(), 2, "{replies}");

    // --- views ---------------------------------------------------------
    assert!(e.view(Some(&fan), video, 1_000).await, "first view counts");
    assert!(
        !e.view(Some(&fan), video, 3_500).await,
        "deduped in the window"
    );
    assert!(e.view(None, video, 800).await, "anonymous view counts");
    let watched = e
        .get_ok(&format!("/api/v1/videos/{video}"), fan.auth())
        .await;
    assert_eq!(watched["view_count"], 2);
    assert_eq!(watched["like_count"], 1);
    assert_eq!(watched["comment_count"], 3);
    assert_eq!(watched["viewer_has_liked"], true);

    // --- studio --------------------------------------------------------
    let dash = e.get_ok("/api/v1/studio/dashboard", ava.auth()).await;
    assert_eq!(dash["subscribers"], 1, "{dash}");
    assert_eq!(dash["totals"]["views"], 2);
    assert_eq!(dash["totals"]["watch_time_ms"], 3_500 + 800);
    assert_eq!(dash["totals"]["videos"], 2);
    assert_eq!(dash["last_28_days"]["subscribers_gained"], 1);

    let content = e.get_ok("/api/v1/studio/content", ava.auth()).await;
    let items = content["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{content}");
    let row = items.iter().find(|i| i["id"] == video.to_string()).unwrap();
    assert_eq!(row["status"], "ready");
    assert_eq!(row["view_count"], 2);
    assert_eq!(row["like_count"], 1);
    assert_eq!(row["comment_count"], 3);
    assert!(row["failure_reason"].is_null());

    let analytics = e
        .get_ok("/api/v1/studio/analytics?range=7d", ava.auth())
        .await;
    assert_eq!(analytics["totals"]["views"], 2);
    assert_eq!(analytics["series"].as_array().unwrap().len(), 7);
    assert_eq!(analytics["top_content"][0]["id"], video.to_string());

    let studio_comments = e.get_ok("/api/v1/studio/comments", ava.auth()).await;
    let bodies: Vec<&str> = studio_comments["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["body"].as_str().unwrap())
        .collect();
    assert!(
        bodies.contains(&"How long did this take?"),
        "{studio_comments}"
    );
    assert!(bodies.contains(&"Wow"));

    // Settings: a new default visibility applies to the next upload.
    let (status, settings) = e
        .call(
            Method::PATCH,
            "/api/v1/studio/settings",
            ava.auth(),
            Some(json!({ "default_visibility": "unlisted", "bio": "Films" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{settings}");
    assert_eq!(settings["default_visibility"], "unlisted");
    let third = e
        .upload(
            &ava,
            "reel",
            "Defaults apply",
            Asset::Reel { variant: 3 },
            None,
        )
        .await;
    let third = e
        .wait_for_status(&ava, third, &["ready", "failed"], READY_TIMEOUT)
        .await;
    assert_eq!(third["visibility"], "unlisted");
    let reels = e.get_ok("/api/v1/reels", None).await;
    assert_eq!(
        page_ids(&reels),
        vec![reel],
        "unlisted default stays out of feeds"
    );

    e.finish().await;
}

#[tokio::test]
async fn finalize_twice_transcodes_once() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e
        .upload(&ava, "reel", "Twice", Asset::Reel { variant: 0 }, None)
        .await;
    let (status, _) = e.finalize(&ava, id).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "second finalize is a no-op, not an error"
    );
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM video_jobs")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(jobs, 1);
    assert_eq!(
        e.drain_jobs().await,
        vec![JobOutcome::Ready { video_id: id }]
    );

    // Finalizing a ready video does not rewind or requeue it.
    let (status, dto) = e.finalize(&ava, id).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(dto["status"], "ready");
    assert!(e.drain_jobs().await.is_empty());
    e.finish().await;
}

#[tokio::test]
async fn finalize_without_an_upload_fails_with_a_reason_not_stuck() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let upload = e
        .begin_upload(
            &ava,
            json!({ "kind": "video", "title": "Never sent", "size_bytes": 1000 }),
        )
        .await;
    let id: Uuid = upload["video_id"].as_str().unwrap().parse().unwrap();
    let (status, _) = e.finalize(&ava, id).await;
    assert_eq!(status, StatusCode::OK);

    let outcomes = e.drain_jobs().await;
    assert!(
        matches!(outcomes.last(), Some(JobOutcome::Failed { .. })),
        "{outcomes:?}"
    );
    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), ava.auth()).await;
    assert_eq!(dto["status"], "failed");
    assert!(dto["hls_url"].is_null());
    let content = e.get_ok("/api/v1/studio/content", ava.auth()).await;
    let reason = content["items"][0]["failure_reason"].as_str().unwrap();
    assert!(reason.contains("not found"), "{reason}");
    e.finish().await;
}

#[tokio::test]
async fn deleting_a_comment_thread_removes_its_replies() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let fan = e.signup(&E2e::username("fan")).await;
    let id = e
        .upload(&ava, "reel", "Thread", Asset::Reel { variant: 0 }, None)
        .await;
    e.drain_jobs().await;
    let thread = e.comment_video(&fan, id, "Parent").await;
    e.reply(&ava, thread, "Child one").await;
    e.reply(&fan, thread, "Child two").await;
    assert_eq!(
        e.get_ok(&format!("/api/v1/videos/{id}"), None).await["comment_count"],
        3
    );
    // The video owner may delete a stranger's comment on their video.
    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/comments/{thread}"),
            ava.auth(),
            None,
        )
        .await;
    assert!(status.is_success(), "{status}");
    assert_eq!(
        e.get_ok(&format!("/api/v1/videos/{id}"), None).await["comment_count"],
        0
    );
    let (status, _) = e
        .get(&format!("/api/v1/comments/{thread}/replies"), fan.auth())
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}
