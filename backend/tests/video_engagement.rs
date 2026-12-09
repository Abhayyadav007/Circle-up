//! Integration tests for likes, comments and one-level replies on videos (and
//! regression tests for the same on posts): the real Axum router against a real
//! Postgres (`DATABASE_URL`). Every test creates its own users and content.
//!
//! Run with: `cargo test --test video_engagement`

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use axum::Router;
use circleup_backend::app;
use circleup_backend::core::auth::jwt::JwtService;
use circleup_backend::core::config::Config;
use circleup_backend::core::error::AppError;
use circleup_backend::core::state::AppState;
use circleup_backend::core::storage::{PresignedUpload, StorageService};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

// ---------------------------------------------------------------- harness --

struct NullStorage;

#[async_trait::async_trait]
impl StorageService for NullStorage {
    async fn upload(&self, key: &str, _ct: &str, _bytes: Vec<u8>) -> Result<String, AppError> {
        Ok(key.to_string())
    }
    async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
        Ok(PresignedUpload {
            url: format!("https://upload.example.test/{key}"),
            method: "PUT",
            headers: vec![("content-type".into(), ct.into())],
            key: key.to_string(),
            expires_in: 900,
        })
    }
    fn get_url(&self, key: &str) -> String {
        format!("https://cdn.example.test/{key}")
    }
    async fn delete(&self, _key: &str) -> Result<(), AppError> {
        Ok(())
    }
}

struct Harness {
    app: Router,
    db: PgPool,
    jwt: JwtService,
}

impl Harness {
    async fn new() -> Self {
        let _ = dotenvy::dotenv();
        let config = Config::from_env().expect("test env (DATABASE_URL, JWT_SECRET)");
        let db = circleup_backend::core::db::connect(&config)
            .await
            .expect("connect to test db");
        sqlx::migrate!("./migrations")
            .run(&db)
            .await
            .expect("migrations");
        let jwt = JwtService::new(config.jwt.clone());
        let state = AppState::from_parts(config, db.clone(), Arc::new(NullStorage));
        Harness {
            app: app::router(state),
            db,
            jwt,
        }
    }

    /// Insert a user and return `(id, access_token)`.
    async fn user(&self) -> (Uuid, String) {
        let name = format!("e{}", &Uuid::new_v4().simple().to_string()[..12]);
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash)
             VALUES ($1, $1 || '@example.test', 'x') RETURNING id",
        )
        .bind(&name)
        .fetch_one(&self.db)
        .await
        .unwrap();
        (id, self.jwt.issue_pair(id).unwrap().access_token)
    }

    async fn video(&self, author: Uuid, status: &str, visibility: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO videos (author_id, kind, title, status, visibility, published_at)
             VALUES ($1, 'video', 'V', $2, $3, CASE WHEN $2 = 'ready' THEN now() END)
             RETURNING id",
        )
        .bind(author)
        .bind(status)
        .bind(visibility)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn post(&self, author: Uuid) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO posts (author_id, image_key) VALUES ($1, 'posts/x/y.jpg') RETURNING id",
        )
        .bind(author)
        .fetch_one(&self.db)
        .await
        .unwrap()
    }

    async fn call(
        &self,
        method: Method,
        uri: &str,
        token: Option<&str>,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(uri);
        if let Some(t) = token {
            req = req.header("authorization", format!("Bearer {t}"));
        }
        let req = match body {
            Some(b) => req
                .header("content-type", "application/json")
                .body(Body::from(b.to_string()))
                .unwrap(),
            None => req.body(Body::empty()).unwrap(),
        };
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    /// POST a comment body to `uri`; asserts 201 and returns the comment id.
    async fn comment(&self, uri: &str, token: &str, text: &str) -> Uuid {
        let (status, body) = self
            .call(
                Method::POST,
                uri,
                Some(token),
                Some(json!({ "body": text })),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{uri}: {body}");
        body["id"].as_str().unwrap().parse().unwrap()
    }

    async fn comment_count(&self, ids: &[Uuid]) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM comments WHERE id = ANY($1)")
            .bind(ids)
            .fetch_one(&self.db)
            .await
            .unwrap()
    }
}

fn ids(page: &Value) -> Vec<Uuid> {
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().parse().unwrap())
        .collect()
}

// ------------------------------------------------------------------ likes --

#[tokio::test]
async fn like_video_is_idempotent() {
    let h = Harness::new().await;
    let (owner, _) = h.user().await;
    let (fan, fan_token) = h.user().await;
    let v = h.video(owner, "ready", "unlisted").await;
    let uri = format!("/api/v1/videos/{v}/like");

    for _ in 0..2 {
        let (status, body) = h.call(Method::POST, &uri, Some(&fan_token), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!({ "liked": true, "like_count": 1 }));
    }
    let (_, video) = h
        .call(
            Method::GET,
            &format!("/api/v1/videos/{v}"),
            Some(&fan_token),
            None,
        )
        .await;
    assert_eq!(video["viewer_has_liked"], true);
    assert_eq!(video["like_count"], 1);

    for _ in 0..2 {
        let (status, body) = h.call(Method::DELETE, &uri, Some(&fan_token), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!({ "liked": false, "like_count": 0 }));
    }
    let likes: i64 = sqlx::query_scalar("SELECT count(*) FROM likes WHERE user_id = $1")
        .bind(fan)
        .fetch_one(&h.db)
        .await
        .unwrap();
    assert_eq!(likes, 0);
}

#[tokio::test]
async fn like_hidden_video_404s_for_non_owner() {
    let h = Harness::new().await;
    let (owner, owner_token) = h.user().await;
    let (_, other) = h.user().await;
    let private = h.video(owner, "ready", "private").await;
    let unfinished = h.video(owner, "processing", "public").await;

    for v in [private, unfinished] {
        let uri = format!("/api/v1/videos/{v}/like");
        let (status, _) = h.call(Method::POST, &uri, Some(&other), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = h.call(Method::DELETE, &uri, Some(&other), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (status, body) = h
        .call(
            Method::POST,
            &format!("/api/v1/videos/{private}/like"),
            Some(&owner_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "owner may like own private video");
    assert_eq!(body["like_count"], 1);

    let (status, _) = h
        .call(
            Method::POST,
            &format!("/api/v1/videos/{}/like", Uuid::new_v4()),
            Some(&owner_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn like_video_requires_auth() {
    let h = Harness::new().await;
    let (owner, _) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let (status, _) = h
        .call(
            Method::POST,
            &format!("/api/v1/videos/{v}/like"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}

// --------------------------------------------------------------- comments --

#[tokio::test]
async fn video_comments_can_be_added_and_listed() {
    let h = Harness::new().await;
    let (owner, _) = h.user().await;
    let (fan, fan_token) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let uri = format!("/api/v1/videos/{v}/comments");

    let (status, body) = h
        .call(
            Method::POST,
            &uri,
            Some(&fan_token),
            Some(json!({ "body": "  great  " })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(body["body"], "great");
    assert_eq!(body["author"]["id"], fan.to_string());
    assert_eq!(body["parent_id"], Value::Null);
    assert_eq!(body["reply_count"], 0);
    assert_eq!(body["can_delete"], true);
    let first: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let second = h.comment(&uri, &fan_token, "again").await;

    let (status, page) = h.call(Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&page), vec![first, second], "oldest first");
    assert_eq!(page["items"][0]["can_delete"], false, "anonymous");

    let (_, video) = h
        .call(Method::GET, &format!("/api/v1/videos/{v}"), None, None)
        .await;
    assert_eq!(video["comment_count"], 2);
}

#[tokio::test]
async fn comment_body_must_be_1_to_1000_characters() {
    let h = Harness::new().await;
    let (owner, token) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let uri = format!("/api/v1/videos/{v}/comments");

    for bad in ["   ".to_string(), "x".repeat(1001)] {
        let (status, _) = h
            .call(
                Method::POST,
                &uri,
                Some(&token),
                Some(json!({ "body": bad })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = h
        .call(
            Method::POST,
            &uri,
            Some(&token),
            Some(json!({ "body": "é".repeat(1000) })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "limit counts characters, not bytes"
    );
}

#[tokio::test]
async fn comment_on_private_video_forbidden_for_non_owner() {
    let h = Harness::new().await;
    let (owner, owner_token) = h.user().await;
    let (_, other) = h.user().await;
    let v = h.video(owner, "ready", "private").await;
    let uri = format!("/api/v1/videos/{v}/comments");

    // Private videos 404 for non-owners everywhere, so their existence never leaks.
    let (status, _) = h
        .call(
            Method::POST,
            &uri,
            Some(&other),
            Some(json!({ "body": "hi" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = h.call(Method::GET, &uri, Some(&other), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = h.call(Method::GET, &uri, None, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let c = h.comment(&uri, &owner_token, "note to self").await;
    let (status, page) = h.call(Method::GET, &uri, Some(&owner_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&page), vec![c]);
}

// ---------------------------------------------------------------- replies --

#[tokio::test]
async fn reply_to_reply_attaches_to_top_level() {
    let h = Harness::new().await;
    let (owner, owner_token) = h.user().await;
    let (fan, fan_token) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let top = h
        .comment(&format!("/api/v1/videos/{v}/comments"), &fan_token, "top")
        .await;

    let (status, reply) = h
        .call(
            Method::POST,
            &format!("/api/v1/comments/{top}/replies"),
            Some(&owner_token),
            Some(json!({ "body": "reply" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{reply}");
    assert_eq!(reply["parent_id"], top.to_string());
    let reply_id: Uuid = reply["id"].as_str().unwrap().parse().unwrap();

    let (status, nested) = h
        .call(
            Method::POST,
            &format!("/api/v1/comments/{reply_id}/replies"),
            Some(&fan_token),
            Some(json!({ "body": "reply to reply" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{nested}");
    assert_eq!(
        nested["parent_id"],
        top.to_string(),
        "flattened to the top level"
    );
    let nested_id: Uuid = nested["id"].as_str().unwrap().parse().unwrap();

    let (target_video, parent): (Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT video_id, parent_id FROM comments WHERE id = $1")
            .bind(nested_id)
            .fetch_one(&h.db)
            .await
            .unwrap();
    assert_eq!((target_video, parent), (Some(v), Some(top)));

    // The video's list shows top-level comments only, with their reply count.
    let (_, page) = h
        .call(
            Method::GET,
            &format!("/api/v1/videos/{v}/comments"),
            None,
            None,
        )
        .await;
    assert_eq!(ids(&page), vec![top]);
    assert_eq!(page["items"][0]["reply_count"], 2);

    let (status, replies) = h
        .call(
            Method::GET,
            &format!("/api/v1/comments/{top}/replies"),
            Some(&fan_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{replies}");
    assert_eq!(ids(&replies), vec![reply_id, nested_id], "oldest first");
    assert_eq!(
        replies["items"][0]["can_delete"], false,
        "fan cannot delete owner's reply"
    );
    assert_eq!(replies["items"][1]["can_delete"], true);
    let _ = fan;
}

#[tokio::test]
async fn deleting_parent_removes_replies() {
    let h = Harness::new().await;
    let (owner, owner_token) = h.user().await;
    let (_, fan_token) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let top = h
        .comment(&format!("/api/v1/videos/{v}/comments"), &fan_token, "top")
        .await;
    let r1 = h
        .comment(&format!("/api/v1/comments/{top}/replies"), &fan_token, "r1")
        .await;
    let r2 = h
        .comment(&format!("/api/v1/comments/{r1}/replies"), &fan_token, "r2")
        .await;

    // The video's owner moderates comments on their video.
    let (status, _) = h
        .call(
            Method::DELETE,
            &format!("/api/v1/comments/{top}"),
            Some(&owner_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    assert_eq!(h.comment_count(&[top, r1, r2]).await, 0);
    let (status, _) = h
        .call(
            Method::GET,
            &format!("/api/v1/comments/{top}/replies"),
            None,
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn strangers_cannot_delete_video_comments() {
    let h = Harness::new().await;
    let (owner, _) = h.user().await;
    let (_, fan_token) = h.user().await;
    let (_, stranger) = h.user().await;
    let v = h.video(owner, "ready", "public").await;
    let c = h
        .comment(&format!("/api/v1/videos/{v}/comments"), &fan_token, "mine")
        .await;

    let (status, _) = h
        .call(
            Method::DELETE,
            &format!("/api/v1/comments/{c}"),
            Some(&stranger),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(h.comment_count(&[c]).await, 1);

    let (status, _) = h
        .call(
            Method::DELETE,
            &format!("/api/v1/comments/{c}"),
            Some(&fan_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "authors delete their own");
}

#[tokio::test]
async fn replies_on_private_video_404_for_non_owner() {
    let h = Harness::new().await;
    let (owner, owner_token) = h.user().await;
    let (_, other) = h.user().await;
    let v = h.video(owner, "ready", "private").await;
    let c = h
        .comment(
            &format!("/api/v1/videos/{v}/comments"),
            &owner_token,
            "hidden",
        )
        .await;
    let uri = format!("/api/v1/comments/{c}/replies");

    let (status, _) = h
        .call(
            Method::POST,
            &uri,
            Some(&other),
            Some(json!({ "body": "peek" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = h.call(Method::GET, &uri, Some(&other), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, _) = h
        .call(
            Method::POST,
            &uri,
            Some(&owner_token),
            Some(json!({ "body": "ok" })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
}

#[tokio::test]
async fn reply_to_missing_comment_is_404() {
    let h = Harness::new().await;
    let (_, token) = h.user().await;
    let (status, _) = h
        .call(
            Method::POST,
            &format!("/api/v1/comments/{}/replies", Uuid::new_v4()),
            Some(&token),
            Some(json!({ "body": "hello?" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

// ------------------------------------------------------- posts regression --

#[tokio::test]
async fn post_likes_still_work() {
    let h = Harness::new().await;
    let (author, _) = h.user().await;
    let (_, fan_token) = h.user().await;
    let p = h.post(author).await;
    let uri = format!("/api/v1/posts/{p}/like");

    for _ in 0..2 {
        let (status, body) = h.call(Method::PUT, &uri, Some(&fan_token), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body, json!({ "liked": true, "like_count": 1 }));
    }
    let (status, body) = h.call(Method::DELETE, &uri, Some(&fan_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, json!({ "liked": false, "like_count": 0 }));

    let (status, _) = h
        .call(
            Method::PUT,
            &format!("/api/v1/posts/{}/like", Uuid::new_v4()),
            Some(&fan_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn post_comments_and_replies_still_work() {
    let h = Harness::new().await;
    let (author, author_token) = h.user().await;
    let (_, fan_token) = h.user().await;
    let p = h.post(author).await;
    let uri = format!("/api/v1/posts/{p}/comments");

    let top = h.comment(&uri, &fan_token, "nice pic").await;
    let reply = h
        .comment(
            &format!("/api/v1/comments/{top}/replies"),
            &author_token,
            "thanks",
        )
        .await;

    let (status, page) = h.call(Method::GET, &uri, Some(&author_token), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ids(&page), vec![top]);
    assert_eq!(page["items"][0]["reply_count"], 1);
    assert_eq!(
        page["items"][0]["can_delete"], true,
        "post author moderates"
    );

    let (_, post) = h
        .call(Method::GET, &format!("/api/v1/posts/{p}"), None, None)
        .await;
    assert_eq!(post["comment_count"], 2);

    let (status, _) = h
        .call(
            Method::DELETE,
            &format!("/api/v1/comments/{top}"),
            Some(&author_token),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(h.comment_count(&[top, reply]).await, 0);

    let (status, _) = h
        .call(
            Method::POST,
            &format!("/api/v1/posts/{}/comments", Uuid::new_v4()),
            Some(&fan_token),
            Some(json!({ "body": "ghost" })),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
