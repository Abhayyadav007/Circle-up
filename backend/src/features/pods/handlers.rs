//! Handlers for `pods`. Every handler loads the caller's membership and asks
//! [`super::policy`] before acting. Visibility rule: a private pod (and
//! everything in it) is 404 to non-members; a public pod is visible (preview)
//! but its messages and members are 403 to non-members.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::core::auth::current_user::CurrentUser;
use crate::core::error::AppError;
use crate::core::pagination::{Cursor, Page, PageParams};
use crate::core::state::AppState;
use crate::core::storage::{build_key, PresignedUpload};

use super::dto::*;
use super::events::{self, ServerEvent};
use super::mentions::parse_mentions;
use super::policy::{self, Role};
use super::repository::{self as repo, ChannelAccess, MessageRow, PodRow};
use super::validate;

const ICON_TYPES: [(&str, &str); 3] = [
    ("image/jpeg", "jpg"),
    ("image/png", "png"),
    ("image/webp", "webp"),
];

// ---------------------------------------------------------------- access --

fn role_of(raw: Option<&str>) -> Option<Role> {
    raw.and_then(Role::parse)
}

/// The pod if `user` may see it at all (member, or public).
async fn visible_pod(state: &AppState, user: Uuid, id: Uuid) -> Result<PodRow, AppError> {
    let pod = repo::pod_by_id(state.db(), user, id)
        .await?
        .ok_or(AppError::NotFound("pod"))?;
    if pod.my_role.is_none() && pod.visibility != "public" {
        return Err(AppError::NotFound("pod"));
    }
    Ok(pod)
}

/// The caller's role in a pod they can see; 403 if not a member.
async fn member_pod(state: &AppState, user: Uuid, id: Uuid) -> Result<(PodRow, Role), AppError> {
    let pod = visible_pod(state, user, id).await?;
    let role = role_of(pod.my_role.as_deref()).ok_or(AppError::Forbidden)?;
    Ok((pod, role))
}

async fn admin_pod(state: &AppState, user: Uuid, id: Uuid) -> Result<(PodRow, Role), AppError> {
    let (pod, role) = member_pod(state, user, id).await?;
    if !role.is_admin() {
        return Err(AppError::Forbidden);
    }
    Ok((pod, role))
}

/// A channel the caller can see; `Err(404)` for private pods they are not in.
async fn visible_channel(
    state: &AppState,
    user: Uuid,
    id: Uuid,
) -> Result<ChannelAccess, AppError> {
    let ch = repo::channel_access(state.db(), user, id)
        .await?
        .ok_or(AppError::NotFound("channel"))?;
    if ch.my_role.is_none() && ch.pod_visibility != "public" {
        return Err(AppError::NotFound("channel"));
    }
    Ok(ch)
}

/// A channel of a pod the caller is a member of, with their role.
pub(crate) async fn member_channel(
    state: &AppState,
    user: Uuid,
    id: Uuid,
) -> Result<(ChannelAccess, Role), AppError> {
    let ch = visible_channel(state, user, id).await?;
    let role = role_of(ch.my_role.as_deref()).ok_or(AppError::Forbidden)?;
    Ok((ch, role))
}

fn page_params(cursor: Option<String>, limit: Option<i64>) -> PageParams {
    PageParams { cursor, limit }
}

// ------------------------------------------------------------------ views --

fn user_ref(
    state: &AppState,
    id: Uuid,
    username: String,
    display_name: Option<String>,
    avatar_key: Option<String>,
    avatar_url: Option<String>,
) -> UserRef {
    UserRef {
        id,
        username,
        display_name,
        avatar_url: avatar_key
            .map(|k| state.storage().get_url(&k))
            .or(avatar_url),
    }
}

fn pod_view(state: &AppState, row: PodRow, unread: (i64, i64)) -> PodDto {
    let is_member = row.my_role.is_some();
    PodDto {
        id: row.id,
        name: row.name,
        description: row.description,
        icon_url: row.icon_key.map(|k| state.storage().get_url(&k)),
        visibility: row.visibility,
        owner_id: row.owner_id,
        member_count: row.member_count,
        my_role: row.my_role,
        is_member,
        invite_code: is_member.then_some(row.invite_code),
        unread_count: unread.0,
        mention_count: unread.1,
        created_at: row.created_at,
    }
}

async fn pod_view_with_unread(
    state: &AppState,
    user: Uuid,
    row: PodRow,
) -> Result<PodDto, AppError> {
    let unread = if row.my_role.is_some() {
        repo::pod_unread(state.db(), user, &[row.id])
            .await?
            .first()
            .map(|(_, u, m)| (*u, *m))
            .unwrap_or_default()
    } else {
        (0, 0)
    };
    Ok(pod_view(state, row, unread))
}

/// Map message rows to DTOs, loading reactions and mentions for the whole
/// page in two queries. `viewer` decides `me` on reactions (None for pushes).
pub(crate) async fn message_views(
    state: &AppState,
    rows: Vec<MessageRow>,
    viewer: Option<Uuid>,
) -> Result<Vec<MessageDto>, AppError> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut reactions: HashMap<Uuid, Vec<ReactionDto>> = HashMap::new();
    for (mid, emoji, count, me) in repo::reactions_for(state.db(), &ids, viewer).await? {
        reactions
            .entry(mid)
            .or_default()
            .push(ReactionDto { emoji, count, me });
    }
    let mut mentions: HashMap<Uuid, Vec<MentionDto>> = HashMap::new();
    for (mid, uid, username) in repo::mentions_for(state.db(), &ids).await? {
        mentions
            .entry(mid)
            .or_default()
            .push(MentionDto { id: uid, username });
    }
    Ok(rows
        .into_iter()
        .map(|r| {
            let reply_to = r.reply_to_id.map(|id| {
                let deleted = r.reply_deleted_at.is_some();
                ReplyRef {
                    id,
                    author_username: r.reply_author_username.clone(),
                    body_preview: if deleted {
                        String::new()
                    } else {
                        preview(r.reply_body.as_deref().unwrap_or_default())
                    },
                    deleted,
                }
            });
            MessageDto {
                id: r.id,
                channel_id: r.channel_id,
                pod_id: r.pod_id,
                author: user_ref(
                    state,
                    r.author_id,
                    r.author_username,
                    r.author_display_name,
                    r.author_avatar_key,
                    r.author_avatar_url,
                ),
                body: r.body,
                reply_to,
                mentions: mentions.remove(&r.id).unwrap_or_default(),
                reactions: reactions.remove(&r.id).unwrap_or_default(),
                client_nonce: r.client_nonce,
                created_at: r.created_at,
                updated_at: r.updated_at,
                edited_at: r.edited_at,
                deleted: r.deleted_at.is_some(),
            }
        })
        .collect())
}

async fn one_message(
    state: &AppState,
    id: Uuid,
    viewer: Option<Uuid>,
) -> Result<MessageDto, AppError> {
    let row = repo::message_by_id(state.db(), id)
        .await?
        .ok_or(AppError::NotFound("message"))?;
    Ok(message_views(state, vec![row], viewer)
        .await?
        .pop()
        .expect("one row in, one view out"))
}

// ------------------------------------------------------------------- pods --

pub async fn create_pod(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<CreatePodRequest>,
) -> Result<(StatusCode, Json<PodDto>), AppError> {
    let name = validate::pod_name(&body.name)?;
    let description = validate::pod_description(body.description.as_deref().unwrap_or_default())?;
    let visibility = body.visibility.unwrap_or(PodVisibility::Public);
    let id = repo::create_pod(
        state.db(),
        repo::NewPod {
            owner_id: user.id,
            name: &name,
            description: &description,
            visibility: visibility.as_str(),
        },
    )
    .await?
    .ok_or_else(|| {
        AppError::conflict(format!(
            "you already own {} pods, the maximum",
            validate::MAX_OWNED_PODS
        ))
    })?;
    let row = visible_pod(&state, user.id, id).await?;
    Ok((StatusCode::CREATED, Json(pod_view(&state, row, (0, 0)))))
}

pub async fn my_pods(
    user: CurrentUser,
    Query(q): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<PodDto>>, AppError> {
    let limit = q.limit();
    let rows = repo::my_pods(state.db(), user.id, q.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, |p| Cursor {
        created_at: p.my_joined_at.unwrap_or(p.created_at),
        id: p.id,
    });
    let ids: Vec<Uuid> = page.items.iter().map(|p| p.id).collect();
    let unread: HashMap<Uuid, (i64, i64)> = repo::pod_unread(state.db(), user.id, &ids)
        .await?
        .into_iter()
        .map(|(id, u, m)| (id, (u, m)))
        .collect();
    Ok(Json(Page {
        items: page
            .items
            .into_iter()
            .map(|p| {
                let counts = unread.get(&p.id).copied().unwrap_or_default();
                pod_view(&state, p, counts)
            })
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

pub async fn discover(
    user: CurrentUser,
    Query(q): Query<DiscoverQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<PodDto>>, AppError> {
    let search = validate::search_query(q.q.as_deref())?;
    let params = page_params(q.cursor, q.limit);
    let limit = params.limit();
    let rows = repo::discover(
        state.db(),
        user.id,
        search.as_deref(),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    let page = Page::build(rows, limit, |p| Cursor {
        created_at: p.created_at,
        id: p.id,
    });
    Ok(Json(Page {
        items: page
            .items
            .into_iter()
            .map(|p| {
                let mut dto = pod_view(&state, p, (0, 0));
                // Discover is a public listing: never include invite codes.
                dto.invite_code = None;
                dto
            })
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

pub async fn get_pod(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<PodDto>, AppError> {
    let row = visible_pod(&state, user.id, id).await?;
    Ok(Json(pod_view_with_unread(&state, user.id, row).await?))
}

pub async fn update_pod(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdatePodRequest>,
) -> Result<Json<PodDto>, AppError> {
    admin_pod(&state, user.id, id).await?;
    let name = body.name.as_deref().map(validate::pod_name).transpose()?;
    let description = body
        .description
        .as_deref()
        .map(validate::pod_description)
        .transpose()?;
    if let Some(key) = &body.icon_key {
        let prefix = format!("pods/{id}/icon/");
        let rest = key.strip_prefix(&prefix).unwrap_or_default();
        let valid = !rest.is_empty()
            && rest.len() <= 64
            && !rest.contains('/')
            && !rest.contains("..")
            && ICON_TYPES
                .iter()
                .any(|(_, ext)| rest.ends_with(&format!(".{ext}")));
        if !valid {
            return Err(AppError::bad_request(
                "icon_key does not belong to this pod",
            ));
        }
    }
    repo::update_pod(
        state.db(),
        id,
        repo::PodPatch {
            name: name.as_deref(),
            description: description.as_deref(),
            visibility: body.visibility.map(|v| v.as_str()),
            icon_key: body.icon_key.as_deref(),
        },
    )
    .await?;
    let row = visible_pod(&state, user.id, id).await?;
    Ok(Json(pod_view_with_unread(&state, user.id, row).await?))
}

pub async fn delete_pod(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let (_, role) = member_pod(&state, user.id, id).await?;
    if role != Role::Owner {
        return Err(AppError::Forbidden);
    }
    if let Some(Some(_)) = repo::delete_pod(state.db(), id).await? {
        let prefix = format!("pods/{id}/");
        if let Err(err) = state.storage().delete_prefix(&prefix).await {
            tracing::warn!(%prefix, %err, "failed to delete pod files");
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn icon_upload(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<IconUploadRequest>,
) -> Result<Json<PresignedUpload>, AppError> {
    admin_pod(&state, user.id, id).await?;
    let ext = ICON_TYPES
        .iter()
        .find(|(ct, _)| *ct == body.content_type)
        .map(|(_, ext)| *ext)
        .ok_or_else(|| AppError::bad_request("content_type must be jpeg, png or webp"))?;
    let key = build_key(&format!("pods/{id}/icon"), ext);
    Ok(Json(
        state
            .storage()
            .presign_upload(&key, &body.content_type)
            .await?,
    ))
}

pub async fn rotate_invite(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<InviteDto>, AppError> {
    admin_pod(&state, user.id, id).await?;
    let invite_code = repo::rotate_invite(state.db(), id).await?;
    Ok(Json(InviteDto { invite_code }))
}

async fn join_pod(state: &AppState, user: Uuid, pod: Uuid) -> Result<PodDto, AppError> {
    if !repo::join(state.db(), pod, user).await? {
        return Err(AppError::Denied("you are banned from this pod".into()));
    }
    let row = visible_pod(state, user, pod).await?;
    pod_view_with_unread(state, user, row).await
}

pub async fn join_by_invite(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<JoinByInviteRequest>,
) -> Result<Json<PodDto>, AppError> {
    let code = validate::invite_code(&body.invite_code).ok_or(AppError::NotFound("invite"))?;
    let pod = repo::pod_by_invite(state.db(), &code)
        .await?
        .ok_or(AppError::NotFound("invite"))?;
    Ok(Json(join_pod(&state, user.id, pod).await?))
}

pub async fn join_public(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<PodDto>, AppError> {
    // Private pods are only joinable by invite (and stay 404 here).
    visible_pod(&state, user.id, id).await?;
    Ok(Json(join_pod(&state, user.id, id).await?))
}

pub async fn leave(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let pod = visible_pod(&state, user.id, id).await?;
    match role_of(pod.my_role.as_deref()) {
        None => Err(AppError::NotFound("membership")),
        Some(Role::Owner) => Err(AppError::conflict(
            "the owner cannot leave; delete the pod instead",
        )),
        Some(_) => {
            repo::remove_member(state.db(), id, user.id).await?;
            events::member_removed(&state, id, user.id, "leave");
            Ok(StatusCode::NO_CONTENT)
        }
    }
}

// --------------------------------------------------------------- members --

pub async fn members(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<MemberDto>>, AppError> {
    member_pod(&state, user.id, id).await?;
    let limit = q.limit();
    let rows = repo::members(state.db(), id, q.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, |m| Cursor {
        created_at: m.joined_at,
        id: m.user_id,
    });
    let ids: Vec<Uuid> = page.items.iter().map(|m| m.user_id).collect();
    let online = state.realtime().online(&ids);
    Ok(Json(Page {
        items: page
            .items
            .into_iter()
            .map(|m| member_view(&state, m, &online))
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

fn member_view(
    state: &AppState,
    m: repo::MemberRow,
    online: &std::collections::HashSet<Uuid>,
) -> MemberDto {
    MemberDto {
        online: online.contains(&m.user_id),
        user: user_ref(
            state,
            m.user_id,
            m.username,
            m.display_name,
            m.avatar_key,
            m.avatar_url,
        ),
        role: m.role,
        joined_at: m.joined_at,
        muted_until: m.muted_until,
    }
}

/// Load the target's role and check `actor` may moderate them. Non-members
/// get `NotFound` unless `allow_non_member` (bans may be pre-emptive).
async fn moderation_target(
    state: &AppState,
    pod: Uuid,
    actor: Uuid,
    actor_role: Role,
    target: Uuid,
    allow_non_member: bool,
) -> Result<Option<Role>, AppError> {
    let target_role = repo::membership(state.db(), pod, target)
        .await?
        .and_then(|m| Role::parse(&m.role));
    let effective = match target_role {
        Some(r) => r,
        None if allow_non_member => Role::Member,
        None => return Err(AppError::NotFound("member")),
    };
    if !policy::can_moderate(actor_role, effective, actor == target) {
        return Err(AppError::Forbidden);
    }
    Ok(target_role)
}

pub async fn set_role(
    user: CurrentUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
    Json(body): Json<RoleRequest>,
) -> Result<Json<MemberDto>, AppError> {
    let (_, role) = member_pod(&state, user.id, id).await?;
    if role != Role::Owner {
        return Err(AppError::Forbidden);
    }
    let new_role = match Role::parse(&body.role) {
        Some(r @ (Role::Admin | Role::Member)) => r,
        _ => return Err(AppError::bad_request("role must be admin or member")),
    };
    let current = repo::membership(state.db(), id, target)
        .await?
        .ok_or(AppError::NotFound("member"))?;
    if current.role == "owner" {
        return Err(AppError::bad_request("the owner's role cannot change"));
    }
    repo::set_role(state.db(), id, target, new_role.as_str()).await?;
    let row = repo::member_row(state.db(), id, target)
        .await?
        .ok_or(AppError::NotFound("member"))?;
    let online = state.realtime().online(&[target]);
    Ok(Json(member_view(&state, row, &online)))
}

pub async fn kick(
    user: CurrentUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let (_, role) = admin_pod(&state, user.id, id).await?;
    moderation_target(&state, id, user.id, role, target, false).await?;
    if !repo::remove_member(state.db(), id, target).await? {
        return Err(AppError::NotFound("member"));
    }
    events::member_removed(&state, id, target, "kick");
    Ok(StatusCode::NO_CONTENT)
}

pub async fn mute(
    user: CurrentUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
    Json(body): Json<MuteRequest>,
) -> Result<Json<MemberDto>, AppError> {
    let (_, role) = admin_pod(&state, user.id, id).await?;
    let minutes = validate::mute_minutes(body.minutes)?;
    moderation_target(&state, id, user.id, role, target, false).await?;
    repo::set_mute(state.db(), id, target, Some(minutes)).await?;
    let row = repo::member_row(state.db(), id, target)
        .await?
        .ok_or(AppError::NotFound("member"))?;
    let online = state.realtime().online(&[target]);
    Ok(Json(member_view(&state, row, &online)))
}

pub async fn unmute(
    user: CurrentUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let (_, role) = admin_pod(&state, user.id, id).await?;
    moderation_target(&state, id, user.id, role, target, false).await?;
    repo::set_mute(state.db(), id, target, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn list_bans(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(q): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<BanDto>>, AppError> {
    admin_pod(&state, user.id, id).await?;
    let limit = q.limit();
    let rows = repo::bans(state.db(), id, q.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, |b| Cursor {
        created_at: b.created_at,
        id: b.user_id,
    });
    Ok(Json(Page {
        items: page
            .items
            .into_iter()
            .map(|b| BanDto {
                user: user_ref(
                    &state,
                    b.user_id,
                    b.username,
                    b.display_name,
                    b.avatar_key,
                    b.avatar_url,
                ),
                reason: b.reason,
                banned_by: b.banned_by,
                created_at: b.created_at,
            })
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

pub async fn ban(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<BanRequest>,
) -> Result<StatusCode, AppError> {
    let (_, role) = admin_pod(&state, user.id, id).await?;
    let reason = validate::reason(body.reason.as_deref())?;
    if !repo::user_exists(state.db(), body.user_id).await? {
        return Err(AppError::NotFound("user"));
    }
    moderation_target(&state, id, user.id, role, body.user_id, true).await?;
    repo::ban(state.db(), id, body.user_id, user.id, reason.as_deref()).await?;
    events::member_removed(&state, id, body.user_id, "ban");
    Ok(StatusCode::CREATED)
}

pub async fn unban(
    user: CurrentUser,
    Path((id, target)): Path<(Uuid, Uuid)>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    admin_pod(&state, user.id, id).await?;
    if !repo::unban(state.db(), id, target).await? {
        return Err(AppError::NotFound("ban"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// -------------------------------------------------------------- channels --

pub async fn list_channels(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ChannelList>, AppError> {
    let pod = visible_pod(&state, user.id, id).await?;
    let rows = repo::channels(state.db(), id).await?;
    let unread: HashMap<Uuid, (i64, i64)> = if pod.my_role.is_some() {
        repo::channel_unread(state.db(), user.id, id)
            .await?
            .into_iter()
            .map(|(c, u, m)| (c, (u, m)))
            .collect()
    } else {
        HashMap::new()
    };
    Ok(Json(ChannelList {
        items: rows
            .into_iter()
            .map(|c| {
                let (unread_count, mention_count) = unread.get(&c.id).copied().unwrap_or_default();
                ChannelDto {
                    id: c.id,
                    pod_id: c.pod_id,
                    name: c.name,
                    kind: c.kind,
                    position: c.position,
                    unread_count,
                    mention_count,
                    created_at: c.created_at,
                }
            })
            .collect(),
        next_cursor: None,
    }))
}

fn channel_view(c: repo::ChannelRow) -> ChannelDto {
    ChannelDto {
        id: c.id,
        pod_id: c.pod_id,
        name: c.name,
        kind: c.kind,
        position: c.position,
        unread_count: 0,
        mention_count: 0,
        created_at: c.created_at,
    }
}

pub async fn create_channel(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateChannelRequest>,
) -> Result<(StatusCode, Json<ChannelDto>), AppError> {
    admin_pod(&state, user.id, id).await?;
    let name = validate::channel_name(&body.name)?;
    let kind = body.kind.unwrap_or(ChannelKind::Text);
    match repo::create_channel(state.db(), id, &name, kind.as_str()).await? {
        repo::ChannelCreate::Created(c) => Ok((StatusCode::CREATED, Json(channel_view(c)))),
        repo::ChannelCreate::NameTaken => {
            Err(AppError::conflict("a channel with that name exists"))
        }
        repo::ChannelCreate::TooMany => Err(AppError::conflict(format!(
            "a pod can have at most {} channels",
            validate::MAX_CHANNELS_PER_POD
        ))),
    }
}

pub async fn rename_channel(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<RenameChannelRequest>,
) -> Result<Json<ChannelDto>, AppError> {
    let (ch, role) = member_channel(&state, user.id, cid).await?;
    if !role.is_admin() {
        return Err(AppError::Forbidden);
    }
    let name = validate::channel_name(&body.name)?;
    if !repo::rename_channel(state.db(), cid, &name).await? {
        return Err(AppError::conflict("a channel with that name exists"));
    }
    Ok(Json(ChannelDto {
        id: ch.id,
        pod_id: ch.pod_id,
        name,
        kind: ch.kind,
        position: ch.position,
        unread_count: 0,
        mention_count: 0,
        created_at: ch.created_at,
    }))
}

pub async fn delete_channel(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let (ch, role) = member_channel(&state, user.id, cid).await?;
    if !role.is_admin() {
        return Err(AppError::Forbidden);
    }
    if !repo::delete_channel(state.db(), ch.pod_id, cid).await? {
        return Err(AppError::conflict("a pod must keep at least one channel"));
    }
    events::to_channel(
        &state,
        cid,
        &ServerEvent::ChannelDeleted { channel_id: cid },
    );
    Ok(StatusCode::NO_CONTENT)
}

// -------------------------------------------------------------- messages --

pub async fn history(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    Query(q): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<MessageDto>>, AppError> {
    member_channel(&state, user.id, cid).await?;
    let limit = q.limit();
    let rows = repo::history(state.db(), cid, q.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, |m| Cursor {
        created_at: m.created_at,
        id: m.id,
    });
    Ok(Json(Page {
        items: message_views(&state, page.items, Some(user.id)).await?,
        next_cursor: page.next_cursor,
    }))
}

pub async fn changes(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    Query(q): Query<ChangesQuery>,
    State(state): State<AppState>,
) -> Result<Json<Page<MessageDto>>, AppError> {
    let since: DateTime<Utc> = q
        .since
        .as_deref()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map(|d| d.with_timezone(&Utc))
        .ok_or_else(|| AppError::bad_request("since must be an RFC 3339 timestamp"))?;
    member_channel(&state, user.id, cid).await?;
    let params = page_params(q.cursor, q.limit);
    let limit = params.limit();
    let rows = repo::changes(state.db(), cid, since, params.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, |m| Cursor {
        created_at: m.updated_at,
        id: m.id,
    });
    Ok(Json(Page {
        items: message_views(&state, page.items, Some(user.id)).await?,
        next_cursor: page.next_cursor,
    }))
}

pub async fn send_message(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<SendMessageRequest>,
) -> Result<(StatusCode, Json<MessageDto>), AppError> {
    let text = validate::message_body(&body.body)?;
    let nonce = validate::client_nonce(body.client_nonce.as_deref())?;
    let (ch, role) = member_channel(&state, user.id, cid).await?;
    policy::check_can_post(role, &ch.kind, ch.my_muted_until, Utc::now())?;
    if let Some(parent) = body.reply_to_id {
        match repo::message_channel(state.db(), parent).await? {
            Some((pc, None, _)) if pc == cid => {}
            Some((pc, Some(_), _)) if pc == cid => {
                return Err(AppError::bad_request("cannot reply to a deleted message"))
            }
            _ => {
                return Err(AppError::bad_request(
                    "reply_to_id must be a message in this channel",
                ))
            }
        }
    }
    if state.pod_message_limiter().check(&(user.id, cid)).is_err() {
        return Err(AppError::TooManyRequests(
            "you are sending messages too fast; slow down".into(),
        ));
    }
    let mentions = parse_mentions(&text);
    let (id, created) = repo::insert_message(
        state.db(),
        repo::NewMessage {
            channel_id: cid,
            pod_id: ch.pod_id,
            author_id: user.id,
            body: &text,
            reply_to_id: body.reply_to_id,
            client_nonce: nonce.as_deref(),
            mentions: &mentions,
        },
    )
    .await?;
    let dto = one_message(&state, id, Some(user.id)).await?;
    if !created {
        return Ok((StatusCode::OK, Json(dto)));
    }
    events::to_channel(
        &state,
        cid,
        &ServerEvent::MessageCreated {
            channel_id: cid,
            message: &dto,
        },
    );
    Ok((StatusCode::CREATED, Json(dto)))
}

/// A live (not deleted) message in a pod the caller belongs to.
async fn member_message(
    state: &AppState,
    user: Uuid,
    id: Uuid,
) -> Result<(repo::MessageAccess, Role), AppError> {
    let m = repo::message_access(state.db(), user, id)
        .await?
        .ok_or(AppError::NotFound("message"))?;
    let role = role_of(m.my_role.as_deref());
    if role.is_none() && m.pod_visibility != "public" {
        return Err(AppError::NotFound("message"));
    }
    let role = role.ok_or(AppError::Forbidden)?;
    if m.deleted_at.is_some() {
        return Err(AppError::NotFound("message"));
    }
    Ok((m, role))
}

pub async fn edit_message(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<EditMessageRequest>,
) -> Result<Json<MessageDto>, AppError> {
    let (m, _) = member_message(&state, user.id, id).await?;
    if !policy::can_edit_message(user.id, m.author_id) {
        return Err(AppError::Forbidden);
    }
    let text = validate::message_body(&body.body)?;
    let mentions = parse_mentions(&text);
    if !repo::edit_message(state.db(), id, &text, &mentions, m.pod_id, user.id).await? {
        return Err(AppError::NotFound("message"));
    }
    let pushed = one_message(&state, id, None).await?;
    events::to_channel(
        &state,
        m.channel_id,
        &ServerEvent::MessageUpdated {
            channel_id: m.channel_id,
            message: &pushed,
        },
    );
    Ok(Json(one_message(&state, id, Some(user.id)).await?))
}

pub async fn delete_message(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let (m, role) = member_message(&state, user.id, id).await?;
    if !policy::can_delete_message(user.id, role, m.author_id) {
        return Err(AppError::Forbidden);
    }
    if !repo::delete_message(state.db(), id).await? {
        return Err(AppError::NotFound("message"));
    }
    events::to_channel(
        &state,
        m.channel_id,
        &ServerEvent::MessageDeleted {
            channel_id: m.channel_id,
            message_id: id,
        },
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn react(
    state: &AppState,
    user: Uuid,
    id: Uuid,
    emoji: &str,
    add: bool,
) -> Result<Json<ReactionsDto>, AppError> {
    if !validate::is_allowed_emoji(emoji) {
        return Err(AppError::bad_request(format!(
            "emoji must be one of {}",
            validate::EMOJIS.join(" ")
        )));
    }
    let (m, _) = member_message(state, user, id).await?;
    policy::check_not_muted(m.my_muted_until, Utc::now())?;
    repo::set_reaction(state.db(), id, user, emoji, add).await?;
    let rows = repo::reactions_for(state.db(), &[id], Some(user)).await?;
    let reactions: Vec<ReactionDto> = rows
        .into_iter()
        .map(|(_, emoji, count, me)| ReactionDto { emoji, count, me })
        .collect();
    let pushed: Vec<ReactionDto> = reactions
        .iter()
        .cloned()
        .map(|r| ReactionDto { me: false, ..r })
        .collect();
    events::to_channel(
        state,
        m.channel_id,
        &ServerEvent::ReactionUpdated {
            channel_id: m.channel_id,
            message_id: id,
            reactions: &pushed,
        },
    );
    Ok(Json(ReactionsDto {
        message_id: id,
        reactions,
    }))
}

pub async fn add_reaction(
    user: CurrentUser,
    Path((id, emoji)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<Json<ReactionsDto>, AppError> {
    react(&state, user.id, id, &emoji, true).await
}

pub async fn remove_reaction(
    user: CurrentUser,
    Path((id, emoji)): Path<(Uuid, String)>,
    State(state): State<AppState>,
) -> Result<Json<ReactionsDto>, AppError> {
    react(&state, user.id, id, &emoji, false).await
}

pub async fn mark_read(
    user: CurrentUser,
    Path(cid): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<ReadRequest>,
) -> Result<StatusCode, AppError> {
    member_channel(&state, user.id, cid).await?;
    let at = match repo::message_channel(state.db(), body.message_id).await? {
        Some((ch, _, created_at)) if ch == cid => created_at,
        _ => {
            return Err(AppError::bad_request(
                "message_id must be a message in this channel",
            ))
        }
    };
    repo::mark_read(state.db(), cid, user.id, body.message_id, at).await?;
    Ok(StatusCode::NO_CONTENT)
}
