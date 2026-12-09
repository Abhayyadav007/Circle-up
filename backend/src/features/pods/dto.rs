//! Wire contract for `pods`. Mirror in `mobile/src/features/pods/api`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PodVisibility {
    Public,
    Private,
}

impl PodVisibility {
    pub fn as_str(self) -> &'static str {
        match self {
            PodVisibility::Public => "public",
            PodVisibility::Private => "private",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelKind {
    Text,
    Announcement,
}

impl ChannelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ChannelKind::Text => "text",
            ChannelKind::Announcement => "announcement",
        }
    }
}

// ------------------------------------------------------------- requests --

#[derive(Debug, Deserialize)]
pub struct CreatePodRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub visibility: Option<PodVisibility>,
}

#[derive(Debug, Deserialize)]
pub struct UpdatePodRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub visibility: Option<PodVisibility>,
    /// A key from `POST /pods/{id}/icon-upload`.
    #[serde(default)]
    pub icon_key: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct IconUploadRequest {
    pub content_type: String,
}

#[derive(Debug, Deserialize)]
pub struct JoinByInviteRequest {
    pub invite_code: String,
}

#[derive(Debug, Deserialize)]
pub struct DiscoverQuery {
    #[serde(default)]
    pub q: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct CreateChannelRequest {
    pub name: String,
    #[serde(default)]
    pub kind: Option<ChannelKind>,
}

#[derive(Debug, Deserialize)]
pub struct RenameChannelRequest {
    pub name: String,
}

#[derive(Debug, Deserialize)]
pub struct SendMessageRequest {
    pub body: String,
    #[serde(default)]
    pub reply_to_id: Option<Uuid>,
    #[serde(default)]
    pub client_nonce: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct EditMessageRequest {
    pub body: String,
}

#[derive(Debug, Deserialize)]
pub struct ChangesQuery {
    /// RFC 3339 timestamp: return messages created/edited/deleted after it.
    #[serde(default)]
    pub since: Option<String>,
    #[serde(default)]
    pub cursor: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct ReadRequest {
    pub message_id: Uuid,
}

#[derive(Debug, Deserialize)]
pub struct RoleRequest {
    pub role: String,
}

#[derive(Debug, Deserialize)]
pub struct BanRequest {
    pub user_id: Uuid,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct MuteRequest {
    pub minutes: i64,
}

// ------------------------------------------------------------ responses --

#[derive(Debug, Clone, Serialize)]
pub struct UserRef {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct PodDto {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    pub icon_url: Option<String>,
    pub visibility: String,
    pub owner_id: Uuid,
    pub member_count: i64,
    /// `None` when the caller is not a member.
    pub my_role: Option<String>,
    pub is_member: bool,
    /// Only for members.
    pub invite_code: Option<String>,
    /// Unread messages across the pod's channels (each channel capped at 100).
    pub unread_count: i64,
    pub mention_count: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct InviteDto {
    pub invite_code: String,
}

#[derive(Debug, Serialize)]
pub struct ChannelDto {
    pub id: Uuid,
    pub pod_id: Uuid,
    pub name: String,
    pub kind: String,
    pub position: i32,
    /// Capped at 100; 0 for non-members.
    pub unread_count: i64,
    pub mention_count: i64,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct ChannelList {
    pub items: Vec<ChannelDto>,
    /// Always `null`: a pod has at most 50 channels, returned in one page.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct MemberDto {
    pub user: UserRef,
    pub role: String,
    pub joined_at: DateTime<Utc>,
    pub muted_until: Option<DateTime<Utc>>,
    /// Has at least one open realtime connection.
    pub online: bool,
}

#[derive(Debug, Serialize)]
pub struct BanDto {
    pub user: UserRef,
    pub reason: Option<String>,
    pub banned_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ReactionDto {
    pub emoji: String,
    pub count: i64,
    /// Whether the caller reacted. Always `false` in realtime pushes.
    pub me: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MentionDto {
    pub id: Uuid,
    pub username: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReplyRef {
    pub id: Uuid,
    pub author_username: Option<String>,
    /// First 100 characters; empty when the parent was deleted.
    pub body_preview: String,
    pub deleted: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MessageDto {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub pod_id: Uuid,
    pub author: UserRef,
    /// Empty when deleted.
    pub body: String,
    pub reply_to: Option<ReplyRef>,
    pub mentions: Vec<MentionDto>,
    pub reactions: Vec<ReactionDto>,
    pub client_nonce: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted: bool,
}

#[derive(Debug, Serialize)]
pub struct ReactionsDto {
    pub message_id: Uuid,
    pub reactions: Vec<ReactionDto>,
}

/// Characters of the parent shown in a reply preview.
pub const REPLY_PREVIEW_CHARS: usize = 100;

pub fn preview(body: &str) -> String {
    body.chars().take(REPLY_PREVIEW_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_cut_on_characters_not_bytes() {
        assert_eq!(preview("short"), "short");
        let long = "é".repeat(150);
        assert_eq!(preview(&long).chars().count(), 100);
        assert_eq!(preview(""), "");
    }

    #[test]
    fn enums_use_lowercase_wire_names() {
        assert_eq!(
            serde_json::to_value(ChannelKind::Announcement).unwrap(),
            "announcement"
        );
        assert_eq!(PodVisibility::Private.as_str(), "private");
        assert!(serde_json::from_str::<PodVisibility>("\"secret\"").is_err());
    }
}
