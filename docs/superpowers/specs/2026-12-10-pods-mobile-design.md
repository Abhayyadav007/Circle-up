# Pods (mobile) — design

Date: 2026-12-10. Branch `feat/31-pods-mobile`. Backend partner doc:
`docs/superpowers/specs/2026-12-10-pods-design.md` (worktree `pods-be`). **That doc is the
source of truth for the API table, DTO field names and error shapes; this doc only records
the client-side design and is reconciled against it (see "Contract" below).**

## Goals
- Replace the Pods tab placeholder with: my pods list, discover public pods, create pod,
  join by invite code, pod screen (channels), realtime chat, members, admin settings.
- Chat: WebSocket realtime with reconnect + REST catch-up, optimistic send with retry,
  keyset pagination of history, reactions, reply-to, edit/delete, mentions highlighting,
  typing indicator, unread badges.

## Non-goals
- Voice/video channels, threads, file attachments, push notifications, E2E encryption.
- A native dependency (none needed: RN's built-in `WebSocket`).

## Architecture (feature folder `mobile/src/features/pods`)
| file | role |
|------|------|
| `api/podsApi.ts` | every REST call (mirrors backend DTOs) |
| `api/types.ts` | wire types |
| `realtime/socket.ts` | `PodsSocket`: connect, auth token in query, subscribe/unsubscribe per channel, heartbeat, exponential-backoff reconnect with jitter, event emitter. WebSocket constructor is injectable for tests |
| `realtime/backoff.ts` | pure backoff schedule |
| `chat/messageList.ts` | pure reducers: merge/dedupe by id, optimistic pending by `client_id`, edit/delete/reaction apply, ordering |
| `chat/mentions.ts` | pure `@username` tokenizer for rendering |
| `hooks/*` | TanStack Query hooks (`usePods`, `useDiscover`, `usePod`, `useChannelChat`, `useMembers`, mutations) |
| `screens/*`, `components/*` | UI |

Chat state lives in a per-channel store (`useChannelChat`): history from REST (newest page
first, older pages by cursor), live events from the socket applied through the pure
reducers; on (re)connect it catches up with the REST `since` call and merges (dedupe by id).
Optimistic send: a pending message with a client-generated `client_id` is shown immediately,
replaced when the server echo/response arrives (matched by `client_id` or id), flagged
`failed` with Retry/Remove if the request fails.

## Product calls (from the brief; not re-opened)
Roles owner/admin/member; channels text + announcement (admin-post-only: composer hidden
for members); message ≤ 4000 chars; edit/delete by author or admin; reactions from a fixed
emoji set; unread via read cursor (mark read when channel opened/scrolled to bottom);
moderation kick/ban/mute (admin UI in members screen); per-channel rate limit (429 shown as
"Slow down" toast and message kept as failed/retryable).

## Client decisions (mine)
- Composer limits to 4000 chars client-side and disables Send for blank/whitespace.
- Backoff: 1 s, 2 s, 4 s … capped at 30 s, ±20 % jitter, reset after a stable connection.
- Socket auth: `?token=<access token>` per brief; on 401-close the token is refreshed via the
  existing axios client (a cheap authenticated GET) before reconnecting.
- Invite code join accepts `AB12-CD34`, lowercase, spaces — normalised before sending.
- Message order: oldest→newest in data; list rendered inverted so new messages stay pinned.

## Edge cases to test
empty/blank/4001-char message; unicode/emoji/RTL text; duplicate delivery of the same event;
event for a channel that is not open; reconnect mid-send; send failure + retry; 403 when
kicked/banned while chatting (pod disappears, message shown); delete of a message that has
replies pointing at it (reply preview shows "deleted"); edit by others' event; reaction toggle
race (server count wins); pagination end; offline start; token expiry on WS; rapid
subscribe/unsubscribe when switching channels; invalid invite code; joining twice.

## Contract
Reconciled with partner doc in section "Reconciliation" appended below once it exists.

## Reconciliation with backend (dto.rs / events.rs)
Re-read at commit a36e7fc of pods-be. Adopted: `deleted: bool` (not `deleted_at`), `pod_id`, `mentions[]`, `reply_to: {id, author_username, body_preview, deleted}`, `owner_id`, reaction PUT/DELETE return `{message_id, reactions}` (the caller's `me` included), `Ban.banned_by`. A reply's parent is resolved from the loaded list first, else the embedded preview. Local tombstones do not touch `updated_at` (server timestamp drives `since`).
