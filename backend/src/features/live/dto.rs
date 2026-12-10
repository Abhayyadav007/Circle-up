//! Request/response shapes for the live slice.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::repository::{ChatRow, StreamRow};

#[derive(Debug, Deserialize)]
pub struct CreateStreamRequest {
    pub title: String,
}

#[derive(Debug, Serialize)]
pub struct PersonDto {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StreamDto {
    pub id: Uuid,
    pub title: String,
    pub status: String,
    pub owner: PersonDto,
    pub started_at: DateTime<Utc>,
    pub ended_at: Option<DateTime<Utc>>,
    /// HLS playlist; `null` until the first chunk arrives.
    pub playback_url: Option<String>,
    pub viewer_count: i64,
    /// The recording, once the stream ended with at least one chunk.
    pub vod_video_id: Option<Uuid>,
}

impl StreamDto {
    pub fn from_row(row: StreamRow, playback_url: impl Fn(Uuid) -> String) -> Self {
        StreamDto {
            playback_url: row.last_seq.map(|_| playback_url(row.id)),
            id: row.id,
            title: row.title,
            status: row.status,
            owner: PersonDto {
                id: row.owner_id,
                username: row.owner_username,
                display_name: row.owner_display_name,
            },
            started_at: row.started_at,
            ended_at: row.ended_at,
            viewer_count: row.viewer_count,
            vod_video_id: row.vod_video_id,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ViewerCount {
    pub viewer_count: i64,
}

#[derive(Debug, Deserialize)]
pub struct SendChatRequest {
    pub body: String,
}

#[derive(Debug, Serialize)]
pub struct ChatMessageDto {
    pub id: i64,
    pub body: String,
    pub created_at: DateTime<Utc>,
    pub author: PersonDto,
}

impl From<ChatRow> for ChatMessageDto {
    fn from(r: ChatRow) -> Self {
        ChatMessageDto {
            id: r.id,
            body: r.body,
            created_at: r.created_at,
            author: PersonDto {
                id: r.author_id,
                username: r.author_username,
                display_name: r.author_display_name,
            },
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct ChatQuery {
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

pub const CHAT_DEFAULT_LIMIT: i64 = 50;
pub const CHAT_MAX_LIMIT: i64 = 100;

impl ChatQuery {
    pub fn limit(&self) -> i64 {
        self.limit
            .unwrap_or(CHAT_DEFAULT_LIMIT)
            .clamp(1, CHAT_MAX_LIMIT)
    }

    /// The last message id the client has seen.
    pub fn after(&self) -> Result<Option<i64>, crate::core::error::AppError> {
        self.cursor
            .as_deref()
            .map(|c| {
                c.parse::<i64>()
                    .ok()
                    .filter(|n| *n >= 0)
                    .ok_or_else(|| crate::core::error::AppError::bad_request("invalid cursor"))
            })
            .transpose()
    }
}

/// Chat page: oldest first; poll again with `next_cursor`.
#[derive(Debug, Serialize)]
pub struct ChatPage {
    pub items: Vec<ChatMessageDto>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MuteRequest {
    pub user_id: Uuid,
}

#[derive(Debug, Default, Deserialize)]
pub struct ReportRequest {
    #[serde(default)]
    pub reason: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(cursor: Option<&str>, limit: Option<i64>) -> ChatQuery {
        ChatQuery {
            cursor: cursor.map(str::to_string),
            limit,
        }
    }

    #[test]
    fn chat_limit_defaults_and_clamps() {
        assert_eq!(q(None, None).limit(), 50);
        assert_eq!(q(None, Some(0)).limit(), 1);
        assert_eq!(q(None, Some(1000)).limit(), 100);
    }

    #[test]
    fn chat_cursor_is_a_non_negative_message_id() {
        assert_eq!(q(None, None).after().unwrap(), None);
        assert_eq!(q(Some("42"), None).after().unwrap(), Some(42));
        for bad in ["-1", "x", "", "1.5"] {
            assert!(q(Some(bad), None).after().is_err(), "{bad}");
        }
    }
}
