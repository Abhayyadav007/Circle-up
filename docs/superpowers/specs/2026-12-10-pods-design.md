# Pods (backend) — design

Branch `feat/30-pods-backend`, migrations `0030`–`0039`. Mobile is a separate task.

## Goals

- Discord-like **pods**: a name, a description, an icon key, public or private, and a rotatable invite code.
- **Roles** owner > admin > member. **Channels** come in two kinds: `text`, and `announcement` (only admins post there).
- **Messages**: text up to 4000 characters, reply-to, edit, delete, reactions from a fixed emoji set, parsed `@username` mentions, unread and mention counts from a per-member read cursor, and keyset-paged history.
- **Moderation**: kick, ban (with unban), and timed mute. A per-user, per-channel send rate limit.
- **Realtime**: WebSocket `GET /api/v1/pods/ws?token=…` with per-channel subscribe/unsubscribe and server push of message created/updated/deleted, reactions, typing and presence. The hub is in-process, behind a trait (`core::realtime::RealtimeHub`) so Redis could replace it. After a reconnect, clients catch up with `GET …/changes?since=`.
- **Mock data**: a std-only pods catalogue shared by the tests and the seeder. The `seed` bin seeds pods, channels, members, messages, reactions and read cursors.

## Non-goals (this branch)

- Voice/video channels, threads, DMs, attachments, embeds, custom emoji.
- Ownership transfer. The owner cannot leave; they can delete the pod. This is a known gap.
- Multi-instance fan-out. The trait allows it; only the in-process hub ships. The rate limiter is also in-process: per instance, approximate under horizontal scaling. That is acceptable for now.
- Push notifications.

## Product calls made here (recorded, not re-opened)

| question | decision |
|---|---|
| Who can edit a message? | Only the **author**. Delete: the author, or an admin/owner of the pod (moderation). |
| Deleting a message | **Soft delete**: the body is cleared, `deleted_at` is set and `updated_at` bumped. A tombstone stays so replies and `changes?since` catch-up see the delete. |
| Who sees the invite code? | Every member (anyone may invite). Only admins/owner can rotate it. Rotating invalidates the old code at once. |
| Public pod, non-member | Can see the pod info, member count and channel list (preview), and join with `POST /pods/{id}/join`. **Cannot read messages** until they join. Private pod, non-member → 404. |
| Banned user | Removed from the pod. `join` (by id or invite) → 403 `banned`. They still see a public pod in discover. |
| Who can moderate whom? | Owner: anyone but themself. Admin: members only (not other admins, not the owner). Only the owner changes roles (`admin` ⇄ `member`). |
| Mute | A member can't post (403) or react until `muted_until`. 1 min to 7 days. Admins cannot be muted by admins; the owner can mute admins. |
| Unread baseline | A new member's read point is their `joined_at`, so old history is not "unread". Unread counts exclude your own and deleted messages, and are **capped at 100** (UI shows `99+`) to bound the query. |
| Reactions | Fixed set: 👍 ❤️ 😂 😮 😢 🎉 🔥 👀. One row per (message, user, emoji). PUT/DELETE are idempotent. Broadcast events carry counts only; each REST read adds `me`. |
| Mentions | `@name` where the name is 3–30 of `[A-Za-z0-9_]`, case-insensitive, unique. A mention only counts when the user is a **member of the pod**. At most 20 per message; the rest are ignored. No mention of yourself. |
| Rate limit | Default 10 messages per 10 s per (user, channel) (`PODS_MSG_RATE_COUNT`, `PODS_MSG_RATE_WINDOW_SECS`). Over the limit → 429 `rate_limited`. Typing events over WS: at most 1 per 3 s per channel per connection, the rest dropped silently. |
| Optimistic send | An optional `client_nonce` (≤ 64 chars). A retry with the same nonce in the same channel returns the original message (200, not a duplicate). |
| Default channel | Creating a pod also creates `general` (text). A pod always keeps at least one channel. |
| Limits | Name 1–50 characters (trimmed, no control chars). Description ≤ 500. Channel name 1–32 of `[a-z0-9-]` (lower-cased, spaces → `-`), unique per pod. ≤ 50 channels per pod. A user may own ≤ 25 pods. Page size 1–50 (default 20). |

## Data model

- `pods(id, owner_id → users CASCADE, name, description, icon_key, visibility ∈ {public,private}, invite_code UNIQUE, created_at, updated_at)`
  - Indexes: `owner_id`; `(created_at DESC, id DESC) WHERE visibility='public'` for discover.
- `pod_members(pod_id, user_id, role ∈ {owner,admin,member}, joined_at, muted_until)`
  - PK `(pod_id, user_id)`. Index `(user_id, joined_at DESC)`. Unique `(pod_id) WHERE role='owner'`.
- `pod_bans(pod_id, user_id, banned_by, reason, created_at)`
  - PK `(pod_id, user_id)`. Indexes `user_id`, `banned_by`.
- `pod_channels(id, pod_id, name, kind ∈ {text,announcement}, position, created_at)`
  - Unique `(pod_id, name)`. Index `(pod_id, position)`.
- `pod_messages(id, channel_id CASCADE, author_id → users CASCADE, body ≤ 4000, reply_to_id → pod_messages SET NULL, client_nonce, created_at, updated_at, edited_at, deleted_at)`
  - Indexes `(channel_id, created_at DESC, id DESC)`, `(channel_id, updated_at, id)` for changes, `author_id`, `reply_to_id`.
  - Unique `(channel_id, author_id, client_nonce) WHERE client_nonce IS NOT NULL`.
- `pod_message_mentions(message_id CASCADE, user_id CASCADE)`: PK, index `user_id`.
- `pod_reactions(message_id CASCADE, user_id CASCADE, emoji, created_at)`: PK `(message_id, user_id, emoji)`, index `user_id`.
- `pod_read_states(channel_id CASCADE, user_id CASCADE, last_read_at, last_read_message_id)`: PK, index `user_id`. It only moves forward (`GREATEST`).

## API (all under `/api/v1`, all authenticated)

| method | path | who | notes |
|---|---|---|---|
| POST | `/pods` | any | create (+ owner membership + `general`) |
| GET | `/pods/mine` | any | my pods, unread + mention totals, keyset by join time |
| GET | `/pods/discover?q=` | any | public pods (name contains `q`), member count, `is_member` |
| GET | `/pods/{id}` | member / public | details; `invite_code` only for members |
| PATCH | `/pods/{id}` | admin | name, description, visibility, icon_key |
| DELETE | `/pods/{id}` | owner | |
| POST | `/pods/{id}/icon-upload` | admin | presigned PUT; key `pods/{id}/icon/<uuid>.<ext>` |
| POST | `/pods/{id}/invite/rotate` | admin | new code |
| POST | `/pods/join` | any | `{invite_code}`; idempotent; banned → 403 |
| POST | `/pods/{id}/join` | any | public only |
| POST | `/pods/{id}/leave` | member | the owner gets 409 |
| GET | `/pods/{id}/members` | member | role, `online`, `muted_until` |
| PATCH | `/pods/{id}/members/{user_id}` | owner | `{role}` |
| POST | `/pods/{id}/members/{user_id}/kick` | admin | |
| POST | `/pods/{id}/members/{user_id}/mute` | admin | `{minutes}` |
| DELETE | `/pods/{id}/members/{user_id}/mute` | admin | |
| GET | `/pods/{id}/bans` | admin | |
| POST | `/pods/{id}/bans` | admin | `{user_id, reason?}` |
| DELETE | `/pods/{id}/bans/{user_id}` | admin | |
| GET | `/pods/{id}/channels` | member / public | `unread_count`, `mention_count` for members |
| POST | `/pods/{id}/channels` | admin | `{name, kind}` |
| PATCH | `/pods/channels/{cid}` | admin | `{name}` |
| DELETE | `/pods/channels/{cid}` | admin | not the last one |
| GET | `/pods/channels/{cid}/messages?cursor=` | member | history, newest first |
| GET | `/pods/channels/{cid}/changes?since=&cursor=` | member | created/edited/deleted after `since`, oldest first |
| POST | `/pods/channels/{cid}/messages` | member | `{body, reply_to_id?, client_nonce?}` |
| POST | `/pods/channels/{cid}/read` | member | `{message_id}` |
| PATCH | `/pods/messages/{mid}` | author | `{body}` |
| DELETE | `/pods/messages/{mid}` | author / admin | soft delete |
| PUT/DELETE | `/pods/messages/{mid}/reactions/{emoji}` | member | idempotent |
| GET | `/pods/ws?token=` | token | WebSocket |

### WebSocket protocol (JSON text frames)

- **Client → server**:
  - `{"type":"subscribe","channel_id"}`
  - `{"type":"unsubscribe","channel_id"}`
  - `{"type":"typing","channel_id"}`
  - `{"type":"ping"}`
- **Server → client**:
  - `ready`
  - `subscribed` / `unsubscribed`
  - `error {code,message}`
  - `pong`
  - `message.created {channel_id,message}`
  - `message.updated {channel_id,message}`
  - `message.deleted {channel_id,message_id}`
  - `reaction.updated {channel_id,message_id,reactions}`
  - `typing {channel_id,user_id,username}`
  - `presence {pod_id,user_id,online}` (sent on subscribed channels' pods)
  - `member.removed {pod_id,user_id,reason}`
  - `resync {channel_id}` (the client fell behind: catch up over REST)
  - `channel.deleted {channel_id}`
- **Rules**:
  - The token is checked at upgrade (401 otherwise). The socket closes with code 4001 when the token expires.
  - Subscribing checks membership.
  - Each connection also listens on its private `user:<id>` topic: a kick or ban removes that pod's subscriptions immediately.
  - ≤ 100 subscriptions per connection. Frames ≤ 8 KiB.
  - Bad JSON or an unknown type → `error`; the connection stays open.

## Edge cases under test

Empty/whitespace/4001-char/unicode bodies and names; emoji outside the set; duplicate joins, reactions and nonce retries; concurrent joins and sends; non-member, someone else's message, admin vs owner hierarchy; kicked or banned user's REST and live socket; deleted reply target and cross-channel reply; deleted channel/pod; announcement channel posting by a member; muted user; rate limit; expired and malformed tokens on REST and WS; invite rotation; private pod 404; read cursor that moves backwards; unread counts excluding own and deleted messages; mention of a non-member; bad cursors and `since`.
