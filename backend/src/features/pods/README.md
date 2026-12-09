# feature: pods

**Responsibility:** Discord-like communities.
- **Pods**: public/private, icon key, rotatable invite code.
- **Roles**: owner > admin > member.
- **Channels**: `text` or `announcement` (only admins post in announcements).
- **Messages**: ≤ 4000 chars, reply-to, edit by the author, soft delete by the author or an admin, reactions from a fixed emoji set, `@username` mentions.
- **Unread and mention counts** come from a forward-only read cursor.
- **Moderation**: kick, ban/unban, timed mute.
- **Rate limit**: per user, per channel.
- **Realtime**: the WebSocket at `/pods/ws`, on top of `core::realtime`.

Design and product decisions: `docs/superpowers/specs/2026-12-10-pods-design.md`.

| file            | holds                                                                 |
|-----------------|-----------------------------------------------------------------------|
| `routes.rs`     | route table (below)                                                   |
| `handlers.rs`   | access checks (404 private / 403 non-member), orchestration, row→DTO   |
| `ws.rs`         | WebSocket connection loop, subscriptions, typing, presence, expiry    |
| `events.rs`     | `ServerEvent` (every pushed frame) + publish helpers                  |
| `policy.rs`     | role hierarchy, who may post/moderate/edit/delete (pure)              |
| `validate.rs`   | input bounds, emoji set, invite codes (pure)                          |
| `mentions.rs`   | `@username` parsing (pure)                                            |
| `dto.rs`        | wire types                                                            |
| `repository.rs` | all SQL; keyset pagination; page-level reaction/mention/unread loads  |

## Access rule

- A **private** pod, and everything in it, is **404** to non-members.
- A **public** pod's details and channel list are visible to any signed-in user. Its messages, members and the WebSocket subscription are **403** until they join.
- Banned users are removed and get **403** on join.

## Endpoints (`/api/v1`, all authenticated)

| method | path | who |
|---|---|---|
| POST | `/pods` | anyone (≤ 25 owned) |
| GET | `/pods/mine`, `/pods/discover?q=` | anyone |
| GET / PATCH / DELETE | `/pods/{id}` | visible / admin / owner |
| POST | `/pods/{id}/icon-upload` | admin |
| POST | `/pods/{id}/invite/rotate` | admin |
| POST | `/pods/join` `{invite_code}` | anyone |
| POST | `/pods/{id}/join` | anyone, public pods only |
| POST | `/pods/{id}/leave` | member (not the owner) |
| GET | `/pods/{id}/members` | member |
| PATCH | `/pods/{id}/members/{user_id}` `{role}` | owner |
| POST | `/pods/{id}/members/{user_id}/kick` | admin |
| POST / DELETE | `/pods/{id}/members/{user_id}/mute` | admin |
| GET / POST | `/pods/{id}/bans` | admin |
| DELETE | `/pods/{id}/bans/{user_id}` | admin |
| GET / POST | `/pods/{id}/channels` | visible / admin |
| PATCH / DELETE | `/pods/channels/{cid}` | admin |
| GET / POST | `/pods/channels/{cid}/messages` | member |
| GET | `/pods/channels/{cid}/changes?since=` | member |
| POST | `/pods/channels/{cid}/read` `{message_id}` | member |
| PATCH / DELETE | `/pods/messages/{mid}` | author / author or admin |
| PUT / DELETE | `/pods/messages/{mid}/reactions/{emoji}` | member (not muted) |
| GET | `/pods/ws?token=<access token>` | WebSocket |

Lists return `{ items, next_cursor }`; `limit` is 1–50 (default 20).

## Realtime

**Client → server** (JSON text frames, ≤ 8 KiB):
- `subscribe` / `unsubscribe` `{channel_id}`
- `typing` `{channel_id}`
- `ping`

**Server → client**:
- `ready`, `subscribed`, `unsubscribed`, `pong`
- `error {code, message, channel_id?}`
- `message.created`, `message.updated`, `message.deleted`
- `reaction.updated` (counts only; `me` is always false in pushes)
- `typing` (never echoed to its sender, throttled to 1 per 3 s)
- `presence {pod_id, user_id, online}` (pods of your subscribed channels)
- `member.removed {pod_id, user_id, reason}`. On your own kick/ban, the socket drops that pod's subscriptions before forwarding it.
- `channel.deleted`
- `resync {channel_id}`: you fell behind; catch up with `GET …/changes?since=`.

**Connection rules**:
- The socket closes with code **4001** when the access token expires. Reconnect with a fresh token, then call `changes?since=<last updated_at seen>`.
- Hub: `AppState::realtime()` is an `Arc<dyn RealtimeHub>`, in-process by default. A Redis/NATS implementation can replace it for multiple instances.
- The send rate limiter (`PODS_MSG_RATE_COUNT` per `PODS_MSG_RATE_WINDOW_SECS`, default 10 per 10 s) is also per instance.

## Tests

```sh
set -a; . ./.env; set +a          # DATABASE_URL = your test DB (never echo it)
export CARGO_TARGET_DIR=~/.cache/circleup-target
cargo test --lib features::pods core::realtime core::rate_limit   # unit
cargo test --test pods                                            # REST e2e
cargo test --test pods_ws                                         # real WebSocket client e2e
cargo test --test e2e_seed                                        # seeder incl. pods
```

**Mock data**:
- `tests/common/pods_catalog.rs` (std-only, shared with `src/bin/seed.rs`): mock pods, channels and chat lines.
- `tests/common/pods.rs`: API helpers, `serve()` for socket tests, and `PodWorld`, a populated community.

**Frontend mirror:** `mobile/src/features/pods` (separate task).
