//! End-to-end privacy over a populated `MockWorld`: `private` is owner-only
//! (404 for everyone else, everywhere), `unlisted` is reachable by id only,
//! and neither ever appears in any listing, search, feed or other-user count.
//!
//! Run with: `cargo test --test e2e_privacy`

mod common;

use axum::http::{Method, StatusCode};
use common::harness::{E2e, Session};
use common::world::MockWorld;
use serde_json::{json, Value};
use uuid::Uuid;

/// Every id appearing anywhere in a JSON body (items, arrays, nested).
fn all_ids(v: &Value, out: &mut Vec<Uuid>) {
    match v {
        Value::Object(map) => {
            if let Some(id) = map.get("id").and_then(Value::as_str) {
                if let Ok(id) = id.parse() {
                    out.push(id);
                }
            }
            map.values().for_each(|x| all_ids(x, out));
        }
        Value::Array(items) => items.iter().for_each(|x| all_ids(x, out)),
        _ => {}
    }
}

/// Every listing a viewer can reach, by URI.
fn listings(w: &MockWorld) -> Vec<String> {
    let u = &w.ava.username;
    vec![
        "/api/v1/reels".into(),
        "/api/v1/videos".into(),
        "/api/v1/videos?q=reel".into(),
        "/api/v1/videos?q=Unlisted".into(),
        "/api/v1/feed".into(),
        "/api/v1/feed/explore".into(),
        "/api/v1/search/videos?q=private".into(),
        "/api/v1/search/videos?q=unlisted".into(),
        "/api/v1/search/videos?q=draft".into(),
        format!("/api/v1/profiles/{u}/videos"),
        format!("/api/v1/profiles/{u}/videos?kind=reel"),
        format!("/api/v1/profiles/{u}/videos?kind=video"),
    ]
}

async fn assert_never_listed(e: &E2e, w: &MockWorld, who: Option<&Session>) {
    for uri in listings(w) {
        let body = e.get_ok(&uri, who.and_then(|s| s.auth())).await;
        let mut seen = Vec::new();
        all_ids(&body, &mut seen);
        for hidden in w.unlisted_ids() {
            assert!(
                !seen.contains(&hidden),
                "{uri} as {:?} lists hidden {hidden}",
                who.map(|s| &s.username)
            );
        }
    }
}

#[tokio::test]
async fn private_and_unlisted_never_listed_for_anyone_including_the_owner() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    assert_never_listed(&e, &w, None).await;
    assert_never_listed(&e, &w, Some(&w.v1)).await;
    assert_never_listed(&e, &w, Some(&w.ben)).await;
    assert_never_listed(&e, &w, Some(&w.ava)).await;

    // Public videos are listed, so the check above is not vacuous.
    let videos = e.get_ok("/api/v1/videos", None).await;
    let mut seen = Vec::new();
    all_ids(&videos, &mut seen);
    assert!(seen.contains(&w.ava_video));
    e.finish().await;
}

#[tokio::test]
async fn private_video_404s_for_others_on_every_route() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let id = w.ava_private_reel;

    for who in [None, Some(&w.v1), Some(&w.ben)] {
        let tok = who.and_then(|s| s.auth());
        let (s, _) = e.get(&format!("/api/v1/videos/{id}"), tok).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "GET as {who:?}");
        let (s, _) = e.get(&format!("/api/v1/videos/{id}/comments"), tok).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "comments as {who:?}");
        let (s, _) = e
            .post(
                &format!("/api/v1/videos/{id}/views"),
                tok,
                json!({ "watched_ms": 10 }),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "view as {who:?}");
    }
    for who in [&w.v1, &w.ben] {
        let tok = who.auth();
        let (s, _) = e
            .post(&format!("/api/v1/videos/{id}/like"), tok, json!({}))
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = e
            .post(
                &format!("/api/v1/videos/{id}/comments"),
                tok,
                json!({ "body": "hi" }),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
        let (s, _) = e
            .call(
                Method::PATCH,
                &format!("/api/v1/videos/{id}"),
                tok,
                Some(json!({ "visibility": "public" })),
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "cannot even learn it exists");
        let (s, _) = e
            .call(Method::DELETE, &format!("/api/v1/videos/{id}"), tok, None)
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    // The owner still sees, watches and counts it.
    let dto = e
        .get_ok(&format!("/api/v1/videos/{id}"), w.ava.auth())
        .await;
    assert_eq!(dto["visibility"], "private");
    assert!(e.view(Some(&w.ava), id, 100).await);
    e.finish().await;
}

#[tokio::test]
async fn unlisted_video_is_reachable_and_usable_by_id() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let id = w.ava_unlisted;

    let dto = e.get_ok(&format!("/api/v1/videos/{id}"), None).await;
    assert_eq!(dto["visibility"], "unlisted");
    assert!(dto["hls_url"].is_string());
    assert!(e.view(None, id, 500).await);
    assert!(e.like_video(&w.v3, id).await.is_success());
    e.comment_video(&w.v3, id, "Found it via link").await;

    // Editing metadata is owner-only: others get 403 (they can see it).
    let (s, _) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{id}"),
            w.v3.auth(),
            Some(json!({ "title": "mine now" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Switching it to public lists it; switching to private hides it.
    let (s, _) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{id}"),
            w.ava.auth(),
            Some(json!({ "visibility": "public" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let mut seen = Vec::new();
    all_ids(&e.get_ok("/api/v1/videos", None).await, &mut seen);
    assert!(seen.contains(&id));
    let (s, _) = e
        .call(
            Method::PATCH,
            &format!("/api/v1/videos/{id}"),
            w.ava.auth(),
            Some(json!({ "visibility": "private" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = e.get(&format!("/api/v1/videos/{id}"), w.v3.auth()).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn studio_of_one_creator_never_shows_anothers_data() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;

    for uri in [
        "/api/v1/studio/dashboard",
        "/api/v1/studio/content",
        "/api/v1/studio/analytics?range=90d",
        "/api/v1/studio/comments",
    ] {
        let body = e.get_ok(uri, w.ben.auth()).await;
        let mut seen = Vec::new();
        all_ids(&body, &mut seen);
        for ava_thing in [
            w.ava_video,
            w.ava_reel,
            w.ava_unlisted,
            w.ava_private_reel,
            w.ava_post,
        ] {
            assert!(!seen.contains(&ava_thing), "{uri} leaks {ava_thing} to ben");
        }
        let (s, _) = e.get(uri, None).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED, "{uri} needs sign-in");
    }
    let content = e.get_ok("/api/v1/studio/content", w.ben.auth()).await;
    let mut seen = Vec::new();
    all_ids(&content, &mut seen);
    assert_eq!(seen, vec![w.ben_reel]);

    // Ava's own Studio does include her private and unlisted videos.
    let content = e.get_ok("/api/v1/studio/content", w.ava.auth()).await;
    let mut seen = Vec::new();
    all_ids(&content, &mut seen);
    for id in [w.ava_unlisted, w.ava_private_reel, w.ava_post] {
        assert!(seen.contains(&id), "own content lists {id}");
    }
    e.finish().await;
}
