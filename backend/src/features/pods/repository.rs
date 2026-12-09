//! DB access for `pods`. Runtime-checked SQL only (`query_as`), every list is
//! keyset-paginated, and per-page extras (reactions, mentions, unread counts)
//! are fetched in one query for the whole page (no N+1).

use chrono::{DateTime, Utc};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::pagination::Cursor;

use super::validate;

/// Max messages counted per channel for unread badges (UI shows `99+`).
pub const UNREAD_CAP: i64 = 100;

fn is_unique_violation(err: &sqlx::Error) -> bool {
    err.as_database_error()
        .and_then(|e| e.code())
        .is_some_and(|c| c == "23505")
}

/// Escape `%`, `_` and `\` for a `LIKE … ESCAPE '\'` pattern.
pub fn like_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

// ------------------------------------------------------------------ pods --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct PodRow {
    pub id: Uuid,
    pub owner_id: Uuid,
    pub name: String,
    pub description: String,
    pub icon_key: Option<String>,
    pub visibility: String,
    pub invite_code: String,
    pub created_at: DateTime<Utc>,
    pub member_count: i64,
    pub my_role: Option<String>,
    pub my_joined_at: Option<DateTime<Utc>>,
}

/// `$1` is the viewer's id. Append `WHERE` / `ORDER BY` / `LIMIT`.
const SELECT_POD: &str = r#"
    SELECT p.id, p.owner_id, p.name, p.description, p.icon_key, p.visibility,
           p.invite_code, p.created_at,
           (SELECT count(*) FROM pod_members pm WHERE pm.pod_id = p.id) AS member_count,
           me.role      AS my_role,
           me.joined_at AS my_joined_at
      FROM pods p
      LEFT JOIN pod_members me ON me.pod_id = p.id AND me.user_id = $1
"#;

pub struct NewPod<'a> {
    pub owner_id: Uuid,
    pub name: &'a str,
    pub description: &'a str,
    pub visibility: &'a str,
}

/// Create a pod, its owner membership and the `general` channel atomically.
/// `Ok(None)` when the owner already owns [`validate::MAX_OWNED_PODS`].
pub async fn create_pod(db: &PgPool, new: NewPod<'_>) -> Result<Option<Uuid>, AppError> {
    let mut tx = db.begin().await?;
    // Serialize this user's pod creations so the cap holds under races.
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR UPDATE")
        .bind(new.owner_id)
        .execute(&mut *tx)
        .await?;
    let owned: i64 = sqlx::query_scalar("SELECT count(*) FROM pods WHERE owner_id = $1")
        .bind(new.owner_id)
        .fetch_one(&mut *tx)
        .await?;
    if owned >= validate::MAX_OWNED_PODS {
        return Ok(None);
    }
    let mut attempt = 0;
    let id: Uuid = loop {
        attempt += 1;
        let res = sqlx::query_scalar(
            "INSERT INTO pods (owner_id, name, description, visibility, invite_code)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT (invite_code) DO NOTHING
             RETURNING id",
        )
        .bind(new.owner_id)
        .bind(new.name)
        .bind(new.description)
        .bind(new.visibility)
        .bind(validate::new_invite_code())
        .fetch_optional(&mut *tx)
        .await?;
        match res {
            Some(id) => break id,
            None if attempt < 5 => continue,
            None => return Err(AppError::conflict("could not allocate an invite code")),
        }
    };
    sqlx::query("INSERT INTO pod_members (pod_id, user_id, role) VALUES ($1, $2, 'owner')")
        .bind(id)
        .bind(new.owner_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO pod_channels (pod_id, name, kind, position) VALUES ($1, 'general', 'text', 0)",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(Some(id))
}

pub async fn pod_by_id(db: &PgPool, viewer: Uuid, id: Uuid) -> Result<Option<PodRow>, AppError> {
    let sql = format!("{SELECT_POD} WHERE p.id = $2");
    Ok(sqlx::query_as(&sql)
        .bind(viewer)
        .bind(id)
        .fetch_optional(db)
        .await?)
}

/// Pods `viewer` belongs to, newest join first. Cursor: `(joined_at, pod id)`.
pub async fn my_pods(
    db: &PgPool,
    viewer: Uuid,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<PodRow>, AppError> {
    let sql = format!(
        "{SELECT_POD}
         WHERE me.user_id IS NOT NULL
           AND ($2::timestamptz IS NULL OR (me.joined_at, p.id) < ($2, $3))
         ORDER BY me.joined_at DESC, p.id DESC
         LIMIT $4"
    );
    Ok(sqlx::query_as(&sql)
        .bind(viewer)
        .bind(cursor.as_ref().map(|c| c.created_at))
        .bind(cursor.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Public pods, newest first, optionally filtered by name substring.
pub async fn discover(
    db: &PgPool,
    viewer: Uuid,
    q: Option<&str>,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<PodRow>, AppError> {
    let sql = format!(
        r"{SELECT_POD}
         WHERE p.visibility = 'public'
           AND ($2::text IS NULL OR p.name ILIKE '%' || $2 || '%' ESCAPE '\')
           AND ($3::timestamptz IS NULL OR (p.created_at, p.id) < ($3, $4))
         ORDER BY p.created_at DESC, p.id DESC
         LIMIT $5"
    );
    Ok(sqlx::query_as(&sql)
        .bind(viewer)
        .bind(q.map(like_escape))
        .bind(cursor.as_ref().map(|c| c.created_at))
        .bind(cursor.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// `(pod_id, unread, mentions)` for `viewer` over the given pods' channels.
pub async fn pod_unread(
    db: &PgPool,
    viewer: Uuid,
    pods: &[Uuid],
) -> Result<Vec<(Uuid, i64, i64)>, AppError> {
    if pods.is_empty() {
        return Ok(Vec::new());
    }
    let sql = format!(
        "SELECT c.pod_id, COALESCE(sum(u.unread), 0)::bigint, COALESCE(sum(u.mentions), 0)::bigint
           FROM pod_channels c
           {UNREAD_LATERAL}
          WHERE c.pod_id = ANY($2)
          GROUP BY c.pod_id"
    );
    Ok(sqlx::query_as(&sql)
        .bind(viewer)
        .bind(pods)
        .fetch_all(db)
        .await?)
}

/// Joins `pod_channels c` to the viewer (`$1`) membership and read state and
/// yields `u.unread` / `u.mentions` per channel (capped at [`UNREAD_CAP`]).
/// Non-members get no row (inner join on membership).
const UNREAD_LATERAL: &str = r#"
    JOIN pod_members me ON me.pod_id = c.pod_id AND me.user_id = $1
    LEFT JOIN pod_read_states rs ON rs.channel_id = c.id AND rs.user_id = $1
    CROSS JOIN LATERAL (
        SELECT count(*) AS unread,
               count(*) FILTER (WHERE EXISTS (
                   SELECT 1 FROM pod_message_mentions mm
                    WHERE mm.message_id = x.id AND mm.user_id = $1)) AS mentions
          FROM (SELECT m.id
                  FROM pod_messages m
                 WHERE m.channel_id = c.id
                   AND m.created_at > GREATEST(me.joined_at, COALESCE(rs.last_read_at, me.joined_at))
                   AND m.author_id <> $1
                   AND m.deleted_at IS NULL
                 ORDER BY m.created_at
                 LIMIT 100) x
    ) u
"#;

pub struct PodPatch<'a> {
    pub name: Option<&'a str>,
    pub description: Option<&'a str>,
    pub visibility: Option<&'a str>,
    pub icon_key: Option<&'a str>,
}

pub async fn update_pod(db: &PgPool, id: Uuid, patch: PodPatch<'_>) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE pods SET name = COALESCE($2, name),
                         description = COALESCE($3, description),
                         visibility = COALESCE($4, visibility),
                         icon_key = COALESCE($5, icon_key)
          WHERE id = $1",
    )
    .bind(id)
    .bind(patch.name)
    .bind(patch.description)
    .bind(patch.visibility)
    .bind(patch.icon_key)
    .execute(db)
    .await?;
    Ok(())
}

/// Delete a pod; returns its icon key (for storage cleanup) if it existed.
pub async fn delete_pod(db: &PgPool, id: Uuid) -> Result<Option<Option<String>>, AppError> {
    Ok(
        sqlx::query_scalar("DELETE FROM pods WHERE id = $1 RETURNING icon_key")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

pub async fn rotate_invite(db: &PgPool, id: Uuid) -> Result<String, AppError> {
    for _ in 0..5 {
        let code = validate::new_invite_code();
        match sqlx::query("UPDATE pods SET invite_code = $2 WHERE id = $1")
            .bind(id)
            .bind(&code)
            .execute(db)
            .await
        {
            Ok(_) => return Ok(code),
            Err(e) if is_unique_violation(&e) => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(AppError::conflict("could not allocate an invite code"))
}

pub async fn pod_by_invite(db: &PgPool, code: &str) -> Result<Option<Uuid>, AppError> {
    Ok(
        sqlx::query_scalar("SELECT id FROM pods WHERE invite_code = $1")
            .bind(code)
            .fetch_optional(db)
            .await?,
    )
}

// --------------------------------------------------------------- members --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Membership {
    pub role: String,
    pub joined_at: DateTime<Utc>,
    pub muted_until: Option<DateTime<Utc>>,
}

pub async fn membership(
    db: &PgPool,
    pod: Uuid,
    user: Uuid,
) -> Result<Option<Membership>, AppError> {
    Ok(sqlx::query_as(
        "SELECT role, joined_at, muted_until FROM pod_members WHERE pod_id = $1 AND user_id = $2",
    )
    .bind(pod)
    .bind(user)
    .fetch_optional(db)
    .await?)
}

pub async fn is_banned(db: &PgPool, pod: Uuid, user: Uuid) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM pod_bans WHERE pod_id = $1 AND user_id = $2)",
    )
    .bind(pod)
    .bind(user)
    .fetch_one(db)
    .await?)
}

/// Add `user` as a member unless banned. Idempotent. Returns false if banned.
pub async fn join(db: &PgPool, pod: Uuid, user: Uuid) -> Result<bool, AppError> {
    let banned = is_banned(db, pod, user).await?;
    if banned {
        return Ok(false);
    }
    // The NOT EXISTS closes the race with a concurrent ban.
    sqlx::query(
        "INSERT INTO pod_members (pod_id, user_id, role)
         SELECT $1, $2, 'member'
          WHERE NOT EXISTS (SELECT 1 FROM pod_bans WHERE pod_id = $1 AND user_id = $2)
         ON CONFLICT (pod_id, user_id) DO NOTHING",
    )
    .bind(pod)
    .bind(user)
    .execute(db)
    .await?;
    Ok(true)
}

/// Remove a non-owner member. Returns whether a row was removed.
pub async fn remove_member(db: &PgPool, pod: Uuid, user: Uuid) -> Result<bool, AppError> {
    Ok(sqlx::query(
        "DELETE FROM pod_members WHERE pod_id = $1 AND user_id = $2 AND role <> 'owner'",
    )
    .bind(pod)
    .bind(user)
    .execute(db)
    .await?
    .rows_affected()
        > 0)
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MemberRow {
    pub user_id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_key: Option<String>,
    pub role: String,
    pub joined_at: DateTime<Utc>,
    pub muted_until: Option<DateTime<Utc>>,
}

/// Members oldest join first. Cursor: `(joined_at, user id)`.
pub async fn members(
    db: &PgPool,
    pod: Uuid,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<MemberRow>, AppError> {
    Ok(sqlx::query_as(
        "SELECT pm.user_id, u.username::text AS username, u.display_name, u.avatar_url, u.avatar_key,
                pm.role, pm.joined_at, pm.muted_until
           FROM pod_members pm
           JOIN users u ON u.id = pm.user_id
          WHERE pm.pod_id = $1
            AND ($2::timestamptz IS NULL OR (pm.joined_at, pm.user_id) > ($2, $3))
          ORDER BY pm.joined_at, pm.user_id
          LIMIT $4",
    )
    .bind(pod)
    .bind(cursor.as_ref().map(|c| c.created_at))
    .bind(cursor.as_ref().map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?)
}

pub async fn member_row(db: &PgPool, pod: Uuid, user: Uuid) -> Result<Option<MemberRow>, AppError> {
    Ok(sqlx::query_as(
        "SELECT pm.user_id, u.username::text AS username, u.display_name, u.avatar_url, u.avatar_key,
                pm.role, pm.joined_at, pm.muted_until
           FROM pod_members pm
           JOIN users u ON u.id = pm.user_id
          WHERE pm.pod_id = $1 AND pm.user_id = $2",
    )
    .bind(pod)
    .bind(user)
    .fetch_optional(db)
    .await?)
}

pub async fn set_role(db: &PgPool, pod: Uuid, user: Uuid, role: &str) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE pod_members SET role = $3 WHERE pod_id = $1 AND user_id = $2 AND role <> 'owner'",
    )
    .bind(pod)
    .bind(user)
    .bind(role)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn set_mute(
    db: &PgPool,
    pod: Uuid,
    user: Uuid,
    minutes: Option<i64>,
) -> Result<(), AppError> {
    sqlx::query(
        "UPDATE pod_members
            SET muted_until = CASE WHEN $3::bigint IS NULL THEN NULL
                                   ELSE now() + make_interval(mins => $3::int) END
          WHERE pod_id = $1 AND user_id = $2",
    )
    .bind(pod)
    .bind(user)
    .bind(minutes)
    .execute(db)
    .await?;
    Ok(())
}

pub async fn user_exists(db: &PgPool, user: Uuid) -> Result<bool, AppError> {
    Ok(
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1)")
            .bind(user)
            .fetch_one(db)
            .await?,
    )
}

/// Ban (or update the reason of an existing ban) and remove the membership.
pub async fn ban(
    db: &PgPool,
    pod: Uuid,
    user: Uuid,
    by: Uuid,
    reason: Option<&str>,
) -> Result<(), AppError> {
    let mut tx: Transaction<'_, Postgres> = db.begin().await?;
    sqlx::query(
        "INSERT INTO pod_bans (pod_id, user_id, banned_by, reason) VALUES ($1, $2, $3, $4)
         ON CONFLICT (pod_id, user_id) DO UPDATE SET reason = EXCLUDED.reason, banned_by = EXCLUDED.banned_by",
    )
    .bind(pod)
    .bind(user)
    .bind(by)
    .bind(reason)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM pod_members WHERE pod_id = $1 AND user_id = $2 AND role <> 'owner'")
        .bind(pod)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn unban(db: &PgPool, pod: Uuid, user: Uuid) -> Result<bool, AppError> {
    Ok(
        sqlx::query("DELETE FROM pod_bans WHERE pod_id = $1 AND user_id = $2")
            .bind(pod)
            .bind(user)
            .execute(db)
            .await?
            .rows_affected()
            > 0,
    )
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct BanRow {
    pub user_id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar_url: Option<String>,
    pub avatar_key: Option<String>,
    pub reason: Option<String>,
    pub banned_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// Bans newest first. Cursor: `(created_at, user id)`.
pub async fn bans(
    db: &PgPool,
    pod: Uuid,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<BanRow>, AppError> {
    Ok(sqlx::query_as(
        "SELECT b.user_id, u.username::text AS username, u.display_name, u.avatar_url, u.avatar_key,
                b.reason, b.banned_by, b.created_at
           FROM pod_bans b
           JOIN users u ON u.id = b.user_id
          WHERE b.pod_id = $1
            AND ($2::timestamptz IS NULL OR (b.created_at, b.user_id) < ($2, $3))
          ORDER BY b.created_at DESC, b.user_id DESC
          LIMIT $4",
    )
    .bind(pod)
    .bind(cursor.as_ref().map(|c| c.created_at))
    .bind(cursor.as_ref().map(|c| c.id))
    .bind(limit + 1)
    .fetch_all(db)
    .await?)
}

/// Pods `user` belongs to (for presence fan-out), bounded.
pub async fn member_pod_ids(db: &PgPool, user: Uuid) -> Result<Vec<Uuid>, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT pod_id FROM pod_members WHERE user_id = $1 ORDER BY joined_at DESC LIMIT 500",
    )
    .bind(user)
    .fetch_all(db)
    .await?)
}

// -------------------------------------------------------------- channels --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChannelRow {
    pub id: Uuid,
    pub pod_id: Uuid,
    pub name: String,
    pub kind: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
}

/// A channel plus the facts access checks need.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct ChannelAccess {
    pub id: Uuid,
    pub pod_id: Uuid,
    pub name: String,
    pub kind: String,
    pub position: i32,
    pub created_at: DateTime<Utc>,
    pub pod_visibility: String,
    pub my_role: Option<String>,
    pub my_muted_until: Option<DateTime<Utc>>,
}

pub async fn channel_access(
    db: &PgPool,
    viewer: Uuid,
    channel: Uuid,
) -> Result<Option<ChannelAccess>, AppError> {
    Ok(sqlx::query_as(
        "SELECT c.id, c.pod_id, c.name, c.kind, c.position, c.created_at,
                p.visibility AS pod_visibility, me.role AS my_role, me.muted_until AS my_muted_until
           FROM pod_channels c
           JOIN pods p ON p.id = c.pod_id
           LEFT JOIN pod_members me ON me.pod_id = c.pod_id AND me.user_id = $1
          WHERE c.id = $2",
    )
    .bind(viewer)
    .bind(channel)
    .fetch_optional(db)
    .await?)
}

pub async fn channels(db: &PgPool, pod: Uuid) -> Result<Vec<ChannelRow>, AppError> {
    Ok(sqlx::query_as(
        "SELECT id, pod_id, name, kind, position, created_at
           FROM pod_channels WHERE pod_id = $1
          ORDER BY position, created_at, id
          LIMIT 50",
    )
    .bind(pod)
    .fetch_all(db)
    .await?)
}

/// `(channel_id, unread, mentions)` for `viewer` in `pod`.
pub async fn channel_unread(
    db: &PgPool,
    viewer: Uuid,
    pod: Uuid,
) -> Result<Vec<(Uuid, i64, i64)>, AppError> {
    let sql = format!(
        "SELECT c.id, u.unread, u.mentions FROM pod_channels c {UNREAD_LATERAL} WHERE c.pod_id = $2"
    );
    Ok(sqlx::query_as(&sql)
        .bind(viewer)
        .bind(pod)
        .fetch_all(db)
        .await?)
}

pub enum ChannelCreate {
    Created(ChannelRow),
    NameTaken,
    TooMany,
}

pub async fn create_channel(
    db: &PgPool,
    pod: Uuid,
    name: &str,
    kind: &str,
) -> Result<ChannelCreate, AppError> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT 1 FROM pods WHERE id = $1 FOR UPDATE")
        .bind(pod)
        .execute(&mut *tx)
        .await?;
    let (count, next): (i64, i32) = sqlx::query_as(
        "SELECT count(*), COALESCE(max(position) + 1, 0) FROM pod_channels WHERE pod_id = $1",
    )
    .bind(pod)
    .fetch_one(&mut *tx)
    .await?;
    if count >= validate::MAX_CHANNELS_PER_POD {
        return Ok(ChannelCreate::TooMany);
    }
    let row = sqlx::query_as(
        "INSERT INTO pod_channels (pod_id, name, kind, position) VALUES ($1, $2, $3, $4)
         RETURNING id, pod_id, name, kind, position, created_at",
    )
    .bind(pod)
    .bind(name)
    .bind(kind)
    .bind(next)
    .fetch_one(&mut *tx)
    .await;
    match row {
        Ok(row) => {
            tx.commit().await?;
            Ok(ChannelCreate::Created(row))
        }
        Err(e) if is_unique_violation(&e) => Ok(ChannelCreate::NameTaken),
        Err(e) => Err(e.into()),
    }
}

/// Rename; `Ok(false)` when the name is taken in this pod.
pub async fn rename_channel(db: &PgPool, id: Uuid, name: &str) -> Result<bool, AppError> {
    match sqlx::query("UPDATE pod_channels SET name = $2 WHERE id = $1")
        .bind(id)
        .bind(name)
        .execute(db)
        .await
    {
        Ok(_) => Ok(true),
        Err(e) if is_unique_violation(&e) => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Delete unless it is the pod's last channel. `Ok(false)` = last channel.
pub async fn delete_channel(db: &PgPool, pod: Uuid, id: Uuid) -> Result<bool, AppError> {
    let mut tx = db.begin().await?;
    sqlx::query("SELECT 1 FROM pods WHERE id = $1 FOR UPDATE")
        .bind(pod)
        .execute(&mut *tx)
        .await?;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM pod_channels WHERE pod_id = $1")
        .bind(pod)
        .fetch_one(&mut *tx)
        .await?;
    if count <= 1 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM pod_channels WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

// -------------------------------------------------------------- messages --

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MessageRow {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub pod_id: Uuid,
    pub author_id: Uuid,
    pub author_username: String,
    pub author_display_name: Option<String>,
    pub author_avatar_url: Option<String>,
    pub author_avatar_key: Option<String>,
    pub body: String,
    pub reply_to_id: Option<Uuid>,
    pub reply_author_username: Option<String>,
    pub reply_body: Option<String>,
    pub reply_deleted_at: Option<DateTime<Utc>>,
    pub client_nonce: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub edited_at: Option<DateTime<Utc>>,
    pub deleted_at: Option<DateTime<Utc>>,
}

const SELECT_MESSAGE: &str = r#"
    SELECT m.id, m.channel_id, c.pod_id, m.author_id,
           u.username::text AS author_username,
           u.display_name   AS author_display_name,
           u.avatar_url     AS author_avatar_url,
           u.avatar_key     AS author_avatar_key,
           m.body, m.reply_to_id,
           ru.username::text AS reply_author_username,
           r.body            AS reply_body,
           r.deleted_at      AS reply_deleted_at,
           m.client_nonce, m.created_at, m.updated_at, m.edited_at, m.deleted_at
      FROM pod_messages m
      JOIN pod_channels c ON c.id = m.channel_id
      JOIN users u ON u.id = m.author_id
      LEFT JOIN pod_messages r ON r.id = m.reply_to_id
      LEFT JOIN users ru ON ru.id = r.author_id
"#;

pub async fn message_by_id(db: &PgPool, id: Uuid) -> Result<Option<MessageRow>, AppError> {
    let sql = format!("{SELECT_MESSAGE} WHERE m.id = $1");
    Ok(sqlx::query_as(&sql).bind(id).fetch_optional(db).await?)
}

/// Newest first. Cursor: `(created_at, id)`.
pub async fn history(
    db: &PgPool,
    channel: Uuid,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<MessageRow>, AppError> {
    let sql = format!(
        "{SELECT_MESSAGE}
         WHERE m.channel_id = $1
           AND ($2::timestamptz IS NULL OR (m.created_at, m.id) < ($2, $3))
         ORDER BY m.created_at DESC, m.id DESC
         LIMIT $4"
    );
    Ok(sqlx::query_as(&sql)
        .bind(channel)
        .bind(cursor.as_ref().map(|c| c.created_at))
        .bind(cursor.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// Messages created or changed after `since`, oldest change first. Cursor:
/// `(updated_at, id)`.
pub async fn changes(
    db: &PgPool,
    channel: Uuid,
    since: DateTime<Utc>,
    cursor: Option<Cursor>,
    limit: i64,
) -> Result<Vec<MessageRow>, AppError> {
    let sql = format!(
        "{SELECT_MESSAGE}
         WHERE m.channel_id = $1
           AND m.updated_at > $2
           AND ($3::timestamptz IS NULL OR (m.updated_at, m.id) > ($3, $4))
         ORDER BY m.updated_at, m.id
         LIMIT $5"
    );
    Ok(sqlx::query_as(&sql)
        .bind(channel)
        .bind(since)
        .bind(cursor.as_ref().map(|c| c.created_at))
        .bind(cursor.as_ref().map(|c| c.id))
        .bind(limit + 1)
        .fetch_all(db)
        .await?)
}

/// `(message_id, emoji, count, viewer_reacted)` for a page of messages, in
/// first-reaction order.
pub async fn reactions_for(
    db: &PgPool,
    ids: &[Uuid],
    viewer: Option<Uuid>,
) -> Result<Vec<(Uuid, String, i64, bool)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT message_id, emoji, count(*), COALESCE(bool_or(user_id = $2), false)
           FROM pod_reactions
          WHERE message_id = ANY($1)
          GROUP BY message_id, emoji
          ORDER BY message_id, min(created_at), emoji",
    )
    .bind(ids)
    .bind(viewer)
    .fetch_all(db)
    .await?)
}

/// `(message_id, user_id, username)` for a page of messages.
pub async fn mentions_for(
    db: &PgPool,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, Uuid, String)>, AppError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_as(
        "SELECT mm.message_id, mm.user_id, u.username::text
           FROM pod_message_mentions mm
           JOIN users u ON u.id = mm.user_id
          WHERE mm.message_id = ANY($1)
          ORDER BY u.username",
    )
    .bind(ids)
    .fetch_all(db)
    .await?)
}

pub struct NewMessage<'a> {
    pub channel_id: Uuid,
    pub pod_id: Uuid,
    pub author_id: Uuid,
    pub body: &'a str,
    pub reply_to_id: Option<Uuid>,
    pub client_nonce: Option<&'a str>,
    /// Lower-cased usernames parsed from the body.
    pub mentions: &'a [String],
}

/// Insert a message and its mentions. Returns `(id, created)`: `created` is
/// false when a message with the same nonce already existed (retry).
pub async fn insert_message(db: &PgPool, new: NewMessage<'_>) -> Result<(Uuid, bool), AppError> {
    let mut tx = db.begin().await?;
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO pod_messages (channel_id, author_id, body, reply_to_id, client_nonce)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (channel_id, author_id, client_nonce) WHERE client_nonce IS NOT NULL DO NOTHING
         RETURNING id",
    )
    .bind(new.channel_id)
    .bind(new.author_id)
    .bind(new.body)
    .bind(new.reply_to_id)
    .bind(new.client_nonce)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(id) = inserted else {
        let existing: Uuid = sqlx::query_scalar(
            "SELECT id FROM pod_messages WHERE channel_id = $1 AND author_id = $2 AND client_nonce = $3",
        )
        .bind(new.channel_id)
        .bind(new.author_id)
        .bind(new.client_nonce)
        .fetch_one(&mut *tx)
        .await?;
        return Ok((existing, false));
    };
    if !new.mentions.is_empty() {
        sqlx::query(
            "INSERT INTO pod_message_mentions (message_id, user_id)
             SELECT $1, pm.user_id
               FROM pod_members pm
               JOIN users u ON u.id = pm.user_id
              WHERE pm.pod_id = $2
                AND lower(u.username::text) = ANY($3)
                AND pm.user_id <> $4
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(new.pod_id)
        .bind(new.mentions)
        .bind(new.author_id)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok((id, true))
}

/// Facts for message-level access checks.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MessageAccess {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub pod_id: Uuid,
    pub author_id: Uuid,
    pub deleted_at: Option<DateTime<Utc>>,
    pub pod_visibility: String,
    pub my_role: Option<String>,
    pub my_muted_until: Option<DateTime<Utc>>,
}

pub async fn message_access(
    db: &PgPool,
    viewer: Uuid,
    id: Uuid,
) -> Result<Option<MessageAccess>, AppError> {
    Ok(sqlx::query_as(
        "SELECT m.id, m.channel_id, c.pod_id, m.author_id, m.deleted_at,
                p.visibility AS pod_visibility, me.role AS my_role, me.muted_until AS my_muted_until
           FROM pod_messages m
           JOIN pod_channels c ON c.id = m.channel_id
           JOIN pods p ON p.id = c.pod_id
           LEFT JOIN pod_members me ON me.pod_id = c.pod_id AND me.user_id = $1
          WHERE m.id = $2",
    )
    .bind(viewer)
    .bind(id)
    .fetch_optional(db)
    .await?)
}

/// `(channel_id, deleted)` of a message, for reply/read validation.
pub async fn message_channel(
    db: &PgPool,
    id: Uuid,
) -> Result<Option<(Uuid, Option<DateTime<Utc>>, DateTime<Utc>)>, AppError> {
    Ok(
        sqlx::query_as("SELECT channel_id, deleted_at, created_at FROM pod_messages WHERE id = $1")
            .bind(id)
            .fetch_optional(db)
            .await?,
    )
}

/// Edit a live message. `Ok(false)` if it is gone or deleted.
pub async fn edit_message(
    db: &PgPool,
    id: Uuid,
    body: &str,
    mentions: &[String],
    pod: Uuid,
    author: Uuid,
) -> Result<bool, AppError> {
    let mut tx = db.begin().await?;
    let n = sqlx::query(
        "UPDATE pod_messages SET body = $2, edited_at = now() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .bind(body)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Ok(false);
    }
    sqlx::query("DELETE FROM pod_message_mentions WHERE message_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if !mentions.is_empty() {
        sqlx::query(
            "INSERT INTO pod_message_mentions (message_id, user_id)
             SELECT $1, pm.user_id
               FROM pod_members pm
               JOIN users u ON u.id = pm.user_id
              WHERE pm.pod_id = $2 AND lower(u.username::text) = ANY($3) AND pm.user_id <> $4
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .bind(pod)
        .bind(mentions)
        .bind(author)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Soft-delete: clear the body, drop reactions and mentions. `Ok(false)` if
/// already deleted.
pub async fn delete_message(db: &PgPool, id: Uuid) -> Result<bool, AppError> {
    let mut tx = db.begin().await?;
    let n = sqlx::query(
        "UPDATE pod_messages SET body = '', deleted_at = now() WHERE id = $1 AND deleted_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Ok(false);
    }
    for sql in [
        "DELETE FROM pod_reactions WHERE message_id = $1",
        "DELETE FROM pod_message_mentions WHERE message_id = $1",
    ] {
        sqlx::query(sql).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(true)
}

/// Add or remove a reaction (idempotent); bumps `updated_at` when it changed
/// so reconnect catch-up sees new counts.
pub async fn set_reaction(
    db: &PgPool,
    message: Uuid,
    user: Uuid,
    emoji: &str,
    add: bool,
) -> Result<(), AppError> {
    let mut tx = db.begin().await?;
    let changed = if add {
        sqlx::query(
            "INSERT INTO pod_reactions (message_id, user_id, emoji) VALUES ($1, $2, $3)
             ON CONFLICT DO NOTHING",
        )
    } else {
        sqlx::query(
            "DELETE FROM pod_reactions WHERE message_id = $1 AND user_id = $2 AND emoji = $3",
        )
    }
    .bind(message)
    .bind(user)
    .bind(emoji)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if changed > 0 {
        sqlx::query("UPDATE pod_messages SET updated_at = now() WHERE id = $1")
            .bind(message)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// Move the read cursor forward only.
pub async fn mark_read(
    db: &PgPool,
    channel: Uuid,
    user: Uuid,
    message: Uuid,
    at: DateTime<Utc>,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO pod_read_states (channel_id, user_id, last_read_at, last_read_message_id)
         VALUES ($1, $2, $3, $4)
         ON CONFLICT (channel_id, user_id) DO UPDATE
            SET last_read_message_id = CASE WHEN EXCLUDED.last_read_at > pod_read_states.last_read_at
                                            THEN EXCLUDED.last_read_message_id
                                            ELSE pod_read_states.last_read_message_id END,
                last_read_at = GREATEST(pod_read_states.last_read_at, EXCLUDED.last_read_at)",
    )
    .bind(channel)
    .bind(user)
    .bind(at)
    .bind(message)
    .execute(db)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn like_patterns_escape_wildcards() {
        assert_eq!(like_escape("50%_off\\"), "50\\%\\_off\\\\");
        assert_eq!(like_escape("plain"), "plain");
    }
}
