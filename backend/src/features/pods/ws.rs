//! `GET /api/v1/pods/ws?token=<access token>`: the pods realtime socket.
//!
//! One task per connection runs a `select!` loop over: client frames,
//! private `user:<id>` events (kicks/bans), and the token's expiry. Each
//! channel subscription is a forwarder task copying hub payloads into the
//! connection's outbound queue; a single writer task owns the socket sink.
//! Protocol: see the pods design doc and `README.md` in this folder.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    response::Response,
};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use tokio::sync::{broadcast::error::RecvError, mpsc};
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::core::auth::jwt::{JwtService, TokenKind};
use crate::core::error::AppError;
use crate::core::realtime::{topic, Payload};
use crate::core::state::AppState;

use super::events::{self, ServerEvent, TYPING_PREFIX};
use super::handlers::member_channel;
use super::repository as repo;

/// Largest inbound frame/message.
pub const MAX_FRAME_BYTES: usize = 8 * 1024;
/// Channel subscriptions per connection.
pub const MAX_SUBSCRIPTIONS: usize = 100;
/// Minimum gap between typing events per channel per connection.
pub const TYPING_INTERVAL: Duration = Duration::from_secs(3);
/// Close code sent when the access token expires.
pub const CLOSE_TOKEN_EXPIRED: u16 = 4001;

#[derive(Debug, Deserialize)]
pub struct WsQuery {
    #[serde(default)]
    pub token: Option<String>,
}

/// Commands a client may send.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientCommand {
    Subscribe { channel_id: Uuid },
    Unsubscribe { channel_id: Uuid },
    Typing { channel_id: Uuid },
    Ping,
}

struct WsUser {
    id: Uuid,
    username: String,
    /// Token expiry (unix seconds).
    exp: i64,
}

pub async fn connect(
    State(state): State<AppState>,
    Query(q): Query<WsQuery>,
    ws: WebSocketUpgrade,
) -> Result<Response, AppError> {
    let token = q.token.as_deref().ok_or(AppError::Unauthorized)?;
    let claims = JwtService::new(state.config().jwt.clone()).verify(token, TokenKind::Access)?;
    let username: String = sqlx::query_scalar("SELECT username::text FROM users WHERE id = $1")
        .bind(claims.sub)
        .fetch_optional(state.db())
        .await?
        .ok_or(AppError::Unauthorized)?;
    let user = WsUser {
        id: claims.sub,
        username,
        exp: claims.exp,
    };
    Ok(ws
        .max_message_size(MAX_FRAME_BYTES)
        .max_frame_size(MAX_FRAME_BYTES)
        .on_upgrade(move |socket| run(state, user, socket)))
}

/// Per-connection state.
struct Conn {
    state: AppState,
    user: WsUser,
    out: mpsc::Sender<Message>,
    /// channel id → (pod id, forwarder).
    channels: HashMap<Uuid, (Uuid, JoinHandle<()>)>,
    /// pod id → (subscribed channels in it, forwarder of pod events).
    pods: HashMap<Uuid, (usize, JoinHandle<()>)>,
    last_typing: HashMap<Uuid, Instant>,
}

async fn run(state: AppState, user: WsUser, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (out_tx, mut out_rx) = mpsc::channel::<Message>(256);
    let writer = tokio::spawn(async move {
        while let Some(msg) = out_rx.recv().await {
            let closing = matches!(msg, Message::Close(_));
            if sink.send(msg).await.is_err() || closing {
                break;
            }
        }
        let _ = sink.close().await;
    });

    let hub = state.realtime().clone();
    let mut private = hub.subscribe(&topic::user(user.id));
    let came_online = hub.connect(user.id);
    let mut conn = Conn {
        state: state.clone(),
        user,
        out: out_tx,
        channels: HashMap::new(),
        pods: HashMap::new(),
        last_typing: HashMap::new(),
    };
    if came_online {
        conn.broadcast_presence(true).await;
    }
    conn.send(&ServerEvent::Ready {
        user_id: conn.user.id,
    })
    .await;

    let expires_in = (conn.user.exp - chrono::Utc::now().timestamp()).max(0) as u64;
    let expiry = tokio::time::sleep(Duration::from_secs(expires_in));
    tokio::pin!(expiry);

    loop {
        tokio::select! {
            frame = stream.next() => match frame {
                Some(Ok(Message::Text(text))) => conn.handle_text(text.as_str()).await,
                Some(Ok(Message::Binary(_))) => {
                    conn.error("bad_request", "send JSON text frames", None).await;
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {} // ping/pong handled by the library
            },
            event = private.recv() => match event {
                Ok(payload) => conn.handle_private(payload).await,
                Err(RecvError::Lagged(_)) => {}
                Err(RecvError::Closed) => break,
            },
            _ = &mut expiry => {
                let _ = conn.out.send(Message::Close(Some(CloseFrame {
                    code: CLOSE_TOKEN_EXPIRED,
                    reason: "token expired".into(),
                }))).await;
                break;
            }
        }
    }

    for (_, (_, task)) in conn.channels.drain() {
        task.abort();
    }
    for (_, (_, task)) in conn.pods.drain() {
        task.abort();
    }
    if hub.disconnect(conn.user.id) {
        conn.broadcast_presence(false).await;
    }
    drop(conn);
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
}

impl Conn {
    async fn send(&self, event: &ServerEvent<'_>) {
        let text = serde_json::to_string(event).expect("events always serialize");
        let _ = self.out.send(Message::Text(text.into())).await;
    }

    async fn error(&self, code: &str, message: &str, channel_id: Option<Uuid>) {
        self.send(&ServerEvent::Error {
            code,
            message,
            channel_id,
        })
        .await;
    }

    async fn broadcast_presence(&self, online: bool) {
        let pods = match repo::member_pod_ids(self.state.db(), self.user.id).await {
            Ok(p) => p,
            Err(err) => {
                tracing::warn!(%err, "presence: could not load pods");
                return;
            }
        };
        for pod in pods {
            events::to_pod(
                &self.state,
                pod,
                &ServerEvent::Presence {
                    pod_id: pod,
                    user_id: self.user.id,
                    online,
                },
            );
        }
    }

    async fn handle_text(&mut self, text: &str) {
        let cmd = match serde_json::from_str::<ClientCommand>(text) {
            Ok(c) => c,
            Err(_) => {
                return self
                    .error("bad_request", "unknown or malformed command", None)
                    .await
            }
        };
        match cmd {
            ClientCommand::Ping => self.send(&ServerEvent::Pong).await,
            ClientCommand::Subscribe { channel_id } => self.subscribe(channel_id).await,
            ClientCommand::Unsubscribe { channel_id } => {
                self.drop_channel(channel_id);
                self.send(&ServerEvent::Unsubscribed { channel_id }).await;
            }
            ClientCommand::Typing { channel_id } => self.typing(channel_id).await,
        }
    }

    async fn subscribe(&mut self, channel_id: Uuid) {
        if self.channels.contains_key(&channel_id) {
            return self.send(&ServerEvent::Subscribed { channel_id }).await;
        }
        if self.channels.len() >= MAX_SUBSCRIPTIONS {
            return self
                .error(
                    "too_many_subscriptions",
                    "unsubscribe from a channel first",
                    Some(channel_id),
                )
                .await;
        }
        let pod = match member_channel(&self.state, self.user.id, channel_id).await {
            Ok((ch, _)) => ch.pod_id,
            Err(AppError::NotFound(_)) => {
                return self
                    .error("not_found", "channel not found", Some(channel_id))
                    .await
            }
            Err(AppError::Forbidden) => {
                return self
                    .error(
                        "forbidden",
                        "join the pod to read this channel",
                        Some(channel_id),
                    )
                    .await
            }
            Err(err) => {
                tracing::warn!(%err, "ws subscribe failed");
                return self
                    .error("internal_error", "try again", Some(channel_id))
                    .await;
            }
        };
        let rx = self
            .state
            .realtime()
            .subscribe(&topic::pod_channel(channel_id));
        let task = forward(rx, self.out.clone(), self.user.id, Some(channel_id));
        self.channels.insert(channel_id, (pod, task));
        match self.pods.get_mut(&pod) {
            Some((n, _)) => *n += 1,
            None => {
                let rx = self.state.realtime().subscribe(&topic::pod(pod));
                let task = forward(rx, self.out.clone(), self.user.id, None);
                self.pods.insert(pod, (1, task));
            }
        }
        self.send(&ServerEvent::Subscribed { channel_id }).await;
    }

    fn drop_channel(&mut self, channel_id: Uuid) {
        let Some((pod, task)) = self.channels.remove(&channel_id) else {
            return;
        };
        task.abort();
        self.last_typing.remove(&channel_id);
        if let Some((n, _)) = self.pods.get_mut(&pod) {
            *n -= 1;
            if *n == 0 {
                if let Some((_, t)) = self.pods.remove(&pod) {
                    t.abort();
                }
            }
        }
    }

    async fn typing(&mut self, channel_id: Uuid) {
        if !self.channels.contains_key(&channel_id) {
            return self
                .error(
                    "not_subscribed",
                    "subscribe to the channel first",
                    Some(channel_id),
                )
                .await;
        }
        let now = Instant::now();
        if self
            .last_typing
            .get(&channel_id)
            .is_some_and(|t| now.duration_since(*t) < TYPING_INTERVAL)
        {
            return; // throttled, silently
        }
        self.last_typing.insert(channel_id, now);
        events::to_channel(
            &self.state,
            channel_id,
            &ServerEvent::Typing {
                channel_id,
                user_id: self.user.id,
                username: &self.user.username,
            },
        );
    }

    /// Events on `user:<id>`: a removal drops that pod's subscriptions
    /// *before* the event is forwarded, so nothing from the pod follows it.
    async fn handle_private(&mut self, payload: Payload) {
        #[derive(Deserialize)]
        struct Removed {
            #[serde(rename = "type")]
            kind: String,
            pod_id: Option<Uuid>,
        }
        if let Ok(Removed {
            kind,
            pod_id: Some(pod),
        }) = serde_json::from_str::<Removed>(&payload)
        {
            if kind == "member.removed" {
                let gone: Vec<Uuid> = self
                    .channels
                    .iter()
                    .filter(|(_, (p, _))| *p == pod)
                    .map(|(c, _)| *c)
                    .collect();
                for c in gone {
                    self.drop_channel(c);
                }
            }
        }
        let _ = self
            .out
            .send(Message::Text(payload.to_string().into()))
            .await;
    }
}

/// Copy hub payloads to the connection. Own typing events are skipped; a
/// lagging subscriber is told to resync over REST.
fn forward(
    mut rx: tokio::sync::broadcast::Receiver<Payload>,
    out: mpsc::Sender<Message>,
    me: Uuid,
    channel: Option<Uuid>,
) -> JoinHandle<()> {
    let me = me.to_string();
    tokio::spawn(async move {
        loop {
            let payload = match rx.recv().await {
                Ok(p) => p,
                Err(RecvError::Lagged(_)) => {
                    let Some(channel_id) = channel else { continue };
                    ServerEvent::Resync { channel_id }.to_payload()
                }
                Err(RecvError::Closed) => break,
            };
            if payload.starts_with(TYPING_PREFIX) && payload.contains(&me) {
                continue;
            }
            if out
                .send(Message::Text(payload.to_string().into()))
                .await
                .is_err()
            {
                break;
            }
        }
    })
}
