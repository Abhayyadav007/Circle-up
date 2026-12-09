//! Pods helpers for the end-to-end tests: API shortcuts, a WebSocket server
//! over the real router, and [`PodWorld`], a small populated community.

use std::net::SocketAddr;

use axum::http::{Method, StatusCode};
use serde_json::{json, Value};
use uuid::Uuid;

use super::harness::{E2e, Session};
use super::pods_catalog;

pub fn id(v: &Value) -> Uuid {
    v["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no id in {v}"))
        .parse()
        .unwrap()
}

pub async fn create_pod(e: &E2e, who: &Session, name: &str, visibility: &str) -> Value {
    let (status, pod) = e
        .post(
            "/api/v1/pods",
            who.auth(),
            json!({ "name": name, "description": "mock pod", "visibility": visibility }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "create pod: {pod}");
    pod
}

pub async fn channels(e: &E2e, who: &Session, pod: Uuid) -> Vec<Value> {
    e.get_ok(&format!("/api/v1/pods/{pod}/channels"), who.auth())
        .await["items"]
        .as_array()
        .unwrap()
        .clone()
}

/// The pod's `general` channel id.
pub async fn general(e: &E2e, who: &Session, pod: Uuid) -> Uuid {
    let list = channels(e, who, pod).await;
    id(list
        .iter()
        .find(|c| c["name"] == "general")
        .expect("general channel"))
}

pub async fn join_invite(e: &E2e, who: &Session, code: &str) -> (StatusCode, Value) {
    e.post(
        "/api/v1/pods/join",
        who.auth(),
        json!({ "invite_code": code }),
    )
    .await
}

pub async fn send(e: &E2e, who: &Session, channel: Uuid, body: Value) -> (StatusCode, Value) {
    e.post(
        &format!("/api/v1/pods/channels/{channel}/messages"),
        who.auth(),
        body,
    )
    .await
}

/// Send a text message that must succeed; returns the message.
pub async fn say(e: &E2e, who: &Session, channel: Uuid, text: &str) -> Value {
    let (status, m) = send(e, who, channel, json!({ "body": text })).await;
    assert_eq!(status, StatusCode::CREATED, "send: {m}");
    m
}

pub async fn react(
    e: &E2e,
    who: &Session,
    message: Uuid,
    emoji: &str,
    add: bool,
) -> (StatusCode, Value) {
    let method = if add { Method::PUT } else { Method::DELETE };
    let uri = format!(
        "/api/v1/pods/messages/{message}/reactions/{}",
        urlencode(emoji)
    );
    e.call(method, &uri, who.auth(), None).await
}

pub fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

pub async fn history(e: &E2e, who: &Session, channel: Uuid, query: &str) -> Value {
    e.get_ok(
        &format!("/api/v1/pods/channels/{channel}/messages{query}"),
        who.auth(),
    )
    .await
}

/// Channel row as `who` sees it (unread/mention counts).
pub async fn channel_row(e: &E2e, who: &Session, pod: Uuid, channel: Uuid) -> Value {
    channels(e, who, pod)
        .await
        .into_iter()
        .find(|c| id(c) == channel)
        .expect("channel listed")
}

/// Serve the real router on a random local port (for WebSocket clients).
pub async fn serve(e: &E2e) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = circleup_backend::app::router(e.state.clone());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (addr, task)
}

/// A small community: `owner` runs a public pod (general + announcements)
/// with `admin` and `member` in it; `outsider` is signed up but not a member.
/// A private pod owned by `owner` has only the owner.
pub struct PodWorld {
    pub owner: Session,
    pub admin: Session,
    pub member: Session,
    pub outsider: Session,
    pub pod: Uuid,
    pub invite: String,
    pub general: Uuid,
    pub announcements: Uuid,
    pub private_pod: Uuid,
    pub private_invite: String,
}

impl PodWorld {
    pub async fn build(e: &E2e) -> PodWorld {
        let owner = e.signup(&E2e::username("own")).await;
        let admin = e.signup(&E2e::username("adm")).await;
        let member = e.signup(&E2e::username("mem")).await;
        let outsider = e.signup(&E2e::username("out")).await;

        let spec = pods_catalog::PODS[0];
        let pod_v = create_pod(e, &owner, spec.name, "public").await;
        let pod = id(&pod_v);
        let invite = pod_v["invite_code"].as_str().unwrap().to_string();
        let general = general(e, &owner, pod).await;
        let (status, ann) = e
            .post(
                &format!("/api/v1/pods/{pod}/channels"),
                owner.auth(),
                json!({ "name": "announcements", "kind": "announcement" }),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "channel: {ann}");
        for who in [&admin, &member] {
            let (status, body) = join_invite(e, who, &invite).await;
            assert_eq!(status, StatusCode::OK, "join: {body}");
        }
        let (status, body) = e
            .call(
                Method::PATCH,
                &format!("/api/v1/pods/{pod}/members/{}", admin.id),
                owner.auth(),
                Some(json!({ "role": "admin" })),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "promote: {body}");

        let private = create_pod(e, &owner, pods_catalog::PODS[3].name, "private").await;
        PodWorld {
            owner,
            admin,
            member,
            outsider,
            pod,
            invite,
            general,
            announcements: id(&ann),
            private_pod: id(&private),
            private_invite: private["invite_code"].as_str().unwrap().to_string(),
        }
    }
}
