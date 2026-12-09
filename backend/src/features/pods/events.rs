//! Realtime events pushed over `/pods/ws`, and helpers to publish them on the
//! [`crate::core::realtime`] hub. Events are serialized once per publish and
//! shared by every subscriber.

use std::sync::Arc;

use serde::Serialize;
use uuid::Uuid;

use crate::core::realtime::topic;
use crate::core::state::AppState;

use super::dto::{MessageDto, ReactionDto};

/// Every server → client frame. `type` is always the first JSON field (serde
/// writes the tag first), which the socket relies on to filter own typing.
#[derive(Debug, Serialize)]
#[serde(tag = "type")]
pub enum ServerEvent<'a> {
    #[serde(rename = "ready")]
    Ready { user_id: Uuid },
    #[serde(rename = "pong")]
    Pong,
    #[serde(rename = "subscribed")]
    Subscribed { channel_id: Uuid },
    #[serde(rename = "unsubscribed")]
    Unsubscribed { channel_id: Uuid },
    #[serde(rename = "error")]
    Error {
        code: &'a str,
        message: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        channel_id: Option<Uuid>,
    },
    #[serde(rename = "message.created")]
    MessageCreated {
        channel_id: Uuid,
        message: &'a MessageDto,
    },
    #[serde(rename = "message.updated")]
    MessageUpdated {
        channel_id: Uuid,
        message: &'a MessageDto,
    },
    #[serde(rename = "message.deleted")]
    MessageDeleted { channel_id: Uuid, message_id: Uuid },
    #[serde(rename = "reaction.updated")]
    ReactionUpdated {
        channel_id: Uuid,
        message_id: Uuid,
        reactions: &'a [ReactionDto],
    },
    #[serde(rename = "typing")]
    Typing {
        channel_id: Uuid,
        user_id: Uuid,
        username: &'a str,
    },
    #[serde(rename = "presence")]
    Presence {
        pod_id: Uuid,
        user_id: Uuid,
        online: bool,
    },
    #[serde(rename = "member.removed")]
    MemberRemoved {
        pod_id: Uuid,
        user_id: Uuid,
        /// `kick`, `ban` or `leave`.
        reason: &'a str,
    },
    #[serde(rename = "channel.deleted")]
    ChannelDeleted { channel_id: Uuid },
    #[serde(rename = "resync")]
    Resync { channel_id: Uuid },
}

impl ServerEvent<'_> {
    pub fn to_payload(&self) -> Arc<str> {
        Arc::from(serde_json::to_string(self).expect("events always serialize"))
    }
}

/// Prefix of a serialized typing event (see [`ServerEvent`]).
pub const TYPING_PREFIX: &str = r#"{"type":"typing""#;

pub fn to_channel(state: &AppState, channel: Uuid, event: &ServerEvent<'_>) {
    state
        .realtime()
        .publish(&topic::pod_channel(channel), event.to_payload());
}

pub fn to_pod(state: &AppState, pod: Uuid, event: &ServerEvent<'_>) {
    state
        .realtime()
        .publish(&topic::pod(pod), event.to_payload());
}

pub fn to_user(state: &AppState, user: Uuid, event: &ServerEvent<'_>) {
    state
        .realtime()
        .publish(&topic::user(user), event.to_payload());
}

/// Tell the removed user's sockets (drops their subscriptions) and the pod.
pub fn member_removed(state: &AppState, pod: Uuid, user: Uuid, reason: &str) {
    let event = ServerEvent::MemberRemoved {
        pod_id: pod,
        user_id: user,
        reason,
    };
    to_user(state, user, &event);
    to_pod(state, pod, &event);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_put_the_type_first() {
        let id = Uuid::from_u128(1);
        let typing = ServerEvent::Typing {
            channel_id: id,
            user_id: id,
            username: "ava",
        }
        .to_payload();
        assert!(typing.starts_with(TYPING_PREFIX), "{typing}");
        let v: serde_json::Value = serde_json::from_str(
            &ServerEvent::MemberRemoved {
                pod_id: id,
                user_id: id,
                reason: "kick",
            }
            .to_payload(),
        )
        .unwrap();
        assert_eq!(v["type"], "member.removed");
        assert_eq!(v["reason"], "kick");
        let err = ServerEvent::Error {
            code: "bad_request",
            message: "x",
            channel_id: None,
        }
        .to_payload();
        assert!(!err.contains("channel_id"));
    }
}
