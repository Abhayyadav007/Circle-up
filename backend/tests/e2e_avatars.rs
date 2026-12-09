//! Avatars are key-based everywhere: once a creator sets `avatar_key`, every
//! DTO that carries an author's `avatar_url` resolves it from the key (legacy
//! `avatar_url` values remain a fallback).
//!
//! Run with: `cargo test --test e2e_avatars`

mod common;

use axum::http::{Method, StatusCode};
use common::harness::{E2e, PUBLIC_URL};
use serde_json::{json, Value};

fn first(v: &Value) -> &Value {
    match v.get("items") {
        Some(items) => &items[0],
        None => &v[0],
    }
}

#[tokio::test]
async fn every_avatar_url_comes_from_the_avatar_key() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let fan = e.signup(&E2e::username("fan")).await;
    let key = format!("avatars/{}/me.jpg", ava.id);
    let expected = format!("{PUBLIC_URL}/media/{key}");

    let (s, body) = e
        .call(
            Method::PATCH,
            "/api/v1/studio/settings",
            ava.auth(),
            Some(json!({ "avatar_key": key })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");

    let post = e.create_post(&ava, "Hello", 0).await;
    let (s, _) = e
        .post(
            &format!("/api/v1/posts/{post}/comments"),
            ava.auth(),
            json!({ "body": "first" }),
        )
        .await;
    assert!(s.is_success());
    let (s, _) = e
        .call(
            Method::PUT,
            &format!("/api/v1/profiles/{}/follow", ava.username),
            fan.auth(),
            None,
        )
        .await;
    assert!(s.is_success());

    let profile = e
        .get_ok(&format!("/api/v1/profiles/{}", ava.username), None)
        .await;
    assert_eq!(
        profile["avatar_url"],
        expected.as_str(),
        "profile: {profile}"
    );
    let me = e.get_ok("/api/v1/profiles/me", ava.auth()).await;
    assert_eq!(me["avatar_url"], expected.as_str(), "me: {me}");

    let posts = e
        .get_ok(&format!("/api/v1/profiles/{}/posts", ava.username), None)
        .await;
    assert_eq!(
        first(&posts)["author"]["avatar_url"],
        expected.as_str(),
        "posts: {posts}"
    );
    let single = e.get_ok(&format!("/api/v1/posts/{post}"), None).await;
    assert_eq!(
        single["author"]["avatar_url"],
        expected.as_str(),
        "post: {single}"
    );

    let comments = e
        .get_ok(&format!("/api/v1/posts/{post}/comments"), None)
        .await;
    assert_eq!(
        first(&comments)["author"]["avatar_url"],
        expected.as_str(),
        "comments: {comments}"
    );

    let following = e
        .get_ok(
            &format!("/api/v1/profiles/{}/following", fan.username),
            None,
        )
        .await;
    assert_eq!(
        first(&following)["avatar_url"],
        expected.as_str(),
        "following: {following}"
    );

    let found = e
        .get_ok(
            &format!("/api/v1/search/users?q={}", ava.username),
            fan.auth(),
        )
        .await;
    assert_eq!(
        first(&found)["avatar_url"],
        expected.as_str(),
        "search: {found}"
    );
    e.finish().await;
}

#[tokio::test]
async fn legacy_avatar_urls_still_show_when_there_is_no_key() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let old = e.signup(&E2e::username("old")).await;
    sqlx::query("UPDATE users SET avatar_url = 'https://cdn.example.test/old.jpg' WHERE id = $1")
        .bind(old.id)
        .execute(&e.pool)
        .await
        .unwrap();
    let profile = e
        .get_ok(&format!("/api/v1/profiles/{}", old.username), None)
        .await;
    assert_eq!(profile["avatar_url"], "https://cdn.example.test/old.jpg");
    let post = e.create_post(&old, "Legacy", 1).await;
    let single = e.get_ok(&format!("/api/v1/posts/{post}"), None).await;
    assert_eq!(
        single["author"]["avatar_url"],
        "https://cdn.example.test/old.jpg"
    );
    e.finish().await;
}
