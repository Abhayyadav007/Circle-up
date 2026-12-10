//! Live streaming slice: lifecycle, chunk ingest, playlist, end → VOD, chat,
//! moderation and viewer heartbeats, through the real router and Postgres.
//! Ingest over HTTP uses real ffmpeg; window/concurrency edge cases drive the
//! service with a fake converter.
//!
//! Run with: `cargo test --test live`

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::{header, Method, StatusCode};
use circleup_backend::core::error::AppError;
use circleup_backend::features::live::converter::LiveConverter;
use circleup_backend::features::live::service;
use common::harness::{E2e, Session};
use common::media::{Asset, MockMedia};
use serde_json::{json, Value};
use uuid::Uuid;

/// Converter that needs no ffmpeg: the "segment" is the chunk prefixed with
/// `TS`, and the chunk's leading ASCII number is its duration in ms.
struct FakeConverter;

#[async_trait]
impl LiveConverter for FakeConverter {
    async fn to_segment(&self, chunk: &Path, out: &Path) -> Result<i32, AppError> {
        let bytes = std::fs::read(chunk).unwrap();
        let ms = String::from_utf8_lossy(&bytes)
            .split(':')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(4000);
        let mut seg = b"TS".to_vec();
        seg.extend_from_slice(&bytes);
        std::fs::write(out, seg).unwrap();
        Ok(ms)
    }

    async fn concat(&self, segments: &[PathBuf], out: &Path) -> Result<(), AppError> {
        let mut all = Vec::new();
        for s in segments {
            all.extend(std::fs::read(s).unwrap());
        }
        std::fs::write(out, all).unwrap();
        Ok(())
    }
}

fn media() -> MockMedia {
    MockMedia::locate().unwrap_or_else(|| MockMedia::new("ffmpeg", MockMedia::default_dir()))
}

async fn setup() -> E2e {
    E2e::new(media()).await
}

async fn user(e: &E2e, prefix: &str) -> Session {
    e.signup(&E2e::username(prefix)).await
}

async fn go_live(e: &E2e, who: &Session, title: &str) -> Value {
    let (status, body) = e
        .post(
            "/api/v1/live/streams",
            who.auth(),
            json!({ "title": title }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "go live: {body}");
    body
}

fn id_of(v: &Value) -> Uuid {
    v["id"].as_str().unwrap().parse().unwrap()
}

async fn put_segment(
    e: &E2e,
    who: &Session,
    stream: Uuid,
    seq: i64,
    bytes: Vec<u8>,
) -> (StatusCode, Value) {
    let res = e
        .raw(
            Method::PUT,
            &format!("/api/v1/live/streams/{stream}/segments/{seq}"),
            who.auth(),
            Some("video/mp4"),
            bytes,
        )
        .await;
    let body = serde_json::from_slice(&res.body).unwrap_or(Value::Null);
    (res.status, body)
}

async fn end(e: &E2e, who: &Session, stream: Uuid) -> (StatusCode, Value) {
    e.post(
        &format!("/api/v1/live/streams/{stream}/end"),
        who.auth(),
        json!({}),
    )
    .await
}

fn live_ids(list: &Value) -> Vec<Uuid> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(id_of)
        .collect()
}

fn playlist_url(e: &E2e, stream: Uuid) -> String {
    e.storage.get_url(&format!("live/{stream}/index.m3u8"))
}

async fn playlist(e: &E2e, stream: Uuid) -> String {
    let res = e.fetch_media(&playlist_url(e, stream)).await;
    assert_eq!(res.status, StatusCode::OK);
    String::from_utf8(res.body).unwrap()
}

// ------------------------------------------------------------ lifecycle --

#[tokio::test]
async fn create_get_list_and_end_a_stream() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let other = user(&e, "other").await;

    let s = go_live(&e, &host, "  Morning run  ").await;
    let id = id_of(&s);
    assert_eq!(s["title"], "Morning run");
    assert_eq!(s["status"], "live");
    assert_eq!(s["owner"]["username"], host.username.as_str());
    assert!(
        s["playback_url"].is_null(),
        "nothing to play before the first chunk"
    );
    assert_eq!(s["viewer_count"], 0);

    // One live stream at a time.
    let (status, _) = e
        .post(
            "/api/v1/live/streams",
            host.auth(),
            json!({ "title": "again" }),
        )
        .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Public get and listing.
    let got = e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await;
    assert_eq!(id_of(&got), id);
    assert!(live_ids(&e.get_ok("/api/v1/live/streams", None).await).contains(&id));

    // Only the owner can end; others see 404.
    assert_eq!(end(&e, &other, id).await.0, StatusCode::NOT_FOUND);
    let (status, ended) = end(&e, &host, id).await;
    assert_eq!(status, StatusCode::OK, "{ended}");
    assert_eq!(ended["status"], "ended");
    assert!(ended["ended_at"].is_string());
    assert!(ended["vod_video_id"].is_null(), "no chunks → no recording");

    // Idempotent end; gone from the list; may go live again.
    let (status, again) = end(&e, &host, id).await;
    assert_eq!(
        (status, &again["status"]),
        (StatusCode::OK, &json!("ended"))
    );
    assert!(!live_ids(&e.get_ok("/api/v1/live/streams", None).await).contains(&id));
    go_live(&e, &host, "second").await;

    let (status, _) = e
        .get(&format!("/api/v1/live/streams/{}", Uuid::new_v4()), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn creating_requires_auth_and_a_valid_title() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let (status, _) = e
        .post("/api/v1/live/streams", None, json!({ "title": "x" }))
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    for bad in [
        json!({ "title": "   " }),
        json!({ "title": "a".repeat(101) }),
        json!({ "title": "a\u{0}b" }),
    ] {
        let (status, body) = e
            .post("/api/v1/live/streams", host.auth(), bad.clone())
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} → {body}");
    }
    e.finish().await;
}

#[tokio::test]
async fn a_stale_stream_leaves_the_list_and_does_not_block_going_live() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let id = id_of(&go_live(&e, &host, "phone died").await);
    sqlx::query("UPDATE live_streams SET started_at = now() - interval '5 minutes' WHERE id = $1")
        .bind(id)
        .execute(&e.pool)
        .await
        .unwrap();
    assert!(!live_ids(&e.get_ok("/api/v1/live/streams", None).await).contains(&id));

    let fresh = id_of(&go_live(&e, &host, "back again").await);
    assert_ne!(fresh, id);
    let old = e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await;
    assert_eq!(old["status"], "ended", "the stale stream was ended");
    e.finish().await;
}

#[tokio::test]
async fn live_list_pages_with_a_keyset_cursor() {
    let e = setup().await;
    let mut ids = Vec::new();
    for i in 0..3 {
        let host = user(&e, "host").await;
        ids.push(id_of(&go_live(&e, &host, &format!("stream {i}")).await));
    }
    let mut seen = Vec::new();
    let mut uri = "/api/v1/live/streams?limit=1".to_string();
    loop {
        let page = e.get_ok(&uri, None).await;
        assert!(page["items"].as_array().unwrap().len() <= 1);
        seen.extend(live_ids(&page));
        match page["next_cursor"].as_str() {
            Some(c) => uri = format!("/api/v1/live/streams?limit=1&cursor={c}"),
            None => break,
        }
    }
    ids.reverse();
    let mine: Vec<_> = seen.iter().copied().filter(|i| ids.contains(i)).collect();
    assert_eq!(mine, ids, "newest first, no duplicates");
    let (status, _) = e.get("/api/v1/live/streams?cursor=garbage", None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    e.finish().await;
}

// --------------------------------------------------------------- ingest --

#[tokio::test]
async fn chunks_become_a_live_hls_playlist_and_the_recording_a_video() {
    let m = require_ffmpeg!();
    let e = E2e::new(m).await;
    let host = user(&e, "host").await;
    let other = user(&e, "other").await;
    let id = id_of(&go_live(&e, &host, "Cooking live").await);

    let chunk0 = e.media.bytes(Asset::LongVideo { variant: 0 }).unwrap();
    let (status, body) = put_segment(&e, &host, id, 0, chunk0.clone()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["seq"], 0);
    let ms = body["duration_ms"].as_i64().unwrap();
    assert!((3500..=4500).contains(&ms), "{ms}");

    // Replay: same bytes are fine, different bytes conflict.
    assert_eq!(
        put_segment(&e, &host, id, 0, chunk0.clone()).await.0,
        StatusCode::OK
    );
    let reel = e.media.bytes(Asset::Reel { variant: 1 }).unwrap();
    assert_eq!(
        put_segment(&e, &host, id, 0, reel.clone()).await.0,
        StatusCode::CONFLICT
    );
    // Gaps name the expected seq; strangers can't upload.
    let (status, body) = put_segment(&e, &host, id, 2, reel.clone()).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert!(body.to_string().contains("expected segment 1"), "{body}");
    assert_eq!(
        put_segment(&e, &other, id, 1, reel.clone()).await.0,
        StatusCode::NOT_FOUND
    );
    // Garbage and empty bodies are rejected without moving the stream.
    let corrupt = e.media.bytes(Asset::Corrupt).unwrap();
    assert_eq!(
        put_segment(&e, &host, id, 1, corrupt).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put_segment(&e, &host, id, 1, Vec::new()).await.0,
        StatusCode::BAD_REQUEST
    );

    // A silent, tiny chunk next: it is normalised like any other.
    let tiny = e.media.bytes(Asset::Tiny).unwrap();
    assert_eq!(
        put_segment(&e, &host, id, 1, tiny).await.0,
        StatusCode::CREATED
    );

    let s = e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await;
    assert_eq!(s["playback_url"], playlist_url(&e, id));

    let res = e.fetch_media(&playlist_url(&e, id)).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(
        res.headers[header::CONTENT_TYPE],
        "application/vnd.apple.mpegurl"
    );
    assert_eq!(res.headers[header::CACHE_CONTROL], "no-cache");
    let text = String::from_utf8(res.body).unwrap();
    assert!(
        text.contains("seg_00000.ts") && text.contains("seg_00001.ts"),
        "{text}"
    );
    assert_eq!(text.matches("#EXT-X-DISCONTINUITY\n").count(), 1, "{text}");
    assert!(!text.contains("ENDLIST"));

    let seg = e
        .fetch_media(&e.storage.get_url(&format!("live/{id}/seg_00001.ts")))
        .await;
    assert_eq!(seg.status, StatusCode::OK);
    assert_eq!(seg.body[0], 0x47, "MPEG-TS sync byte");
    assert!(seg.headers[header::CACHE_CONTROL]
        .to_str()
        .unwrap()
        .contains("immutable"));

    // End: playlist closes, the recording becomes a video and transcodes.
    let (status, ended) = end(&e, &host, id).await;
    assert_eq!(status, StatusCode::OK);
    assert!(playlist(&e, id).await.ends_with("#EXT-X-ENDLIST\n"));
    let vod: Uuid = ended["vod_video_id"]
        .as_str()
        .expect("a VOD")
        .parse()
        .unwrap();
    assert_eq!(
        put_segment(&e, &host, id, 2, reel).await.0,
        StatusCode::CONFLICT,
        "ended"
    );

    e.wait_for_status(
        &host,
        vod,
        &["processing", "failed"],
        Duration::from_secs(60),
    )
    .await;
    e.drain_jobs().await;
    let video = e
        .wait_for_status(&host, vod, &["ready", "failed"], Duration::from_secs(5))
        .await;
    assert_eq!(video["status"], "ready", "{video}");
    assert_eq!(video["title"], "Cooking live");
    let total = video["duration_ms"].as_i64().unwrap();
    assert!(
        (5000..=7000).contains(&total),
        "4 s + 2 s recording, got {total}"
    );
    e.finish().await;
}

#[tokio::test]
async fn chunks_longer_than_the_target_duration_are_refused() {
    let m = require_ffmpeg!();
    let e = E2e::new(m).await;
    let host = user(&e, "host").await;
    let id = id_of(&go_live(&e, &host, "too long").await);

    let dir = common::harness::Scratch::new("long-chunk");
    let out = dir.path().join("long.mp4");
    let ok = std::process::Command::new(e.media.ffmpeg())
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=24:duration=8",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-y"])
        .arg(&out)
        .status()
        .unwrap();
    assert!(ok.success());
    let (status, body) = put_segment(&e, &host, id, 0, std::fs::read(&out).unwrap()).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    let s = e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await;
    assert!(s["playback_url"].is_null());
    e.finish().await;
}

#[tokio::test]
async fn oversized_chunks_are_rejected_before_conversion() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let id = id_of(&go_live(&e, &host, "big").await);
    let huge = vec![0u8; service::MAX_SEGMENT_BYTES + 1];
    assert_eq!(
        put_segment(&e, &host, id, 0, huge).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    let res = e
        .raw(
            Method::PUT,
            &format!("/api/v1/live/streams/{id}/segments/0"),
            None,
            None,
            b"x".to_vec(),
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    e.finish().await;
}

#[tokio::test]
async fn the_playlist_window_slides_over_the_last_six_chunks() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let id = id_of(&go_live(&e, &host, "window").await);
    for seq in 0..10 {
        let chunk = format!("{}:chunk{seq}", 4000 - seq).into_bytes();
        service::ingest_segment(&e.state, &FakeConverter, host.id, id, seq, chunk.into())
            .await
            .unwrap();
    }
    let text = playlist(&e, id).await;
    assert!(text.contains("#EXT-X-MEDIA-SEQUENCE:4\n"), "{text}");
    assert!(text.contains("#EXT-X-DISCONTINUITY-SEQUENCE:3\n"), "{text}");
    assert!(text.contains("#EXTINF:3.991,\nseg_00009.ts"), "{text}");
    assert!(!text.contains("seg_00003.ts"));
    // Every chunk is kept for the recording, not only the window.
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM live_segments WHERE stream_id = $1")
        .bind(id)
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(stored, 10);
    e.finish().await;
}

#[tokio::test]
async fn concurrent_uploads_of_the_same_chunk_store_it_once() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let id = id_of(&go_live(&e, &host, "race").await);
    let chunk: axum::body::Bytes = b"4000:same".to_vec().into();
    let (a, b) = tokio::join!(
        service::ingest_segment(&e.state, &FakeConverter, host.id, id, 0, chunk.clone()),
        service::ingest_segment(&e.state, &FakeConverter, host.id, id, 0, chunk.clone()),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_ne!(a.created, b.created, "exactly one stored it");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM live_segments WHERE stream_id = $1")
        .bind(id)
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    e.finish().await;
}

// ----------------------------------------------------------------- chat --

async fn say(e: &E2e, who: &Session, stream: Uuid, body: &str) -> (StatusCode, Value) {
    e.post(
        &format!("/api/v1/live/streams/{stream}/chat"),
        who.auth(),
        json!({ "body": body }),
    )
    .await
}

fn bodies(page: &Value) -> Vec<String> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["body"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn chat_is_polled_with_a_since_cursor() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let fan = user(&e, "fan").await;
    let id = id_of(&go_live(&e, &host, "chatty").await);
    let chat = format!("/api/v1/live/streams/{id}/chat");

    let empty = e.get_ok(&chat, None).await;
    assert!(bodies(&empty).is_empty());
    assert!(empty["next_cursor"].is_null());

    let (status, msg) = say(&e, &fan, id, "  hi 👋 ").await;
    assert_eq!(status, StatusCode::CREATED, "{msg}");
    assert_eq!(msg["body"], "hi 👋");
    assert_eq!(msg["author"]["username"], fan.username.as_str());
    say(&e, &host, id, "welcome").await;

    let first = e.get_ok(&chat, None).await;
    assert_eq!(bodies(&first), ["hi 👋", "welcome"], "oldest first");
    let cursor = first["next_cursor"].as_str().unwrap().to_string();

    // Nothing new: same cursor comes back.
    let idle = e.get_ok(&format!("{chat}?cursor={cursor}"), None).await;
    assert!(bodies(&idle).is_empty());
    assert_eq!(idle["next_cursor"], cursor.as_str());

    say(&e, &fan, id, "line one\nline two").await;
    let next = e.get_ok(&format!("{chat}?cursor={cursor}"), None).await;
    assert_eq!(bodies(&next), ["line one\nline two"]);

    // No cursor and a small limit: the latest messages, still oldest first.
    let latest = e.get_ok(&format!("{chat}?limit=2"), None).await;
    assert_eq!(bodies(&latest), ["welcome", "line one\nline two"]);

    let (status, _) = e.get(&format!("{chat}?cursor=-x"), None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    e.finish().await;
}

#[tokio::test]
async fn chat_validates_input_and_requires_a_live_stream() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let fan = user(&e, "fan").await;
    let id = id_of(&go_live(&e, &host, "rules").await);

    assert_eq!(
        e.post(
            &format!("/api/v1/live/streams/{id}/chat"),
            None,
            json!({ "body": "hi" })
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    for bad in ["", "   ", &"x".repeat(501), "bell\u{7}"] {
        assert_eq!(
            say(&e, &fan, id, bad).await.0,
            StatusCode::BAD_REQUEST,
            "{bad:?}"
        );
    }
    assert_eq!(
        say(&e, &fan, id, &"字".repeat(500)).await.0,
        StatusCode::CREATED
    );
    assert_eq!(
        say(&e, &fan, Uuid::new_v4(), "hi").await.0,
        StatusCode::NOT_FOUND
    );

    end(&e, &host, id).await;
    assert_eq!(say(&e, &fan, id, "too late").await.0, StatusCode::CONFLICT);
    e.finish().await;
}

#[tokio::test]
async fn chat_is_rate_limited_per_person() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let fan = user(&e, "fan").await;
    let id = id_of(&go_live(&e, &host, "spam").await);
    for i in 0..service::CHAT_BURST {
        assert_eq!(
            say(&e, &fan, id, &format!("m{i}")).await.0,
            StatusCode::CREATED
        );
    }
    assert_eq!(
        say(&e, &fan, id, "one more").await.0,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        say(&e, &host, id, "others unaffected").await.0,
        StatusCode::CREATED
    );
    e.finish().await;
}

#[tokio::test]
async fn owners_mute_and_delete_and_anyone_can_report() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let fan = user(&e, "fan").await;
    let troll = user(&e, "troll").await;
    let id = id_of(&go_live(&e, &host, "moderated").await);
    let chat = format!("/api/v1/live/streams/{id}/chat");

    let (_, bad) = say(&e, &troll, id, "bad words").await;
    let (_, fine) = say(&e, &fan, id, "nice stream").await;
    let (_, own) = say(&e, &fan, id, "oops typo").await;

    // Reports: idempotent; missing messages 404; auth required.
    let report = |m: &Value| format!("/api/v1/live/chat/{}/report", m["id"]);
    assert_eq!(
        e.post(&report(&bad), fan.auth(), json!({ "reason": "rude" }))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        e.post(&report(&bad), fan.auth(), json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        e.post(&report(&bad), None, json!({})).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        e.post("/api/v1/live/chat/999999999/report", fan.auth(), json!({}))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let reports: i64 = sqlx::query_scalar("SELECT count(*) FROM live_chat_reports")
        .fetch_one(&e.pool)
        .await
        .unwrap();
    assert_eq!(reports, 1);

    // Delete: strangers 404; author and stream owner may.
    let del = |m: &Value| format!("{chat}/{}", m["id"]);
    assert_eq!(
        e.call(Method::DELETE, &del(&fine), troll.auth(), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.call(Method::DELETE, &del(&own), fan.auth(), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        e.call(Method::DELETE, &del(&bad), host.auth(), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(bodies(&e.get_ok(&chat, None).await), ["nice stream"]);
    assert_eq!(
        e.post(&report(&bad), fan.auth(), json!({})).await.0,
        StatusCode::NOT_FOUND,
        "deleted"
    );

    // Mute: owner only, not yourself, idempotent; muted users can't post.
    let mutes = format!("/api/v1/live/streams/{id}/mutes");
    assert_eq!(
        e.post(&mutes, fan.auth(), json!({ "user_id": troll.id }))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        e.post(&mutes, host.auth(), json!({ "user_id": host.id }))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        e.post(&mutes, host.auth(), json!({ "user_id": Uuid::new_v4() }))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    for _ in 0..2 {
        assert_eq!(
            e.post(&mutes, host.auth(), json!({ "user_id": troll.id }))
                .await
                .0,
            StatusCode::NO_CONTENT
        );
    }
    assert_eq!(
        say(&e, &troll, id, "still here").await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(say(&e, &fan, id, "fine").await.0, StatusCode::CREATED);
    e.finish().await;
}

// ------------------------------------------------------------- viewers --

#[tokio::test]
async fn heartbeats_count_distinct_recent_viewers() {
    let e = setup().await;
    let host = user(&e, "host").await;
    let a = user(&e, "viewer").await;
    let b = user(&e, "viewer").await;
    let id = id_of(&go_live(&e, &host, "watch me").await);
    let beat = format!("/api/v1/live/streams/{id}/heartbeat");

    assert_eq!(
        e.post(&beat, None, json!({})).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (status, res) = e.post(&beat, a.auth(), json!({})).await;
    assert_eq!(
        (status, res["viewer_count"].as_i64()),
        (StatusCode::OK, Some(1))
    );
    e.post(&beat, a.auth(), json!({})).await;
    let (_, res) = e.post(&beat, b.auth(), json!({})).await;
    assert_eq!(res["viewer_count"], 2);
    assert_eq!(
        e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await["viewer_count"],
        2
    );
    let listed = e.get_ok("/api/v1/live/streams", None).await;
    let row = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| id_of(s) == id)
        .unwrap()
        .clone();
    assert_eq!(row["viewer_count"], 2);

    // A viewer who stopped beating drops out.
    sqlx::query(
        "UPDATE live_viewers SET last_seen = now() - interval '1 minute' WHERE viewer_id = $1",
    )
    .bind(a.id)
    .execute(&e.pool)
    .await
    .unwrap();
    assert_eq!(
        e.get_ok(&format!("/api/v1/live/streams/{id}"), None).await["viewer_count"],
        1
    );

    end(&e, &host, id).await;
    assert_eq!(
        e.post(&beat, b.auth(), json!({})).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        e.post(
            &format!("/api/v1/live/streams/{}/heartbeat", Uuid::new_v4()),
            b.auth(),
            json!({})
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    e.finish().await;
}
