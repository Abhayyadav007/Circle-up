# Live streaming — mobile design (feat/21-live-mobile)

Partner doc (authoritative for the API): `docs/superpowers/specs/2026-12-10-live-design.md` (backend branch).
See "Reconciliation" at the bottom.

## Goals
- Go live from the Create tab: camera preview, title, start/stop, upload progress, health indicator, end stream.
- Ingest without native modules: loop of ~4 s `CameraView.recordAsync` chunks; each chunk uploaded as
  `PUT /live/streams/{id}/segments/{seq}` (raw body) via a persistent in-memory queue.
- Live-now shelf on the Videos tab; live watch page (HLS player, chat polling every 2 s, viewer heartbeat, viewer count).
- Past streams appear in Studio Content (they become normal VOD rows server side; mobile only ensures the
  content row renders them).

## Non-goals
- WebSocket chat, OBS/RTMP, native modules, background recording while the app is backgrounded,
  moderation beyond delete, report and mute.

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

## Reconciliation (backend design + `features/live` source, read after it appeared)
The API table is the backend's `2026-12-10-live-design.md`; DTO fields come from its `dto.rs`. It replaces the
provisional contract used in the first pass, and supersedes the Product calls / Edge cases above where they differ.
- Stream: `owner{id,username,display_name}`, `playback_url`, `vod_video_id`; no description/thumbnail/avatar.
- Chat: numeric ids, `?cursor=`, no `can_delete` (author or stream owner, derived from `/profiles/me`).
  Every 15th poll reloads the latest 100 so deleted messages disappear. 403 muted, 409 ended, 429 rate limit.
- Added report (anyone but the author) and mute (stream owner) controls.
- Segments: 2xx is success (identical replay = 200). 409 `expected segment N` retries up to 5 times; any other
  409 is fatal and shows the server message. 422/413 fatal.
- Studio: the backend sends no past-stream marker, so recordings list as ordinary videos (label removed).
- Camera records at 720p (server caps output at 720p; chunks stay well under 16 MiB).

## Known gaps
- Not run against the real backend or on a device. The backend branch was still uncommitted/conflicted when read.
- No keep-awake (expo-keep-awake is not a declared dependency) and no background recording: screen must stay on.
- A tiny gap between consecutive `recordAsync` chunks is inherent to the chunk-loop approach.
- Live shelf tiles show a neutral placeholder (no thumbnail in the API).
- A chunk rejected with 422 stops the upload queue (seq numbers must stay contiguous).
