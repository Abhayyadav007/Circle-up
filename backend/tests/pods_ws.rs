//! Realtime tests for `GET /api/v1/pods/ws`: a real TCP server (the real
//! router) and a real WebSocket client (`tokio-tungstenite`), with REST calls
//! sharing the same in-process hub.
//!
//! Run with: `cargo test --test pods_ws`

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use axum::http::{Method, StatusCode};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use uuid::Uuid;

use common::harness::{E2e, Session};
use common::pods::{id, react, say, serve, urlencode, PodWorld};

const WAIT: Duration = Duration::from_secs(3);
const QUIET: Duration = Duration::from_millis(400);

struct Client {
    ws: WebSocketStream<MaybeTlsStream<TcpStream>>,
}

async fn try_connect(addr: SocketAddr, token: Option<&str>) -> Result<Client, tungstenite::Error> {
    let url = match token {
        Some(t) => format!("ws://{addr}/api/v1/pods/ws?token={}", urlencode(t)),
        None => format!("ws://{addr}/api/v1/pods/ws"),
    };
    let (ws, _) = tokio_tungstenite::connect_async(url).await?;
    Ok(Client { ws })
}

/// Connect as `who` and consume the `ready` greeting.
async fn connect(addr: SocketAddr, who: &Session) -> Client {
    let mut c = try_connect(addr, who.auth()).await.expect("ws connect");
    let ready = c.expect("ready").await;
    assert_eq!(ready["user_id"], who.id.to_string());
    c
}

fn http_status(err: tungstenite::Error) -> u16 {
    match err {
        tungstenite::Error::Http(res) => res.status().as_u16(),
        other => panic!("expected an HTTP rejection, got {other:?}"),
    }
}

impl Client {
    async fn send(&mut self, v: Value) {
        self.ws
            .send(Message::Text(v.to_string().into()))
            .await
            .unwrap();
    }

    /// The next JSON event within `wait`, or None.
    async fn next_event(&mut self, wait: Duration) -> Option<Value> {
        loop {
            match tokio::time::timeout(wait, self.ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => {
                    return Some(serde_json::from_str(t.as_str()).unwrap())
                }
                Ok(Some(Ok(Message::Close(_)))) | Ok(None) | Ok(Some(Err(_))) | Err(_) => {
                    return None
                }
                Ok(Some(Ok(_))) => continue,
            }
        }
    }

    /// Read until an event of type `ty` arrives (others are skipped).
    async fn expect(&mut self, ty: &str) -> Value {
        let deadline = tokio::time::Instant::now() + WAIT;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match self.next_event(left).await {
                Some(e) if e["type"] == ty => return e,
                Some(_) => continue,
                None => panic!("no {ty:?} event within {WAIT:?}"),
            }
        }
    }

    /// Assert no event of type `ty` arrives within [`QUIET`].
    async fn expect_none(&mut self, ty: &str) {
        let deadline = tokio::time::Instant::now() + QUIET;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            if left.is_zero() {
                return;
            }
            if let Some(e) = self.next_event(left).await {
                assert_ne!(e["type"], ty, "unexpected event: {e}");
            } else {
                return;
            }
        }
    }

    async fn subscribe(&mut self, channel: Uuid) {
        self.send(json!({ "type": "subscribe", "channel_id": channel }))
            .await;
        let e = self.expect("subscribed").await;
        assert_eq!(e["channel_id"], channel.to_string());
    }
}

#[tokio::test]
async fn upgrade_requires_a_valid_access_token() {
    let e = E2e::bare().await;
    let ava = e.signup(&E2e::username("ava")).await;
    let (addr, server) = serve(&e).await;

    assert_eq!(
        http_status(try_connect(addr, None).await.err().unwrap()),
        401
    );
    assert_eq!(
        http_status(try_connect(addr, Some("garbage")).await.err().unwrap()),
        401
    );
    let now = chrono::Utc::now().timestamp();
    let expired = jsonwebtoken::encode(
        &jsonwebtoken::Header::default(),
        &circleup_backend::core::auth::jwt::Claims {
            sub: ava.id,
            typ: circleup_backend::core::auth::jwt::TokenKind::Access,
            iss: e.config.jwt.issuer.clone(),
            iat: now - 7_200,
            exp: now - 3_600,
        },
        &jsonwebtoken::EncodingKey::from_secret(e.config.jwt.secret.as_bytes()),
    )
    .unwrap();
    assert_eq!(
        http_status(try_connect(addr, Some(&expired)).await.err().unwrap()),
        401
    );
    connect(addr, &ava).await;
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn subscribers_get_created_edited_reacted_and_deleted_messages() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut owner = connect(addr, &w.owner).await;
    owner.subscribe(w.general).await;

    let m = say(&e, &w.member, w.general, "hello @nobody 👋").await;
    let ev = owner.expect("message.created").await;
    assert_eq!(ev["channel_id"], w.general.to_string());
    assert_eq!(ev["message"]["id"], m["id"]);
    assert_eq!(ev["message"]["body"], "hello @nobody 👋");
    assert_eq!(
        ev["message"]["author"]["username"],
        w.member.username.as_str()
    );

    let mid = id(&m);
    e.call(
        Method::PATCH,
        &format!("/api/v1/pods/messages/{mid}"),
        w.member.auth(),
        Some(json!({ "body": "edited" })),
    )
    .await;
    let ev = owner.expect("message.updated").await;
    assert_eq!(
        (
            ev["message"]["body"].as_str(),
            ev["message"]["edited_at"].is_string()
        ),
        (Some("edited"), true)
    );

    react(&e, &w.admin, mid, "🔥", true).await;
    let ev = owner.expect("reaction.updated").await;
    assert_eq!(ev["message_id"], mid.to_string());
    assert_eq!(
        ev["reactions"],
        json!([{ "emoji": "🔥", "count": 1, "me": false }])
    );

    let (status, _) = e
        .call(
            Method::DELETE,
            &format!("/api/v1/pods/messages/{mid}"),
            w.member.auth(),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let ev = owner.expect("message.deleted").await;
    assert_eq!(ev["message_id"], mid.to_string());

    // A retried nonce does not broadcast twice.
    let body = json!({ "body": "once", "client_nonce": "n1" });
    e.post(
        &format!("/api/v1/pods/channels/{}/messages", w.general),
        w.member.auth(),
        body.clone(),
    )
    .await;
    owner.expect("message.created").await;
    e.post(
        &format!("/api/v1/pods/channels/{}/messages", w.general),
        w.member.auth(),
        body,
    )
    .await;
    owner.expect_none("message.created").await;

    // Messages in channels you did not subscribe to are not pushed.
    say(&e, &w.owner, w.announcements, "elsewhere").await;
    owner.expect_none("message.created").await;
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn only_members_can_subscribe() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let private_general = common::pods::general(&e, &w.owner, w.private_pod).await;
    let (addr, server) = serve(&e).await;
    let mut out = connect(addr, &w.outsider).await;

    for (channel, code) in [
        (w.general, "forbidden"),
        (private_general, "not_found"),
        (Uuid::new_v4(), "not_found"),
    ] {
        out.send(json!({ "type": "subscribe", "channel_id": channel }))
            .await;
        let ev = out.expect("error").await;
        assert_eq!(
            (ev["code"].as_str(), ev["channel_id"].clone()),
            (Some(code), json!(channel.to_string()))
        );
    }
    say(&e, &w.member, w.general, "members only").await;
    out.expect_none("message.created").await;
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn typing_is_relayed_to_others_throttled_and_not_echoed() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut a = connect(addr, &w.member).await;
    let mut b = connect(addr, &w.admin).await;
    a.subscribe(w.general).await;
    b.subscribe(w.general).await;

    a.send(json!({ "type": "typing", "channel_id": w.general }))
        .await;
    a.send(json!({ "type": "typing", "channel_id": w.general }))
        .await;
    let ev = b.expect("typing").await;
    assert_eq!(ev["user_id"], w.member.id.to_string());
    assert_eq!(ev["username"], w.member.username.as_str());
    b.expect_none("typing").await;
    a.expect_none("typing").await;

    a.send(json!({ "type": "typing", "channel_id": w.announcements }))
        .await;
    assert_eq!(a.expect("error").await["code"], "not_subscribed");
    server.abort();
    e.finish().await;
}

async fn is_online(e: &E2e, w: &PodWorld, user: Uuid) -> bool {
    let list = e
        .get_ok(
            &format!("/api/v1/pods/{}/members?limit=50", w.pod),
            w.owner.auth(),
        )
        .await;
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["user"]["id"] == user.to_string())
        .unwrap()["online"]
        .as_bool()
        .unwrap()
}

#[tokio::test]
async fn presence_follows_connections() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut owner = connect(addr, &w.owner).await;
    owner.subscribe(w.general).await;

    let member = connect(addr, &w.member).await;
    let ev = owner.expect("presence").await;
    assert_eq!(
        (ev["user_id"].clone(), ev["online"].clone()),
        (json!(w.member.id.to_string()), json!(true))
    );
    assert_eq!(ev["pod_id"], w.pod.to_string());
    assert!(is_online(&e, &w, w.member.id).await);

    // A second device does not re-announce; closing one keeps them online.
    let second = connect(addr, &w.member).await;
    owner.expect_none("presence").await;
    drop(second);
    owner.expect_none("presence").await;
    assert!(is_online(&e, &w, w.member.id).await);

    drop(member);
    let ev = owner.expect("presence").await;
    assert_eq!(ev["online"], false);
    assert!(!is_online(&e, &w, w.member.id).await);
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn kicked_and_banned_users_stop_receiving_at_once() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut member = connect(addr, &w.member).await;
    member.subscribe(w.general).await;
    member.subscribe(w.announcements).await;

    let (status, _) = e
        .post(
            &format!("/api/v1/pods/{}/members/{}/kick", w.pod, w.member.id),
            w.admin.auth(),
            json!({}),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let ev = member.expect("member.removed").await;
    assert_eq!(
        (ev["reason"].as_str(), ev["pod_id"].clone()),
        (Some("kick"), json!(w.pod.to_string()))
    );
    say(&e, &w.owner, w.general, "after the kick").await;
    say(&e, &w.owner, w.announcements, "after the kick").await;
    member.expect_none("message.created").await;

    // Re-subscribing without rejoining is refused.
    member
        .send(json!({ "type": "subscribe", "channel_id": w.general }))
        .await;
    assert_eq!(member.expect("error").await["code"], "forbidden");

    // Ban over a live socket, too.
    let mut outsider = connect(addr, &w.outsider).await;
    e.post(
        &format!("/api/v1/pods/{}/join", w.pod),
        w.outsider.auth(),
        json!({}),
    )
    .await;
    outsider.subscribe(w.general).await;
    e.post(
        &format!("/api/v1/pods/{}/bans", w.pod),
        w.owner.auth(),
        json!({ "user_id": w.outsider.id }),
    )
    .await;
    assert_eq!(outsider.expect("member.removed").await["reason"], "ban");
    say(&e, &w.owner, w.general, "after the ban").await;
    outsider.expect_none("message.created").await;
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn malformed_frames_get_errors_and_the_connection_survives() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut c = connect(addr, &w.member).await;

    c.ws.send(Message::Text("not json".into())).await.unwrap();
    assert_eq!(c.expect("error").await["code"], "bad_request");
    c.send(json!({ "type": "dance" })).await;
    assert_eq!(c.expect("error").await["code"], "bad_request");
    c.send(json!({ "type": "subscribe", "channel_id": "not-a-uuid" }))
        .await;
    assert_eq!(c.expect("error").await["code"], "bad_request");
    c.ws.send(Message::Binary(vec![1, 2, 3].into()))
        .await
        .unwrap();
    assert_eq!(c.expect("error").await["code"], "bad_request");
    c.send(json!({ "type": "ping" })).await;
    c.expect("pong").await;

    // Subscribing twice is idempotent; unsubscribing stops delivery.
    c.subscribe(w.general).await;
    c.subscribe(w.general).await;
    say(&e, &w.owner, w.general, "one copy").await;
    c.expect("message.created").await;
    c.expect_none("message.created").await;
    c.send(json!({ "type": "unsubscribe", "channel_id": w.general }))
        .await;
    c.expect("unsubscribed").await;
    say(&e, &w.owner, w.general, "not for you").await;
    c.expect_none("message.created").await;

    // Oversized frames end the connection.
    c.ws.send(Message::Text("x".repeat(20 * 1024).into()))
        .await
        .ok();
    assert!(
        c.next_event(WAIT).await.is_none(),
        "server closed the socket"
    );
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn sockets_close_with_4001_when_the_token_expires() {
    let e = E2e::bare_with(|c| c.jwt.access_ttl_secs = 2).await;
    let ava = e.signup(&E2e::username("ava")).await;
    let (addr, server) = serve(&e).await;
    let mut c = connect(addr, &ava).await;
    let frame = tokio::time::timeout(Duration::from_secs(6), async {
        loop {
            match c.ws.next().await {
                Some(Ok(Message::Close(f))) => return f,
                Some(Ok(_)) => continue,
                other => panic!("socket ended without a close frame: {other:?}"),
            }
        }
    })
    .await
    .expect("closed before the deadline")
    .expect("close frame");
    assert_eq!(frame.code, CloseCode::from(4001));
    server.abort();
    e.finish().await;
}

#[tokio::test]
async fn reconnecting_clients_catch_up_over_rest() {
    let e = E2e::bare().await;
    let w = PodWorld::build(&e).await;
    let (addr, server) = serve(&e).await;
    let mut c = connect(addr, &w.member).await;
    c.subscribe(w.general).await;
    say(&e, &w.owner, w.general, "seen live").await;
    let last = c.expect("message.created").await["message"]["updated_at"]
        .as_str()
        .unwrap()
        .to_string();
    drop(c);

    let missed = say(&e, &w.admin, w.general, "while you were away").await;
    let mut c = connect(addr, &w.member).await;
    c.subscribe(w.general).await;
    let changes = e
        .get_ok(
            &format!(
                "/api/v1/pods/channels/{}/changes?since={}",
                w.general,
                urlencode(&last)
            ),
            w.member.auth(),
        )
        .await;
    let ids: Vec<Uuid> = changes["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(id)
        .collect();
    assert_eq!(ids, vec![id(&missed)]);
    server.abort();
    e.finish().await;
}
