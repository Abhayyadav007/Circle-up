//! Media privacy end to end: private/unlisted video media only with a signed,
//! short-lived token the API issues to allowed viewers; public media stays on
//! plain URLs; listings never leak hidden media; uploads need a signed URL.
//!
//! Run with: `cargo test --test e2e_media_privacy`

mod common;

use std::time::Duration;

use axum::http::{header, Method, StatusCode};
use circleup_backend::core::media_token::{MediaOp, MediaSigner};
use common::harness::{E2e, Raw, PUBLIC_URL};
use common::media::Asset;
use common::world::MockWorld;
use serde_json::{json, Value};
use uuid::Uuid;

const SIGNED: &str = "/media/s/";

fn signer(e: &E2e) -> MediaSigner {
    MediaSigner::new(&e.config.jwt.secret, e.config.media_token_ttl_secs)
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// `/media/s/<token>/<key>` -> `/media/<key>` (the same object, no token).
fn unsigned(url: &str) -> String {
    let path = E2e::media_path(url);
    let rest = path
        .strip_prefix(SIGNED)
        .unwrap_or_else(|| panic!("not signed: {url}"));
    let key = rest.split_once('/').unwrap().1;
    format!("/media/{key}")
}

fn token_of(url: &str) -> String {
    let path = E2e::media_path(url);
    path.strip_prefix(SIGNED)
        .unwrap()
        .split_once('/')
        .unwrap()
        .0
        .to_string()
}

async fn get(e: &E2e, path: &str) -> Raw {
    e.request(Method::GET, path, &[]).await
}

/// URL of the first variant playlist and its first segment, resolved
/// relative to the master playlist exactly like a player does.
async fn rendition_and_segment(e: &E2e, master_url: &str) -> (String, String) {
    let base = |u: &str| u.rsplit_once('/').unwrap().0.to_string();
    let master = String::from_utf8(e.fetch_media(master_url).await.body).unwrap();
    let rel = master
        .lines()
        .find(|l| !l.starts_with('#') && !l.is_empty())
        .unwrap();
    let playlist_url = format!("{}/{rel}", base(master_url));
    let playlist = String::from_utf8(e.fetch_media(&playlist_url).await.body).unwrap();
    let seg = playlist
        .lines()
        .find(|l| !l.starts_with('#') && !l.is_empty())
        .unwrap();
    let segment_url = format!("{}/{seg}", base(&playlist_url));
    (playlist_url, segment_url)
}

#[tokio::test]
async fn public_media_uses_plain_urls() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let dto = e
        .get_ok(&format!("/api/v1/videos/{}", w.ava_video), None)
        .await;
    for field in ["hls_url", "thumbnail_url"] {
        let url = dto[field].as_str().unwrap();
        assert!(!url.contains(SIGNED), "{field}: {url}");
        assert_eq!(e.fetch_media(url).await.status, StatusCode::OK, "{field}");
    }
    let (playlist, segment) = rendition_and_segment(&e, dto["hls_url"].as_str().unwrap()).await;
    assert_eq!(e.fetch_media(&playlist).await.status, StatusCode::OK);
    let seg = e.fetch_media(&segment).await;
    assert_eq!(seg.status, StatusCode::OK);
    assert_eq!(
        seg.headers[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
    e.finish().await;
}

#[tokio::test]
async fn private_media_needs_the_owners_signed_url() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let dto = e
        .get_ok(
            &format!("/api/v1/videos/{}", w.ava_private_reel),
            w.ava.auth(),
        )
        .await;
    let hls = dto["hls_url"].as_str().unwrap();
    let thumb = dto["thumbnail_url"].as_str().unwrap();
    assert!(hls.contains(SIGNED) && thumb.contains(SIGNED), "{dto}");

    // The signed URLs work, and relative playlist entries inherit the token.
    assert_eq!(e.fetch_media(hls).await.status, StatusCode::OK);
    assert_eq!(e.fetch_media(thumb).await.status, StatusCode::OK);
    let (playlist, segment) = rendition_and_segment(&e, hls).await;
    assert!(playlist.contains(SIGNED) && segment.contains(SIGNED));
    let seg = e.fetch_media(&segment).await;
    assert_eq!(seg.status, StatusCode::OK);
    let cache = seg.headers[header::CACHE_CONTROL].to_str().unwrap();
    assert!(cache.starts_with("private, max-age="), "{cache}");
    // Range requests work through signed URLs too.
    let ranged = e
        .request(
            Method::GET,
            &E2e::media_path(&segment),
            &[("range", "bytes=0-187")],
        )
        .await;
    assert_eq!(ranged.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(ranged.body.len(), 188);

    // Without the token every file is refused.
    for url in [hls, thumb, &playlist, &segment] {
        assert_eq!(
            get(&e, &unsigned(url)).await.status,
            StatusCode::FORBIDDEN,
            "{url}"
        );
    }
    // Non-owners never get the DTO (and so never get a token).
    for who in [None, Some(&w.v1), Some(&w.ben)] {
        let (s, _) = e
            .get(
                &format!("/api/v1/videos/{}", w.ava_private_reel),
                who.and_then(|s| s.auth()),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }
    e.finish().await;
}

#[tokio::test]
async fn unlisted_media_works_for_anyone_with_the_link_but_not_unsigned() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let dto = e
        .get_ok(&format!("/api/v1/videos/{}", w.ava_unlisted), None)
        .await;
    let hls = dto["hls_url"].as_str().unwrap();
    assert!(hls.contains(SIGNED), "{dto}");
    assert_eq!(e.fetch_media(hls).await.status, StatusCode::OK);
    assert_eq!(get(&e, &unsigned(hls)).await.status, StatusCode::FORBIDDEN);
    e.finish().await;
}

#[tokio::test]
async fn a_token_only_opens_its_own_video() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let private = e
        .get_ok(
            &format!("/api/v1/videos/{}", w.ava_private_reel),
            w.ava.auth(),
        )
        .await;
    let unlisted = e
        .get_ok(&format!("/api/v1/videos/{}", w.ava_unlisted), None)
        .await;
    let token = token_of(private["hls_url"].as_str().unwrap());
    let other_key = unsigned(unlisted["hls_url"].as_str().unwrap());
    let other_key = other_key.strip_prefix("/media/").unwrap();
    let res = get(&e, &format!("/media/s/{token}/{other_key}")).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN, "wrong path");
    e.finish().await;
}

#[tokio::test]
async fn tampered_and_foreign_tokens_are_refused() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let dto = e
        .get_ok(
            &format!("/api/v1/videos/{}", w.ava_private_reel),
            w.ava.auth(),
        )
        .await;
    let hls = dto["hls_url"].as_str().unwrap();
    let token = token_of(hls);
    let key = unsigned(hls);
    let key = key.strip_prefix("/media/").unwrap();
    let mut parts: Vec<String> = token.split('.').map(String::from).collect();
    parts[2] = (now() + 10 * 365 * 86_400).to_string();
    let extended = parts.join(".");
    let foreign = MediaSigner::new("someone-elses-secret-of-decent-length", 3600).sign(
        MediaOp::Get,
        &format!("videos/{}/", w.ava_private_reel),
        now() + 60,
    );
    for bad in [
        extended.as_str(),
        foreign.as_str(),
        "garbage",
        "v1.get.1.2.3",
    ] {
        let res = get(&e, &format!("/media/s/{bad}/{key}")).await;
        assert_eq!(res.status, StatusCode::FORBIDDEN, "{bad}");
    }
    // A put token does not read.
    let put = signer(&e).sign(MediaOp::Put, key, now() + 60);
    assert_eq!(
        get(&e, &format!("/media/s/{put}/{key}")).await.status,
        StatusCode::FORBIDDEN
    );
    e.finish().await;
}

#[tokio::test]
async fn tokens_expire() {
    let media = require_ffmpeg!();
    let e = E2e::with_config(media, |c| c.media_token_ttl_secs = 1).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e
        .upload(
            &ava,
            "reel",
            "Short-lived",
            Asset::Reel { variant: 0 },
            Some("private"),
        )
        .await;
    e.drain_jobs().await;
    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), ava.auth()).await;
    let hls = dto["hls_url"].as_str().unwrap().to_string();
    assert_eq!(e.fetch_media(&hls).await.status, StatusCode::OK);
    tokio::time::sleep(Duration::from_millis(2_100)).await;
    assert_eq!(
        e.fetch_media(&hls).await.status,
        StatusCode::FORBIDDEN,
        "expired"
    );
    // A fresh DTO carries a fresh token.
    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), ava.auth()).await;
    assert_eq!(
        e.fetch_media(dto["hls_url"].as_str().unwrap()).await.status,
        StatusCode::OK
    );
    e.finish().await;
}

#[tokio::test]
async fn making_a_public_video_private_closes_its_plain_urls() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let dto = e
        .get_ok(&format!("/api/v1/videos/{}", w.ben_reel), None)
        .await;
    let plain = E2e::media_path(dto["hls_url"].as_str().unwrap());
    assert_eq!(get(&e, &plain).await.status, StatusCode::OK);
    let (s, _) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{}", w.ben_reel),
            w.ben.auth(),
            Some(json!({ "visibility": "private" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(get(&e, &plain).await.status, StatusCode::FORBIDDEN);
    // And back to public: plain again.
    let (s, dto) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{}", w.ben_reel),
            w.ben.auth(),
            Some(json!({ "visibility": "public" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert!(!dto["hls_url"].as_str().unwrap().contains(SIGNED));
    assert_eq!(get(&e, &plain).await.status, StatusCode::OK);
    e.finish().await;
}

#[tokio::test]
async fn listings_never_leak_hidden_media() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let u = &w.ava.username;
    let listings = [
        "/api/v1/reels".to_string(),
        "/api/v1/videos".into(),
        "/api/v1/videos?q=Unlisted".into(),
        "/api/v1/feed".into(),
        "/api/v1/feed/explore".into(),
        "/api/v1/search/videos?q=private".into(),
        "/api/v1/search/videos?q=unlisted".into(),
        format!("/api/v1/profiles/{u}/videos"),
        format!("/api/v1/profiles/{u}/posts"),
    ];
    for who in [None, Some(&w.v1), Some(&w.ben), Some(&w.ava)] {
        for uri in &listings {
            let body = e.get_ok(uri, who.and_then(|s| s.auth())).await.to_string();
            assert!(!body.contains(SIGNED), "{uri} carries a signed URL: {body}");
            for hidden in w.unlisted_ids() {
                assert!(!body.contains(&hidden.to_string()), "{uri} leaks {hidden}");
            }
        }
    }
    // Another creator's Studio never contains Ava's hidden media either.
    for uri in [
        "/api/v1/studio/content",
        "/api/v1/studio/dashboard",
        "/api/v1/studio/analytics?range=90d",
    ] {
        let body = e.get_ok(uri, w.ben.auth()).await.to_string();
        for hidden in w.unlisted_ids() {
            assert!(!body.contains(&hidden.to_string()), "{uri} leaks {hidden}");
        }
    }
    e.finish().await;
}

#[tokio::test]
async fn studio_gives_the_owner_working_private_thumbnails() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let content = e.get_ok("/api/v1/studio/content", w.ava.auth()).await;
    let item = |id: Uuid| -> Value {
        content["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id.to_string())
            .cloned()
            .unwrap()
    };
    for id in [w.ava_private_reel, w.ava_unlisted] {
        let thumb = item(id)["thumbnail_url"].as_str().unwrap().to_string();
        assert!(thumb.contains(SIGNED), "{thumb}");
        assert_eq!(e.fetch_media(&thumb).await.status, StatusCode::OK);
    }
    let public_thumb = item(w.ava_video)["thumbnail_url"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(!public_thumb.contains(SIGNED));
    // Top content signs the same way.
    let a = e
        .get_ok("/api/v1/studio/analytics?range=90d", w.ava.auth())
        .await;
    for t in a["top_content"].as_array().unwrap() {
        let url = t["thumbnail_url"].as_str().unwrap();
        let public = w.public_ids().iter().any(|id| t["id"] == id.to_string());
        assert_eq!(!url.contains(SIGNED), public, "{t}");
        assert_eq!(e.fetch_media(url).await.status, StatusCode::OK);
    }
    e.finish().await;
}

#[tokio::test]
async fn uploaded_sources_are_never_publicly_readable() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let id = e
        .upload(&ava, "reel", "Source", Asset::Reel { variant: 0 }, None)
        .await;
    let key = e
        .stored_keys()
        .into_iter()
        .find(|k| k.ends_with("source.mp4") && k.contains(&id.to_string()))
        .expect("source uploaded");
    assert_eq!(
        get(&e, &format!("/media/{key}")).await.status,
        StatusCode::FORBIDDEN
    );
    e.finish().await;
}

#[tokio::test]
async fn uploads_need_a_signed_exact_key_put_url() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let put = |path: String| {
        let e = &e;
        async move {
            e.raw(Method::PUT, &path, None, Some("image/jpeg"), b"x".to_vec())
                .await
                .status
        }
    };
    // Unsigned: refused (used to let anyone overwrite any object).
    assert_eq!(
        put("/media/posts/anyone/evil.jpg".into()).await,
        StatusCode::FORBIDDEN
    );

    let (_, upload) = e
        .post(
            "/api/v1/posts/uploads",
            ava.auth(),
            json!({ "content_type": "image/jpeg" }),
        )
        .await;
    let url = upload["url"].as_str().unwrap();
    assert!(url.starts_with(&format!("{PUBLIC_URL}{SIGNED}")), "{url}");
    let key = upload["key"].as_str().unwrap();
    let token = token_of(url);
    // The token is bound to its exact key.
    assert_eq!(
        put(format!("/media/s/{token}/{key}.other")).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        put(format!("/media/s/{token}/posts/someone/else.jpg")).await,
        StatusCode::FORBIDDEN
    );
    // A get token does not write.
    let get_token = signer(&e).sign(MediaOp::Get, key, now() + 60);
    assert_eq!(
        put(format!("/media/s/{get_token}/{key}")).await,
        StatusCode::FORBIDDEN
    );
    // The issued URL works.
    assert_eq!(put(E2e::media_path(url)).await, StatusCode::OK);
    e.finish().await;
}
