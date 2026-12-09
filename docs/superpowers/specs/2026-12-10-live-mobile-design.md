# Live streaming — mobile design (feat/21-live-mobile)

Partner doc (authoritative for the API): `.worktrees/live-be/docs/superpowers/specs/2026-12-10-live-design.md`.
Wire names/endpoints below are PROVISIONAL until reconciled with it; the "Reconciliation" section at the
bottom records what was changed after reading it.

## Goals
- Go live from the Create tab: camera preview, title, start/stop, upload progress, health indicator, end stream.
- Ingest without native modules: loop of ~4 s `CameraView.recordAsync` chunks; each chunk uploaded as
  `PUT /live/streams/{id}/segments/{seq}` (raw body) via a persistent in-memory queue.
- Live-now shelf on the Videos tab; live watch page (HLS player, chat polling every 2 s, viewer heartbeat, viewer count).
- Past streams appear in Studio Content (they become normal VOD rows server side; mobile only ensures the
  content row renders them).

## Non-goals
- WebSocket chat, OBS/RTMP, native modules, background recording while the app is backgrounded,
  moderation UI beyond owner-deleting a chat message.

## Architecture (`mobile/src/features/live`)
- `lib/segmentQueue.ts` (pure, injectable transport/clock/network): ordered upload queue. Uploads seq in order,
  one in flight, exponential backoff with jitter (cap 10 s), pauses while offline and resumes on reconnect,
  treats 2xx and "already received" as success (idempotent), drops permanently only on fatal errors
  (403/404/409-ended/413). Bounded: max queued segments (drop-oldest-not-yet-started is NOT allowed; instead
  the recorder is told to stop when backlog > MAX_BACKLOG so we never silently lose seq numbers).
- `lib/health.ts` (pure): derive `good | degraded | offline | stalled` from backlog, last-success age, failures, net state.
- `lib/chatMerge.ts` (pure): merge polled chat pages by id, keep since-cursor, cap list length.
- `lib/recorderLoop.ts`: record chunk -> enqueue -> next, with restart on recorder error and a stop signal.
- `api/liveApi.ts`: typed client. `api/segmentTransport.ts`: real transport (`expo-file-system` binary PUT with bearer token).
- Hooks: `useLiveNow`, `useLiveStream`, `useLiveChat` (poll 2 s, pause when screen unfocused/app backgrounded),
  `useViewerHeartbeat`, `useGoLive` (state machine idle -> starting -> live -> ending -> ended).
- Screens: `GoLiveScreen` (stack), `LiveWatchScreen` (stack, `LiveWatch {streamId}`); `LiveShelf` on Videos tab;
  Create tab gets a "Go live" button.

## Product calls (made here, recorded)
- Chunk length 4 s; chunk file deleted after a confirmed upload.
- If the queue backlog exceeds 8 segments (~32 s) the health is `degraded`; > 15 shows "Connection too slow" and
  recording keeps going until backlog 30, after which the stream is auto-ended with a visible message.
- Ending: stop recorder, flush queue (up to 30 s), then `POST /end`; if flush times out we still call end.
- Chat poll 2 s, heartbeat every 15 s while the watch page is focused; polling errors are silent (banner after 3 in a row).
- Viewer count comes from stream DTO refresh (5 s) while live.

## Edge cases to test
- Offline at start / mid-stream; queue resumes in order; no gaps/dup seq; backoff caps; fatal error stops stream.
- Duplicate segment response (already stored) counted as success.
- Recorder throws/returns undefined: loop retries with a gap-free seq (seq only advances after a chunk exists).
- End pressed twice; end while uploads pending; end fails (retry button).
- Permission denied; empty/oversized/unicode title; chat empty, duplicate pages, unicode, 4000+ char draft rejected locally.
- Stream already ended when opening the watch page (shows VOD/ended state); 404; expired token (client refresh handled in apiClient).

## Provisional contract (used because the partner doc did not exist after the 40 min wait)
The backend worktree had no commits/files for live after 40 minutes. To keep moving, ALL wire shapes live in
`features/live/api/types.ts` + `liveApi.ts` and the fixtures in `src/test/fixtures/live.ts`; reconciling is a
local edit. Assumed (from the brief's endpoint list):
| Call | Shape |
|---|---|
| `POST /live/streams` `{title, description?}` | 201 `LiveStreamDto` |
| `GET /live/streams?cursor&limit` (live now) | `Page<LiveStreamDto>` |
| `GET /live/streams/{id}` | `LiveStreamDto` |
| `POST /live/streams/{id}/end` | `LiveStreamDto` (status `ended`, `video_id` set) |
| `PUT /live/streams/{id}/segments/{seq}` raw body | 2xx stored; 409 already received; 4xx fatal; 5xx/network retry |
| `GET /live/streams/{id}/chat?since&limit` | `Page<LiveChatMessage>`; `next_cursor` is the next `since` |
| `POST /live/streams/{id}/chat` `{body}` | `LiveChatMessage` |
| `DELETE /live/streams/{id}/chat/{messageId}` | 204 (owner only) |
| `POST /live/streams/{id}/heartbeat` | `{viewer_count}` |
`LiveStreamDto`: id, author{id,username,display_name,avatar_url}, title, description, status `live|ended`,
viewer_count, started_at, ended_at|null, hls_url|null, thumbnail_url|null, video_id|null.
`LiveChatMessage`: id, body, created_at, author{id,username,avatar_url}, can_delete.

## Known gaps / decisions after implementation
- Contract is provisional (backend doc never appeared during the build); reconcile `features/live/api/types.ts`,
  `liveApi.ts`, the 409/4xx meaning in `segmentQueue`, and `ContentItem.was_live`.
- No keep-awake (expo-keep-awake is not a declared dependency) and no background recording: screen must stay on.
- A tiny gap between consecutive `recordAsync` chunks is inherent to the chunk-loop approach.
- Chat draft limit 500 chars (local), chat poll 2 s, heartbeat 15 s.
