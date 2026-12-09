# Live streaming backend (feat/20-live-backend)

Date: 2026-12-10. Slice: `backend/src/features/live`. Migrations: 0020–0029.
Worktree: `.worktrees/live-be`. It was created untouched for this task; I
picked it up because the manager said "start TASK B (live backend)" without
naming a worktree.

## Goals

Phone-only broadcast (camera + mic, no OBS, no native modules) to many viewers
over HLS (~10 s latency is fine), with REST chat polled every 2 s and a viewer
count. When the stream ends, the recording becomes a normal VOD video, so it
shows up in Studio and Videos.

## Non-goals

WebRTC/low latency, RTMP/OBS ingest, WebSocket chat (Pods owns realtime),
multi-bitrate live ladders, private/unlisted live streams, DVR beyond the
sliding window, geo/abuse ML.

## Ingest model (product call)

The phone records consecutive ~4 s MP4 chunks and uploads each one:
`PUT /api/v1/live/streams/{id}/segments/{seq}` with a raw body.

- `seq` starts at 0. It must be the next expected value (`last_seq + 1`); a replay
  of an already accepted `seq` with the same bytes (sha256) is an idempotent 200.
  A replay with different bytes is a 409. A gap or a seq from the future is a 409
  whose body names the expected seq. The phone retries.
- Bounded: body ≤ 16 MiB → 413; empty or undecodable → 400; the converted
  chunk must be > 0 and ≤ 6.5 s (EXTINF rounds to ≤ TARGETDURATION) → 422; at
  most 900 chunks (≈ 1 h) per stream → 409.
- Upload, convert and register run while the stream row is locked
  (`SELECT … FOR UPDATE`), so concurrent uploads of one stream serialize and
  duplicates can't race.
- Conversion sits behind `LiveConverter` (ffmpeg implementation plus a fake for
  tests): H.264 + AAC MPEG-TS, ≤ 720p short edge, constant 30 fps, 2 s GOP,
  and a silent track for chunks without audio. Timestamps are not rewritten:
  the discontinuity tags tell players each chunk restarts.
- Playlist `live/{id}/index.m3u8`: a sliding window of the last 6 segments,
  `#EXT-X-DISCONTINUITY` before every segment after the first,
  `EXT-X-MEDIA-SEQUENCE` / `EXT-X-DISCONTINUITY-SEQUENCE` kept consistent, and a
  fixed `EXT-X-TARGETDURATION:6`. `/media/live/**.m3u8` is served with
  `Cache-Control: no-cache`; segments stay immutable.

## End → VOD

`POST …/end` (owner) marks the stream `ended`, rewrites the playlist with
`#EXT-X-ENDLIST`, and creates a `videos` row (kind `video`, public, title = stream
title). A background task concatenates the stored segments into
`videos/{owner}/{video_id}/source.mp4` and finalizes the video. The existing
worker then transcodes it like any upload, which makes it appear in Studio and
Videos. Ending an already ended stream is idempotent (returns the stream). A
stream with zero segments ends without a VOD.

## Data model

- `live_streams(id uuid, owner_id → users, title, status 'live'|'ended',
  last_seq int NULL, last_segment_at, started_at, ended_at, vod_video_id → videos
  NULL, created_at)`, with a partial unique index on one live stream per owner
  and an index on `(status, started_at desc, id)`.
- `live_segments(stream_id, seq, key, duration_ms, sha256, created_at)`, PK
  `(stream_id, seq)`.
- `live_chat_messages(id uuid, stream_id, author_id, body, created_at,
  deleted_at)`, with an index on `(stream_id, created_at, id)`.
- `live_viewers(stream_id, viewer_id, last_seen)`, PK `(stream_id, viewer_id)`.
- `live_chat_mutes(stream_id, user_id, muted_by, created_at)`, PK
  `(stream_id, user_id)`.
- `live_chat_reports(message_id, reporter_id, reason, created_at)`, PK
  `(message_id, reporter_id)`.

## API (all under `/api/v1`)

| method | path | auth | notes |
|---|---|---|---|
| POST | `/live/streams` | user | `{title}` (1–100 chars) → 201 stream; 409 if you're already live |
| GET | `/live/streams` | public | live now (fresh: a segment or creation within the last 60 s), keyset `{items,next_cursor}` |
| GET | `/live/streams/{id}` | public | stream + `playback_url` (null before the first segment) + `viewer_count` |
| POST | `/live/streams/{id}/end` | owner | idempotent; 404 for non-owners |
| PUT | `/live/streams/{id}/segments/{seq}` | owner | raw body, rules above |
| POST | `/live/streams/{id}/heartbeat` | user | upsert presence → `{viewer_count}` (seen ≤ 30 s ago) |
| GET | `/live/streams/{id}/chat?cursor=&limit=` | public | messages after the cursor (the last seen message id, a BIGSERIAL), oldest first; no cursor = latest `limit` (≤ 100) |
| POST | `/live/streams/{id}/chat` | user | `{body}` 1–500 chars; 409 if ended, 403 if muted, 429 over 5 per 10 s |
| DELETE | `/live/streams/{id}/chat/{message_id}` | author or stream owner | soft delete, 204 |
| POST | `/live/streams/{id}/mutes` | owner | `{user_id}` → 204 (idempotent; you can't mute yourself) |
| POST | `/live/chat/{message_id}/report` | user | `{reason}` ≤ 500 chars → 204 (idempotent) |

## Decisions I made

Live streams are always public. Any signed-in user may go live, one stream at a
time. Deleted chat messages disappear from later polls; clients refresh their
list. Chat isn't allowed after the stream ends. The viewer count only counts
signed-in heartbeats. `429` is a new `AppError::TooManyRequests` variant.

## Edge cases to test

Non-owner upload/end (404), out-of-order/future seq (409 + expected), replay
same bytes (200, no duplicate), replay different bytes (409), oversize (413),
empty or over-long chunk (422), upload after end (409), concurrent uploads of the
same seq (one segment), window slides and the discontinuity sequence is correct,
end twice (idempotent), end with no segments (no VOD), VOD becomes a ready video,
chat: empty/whitespace/601 chars/unicode/control chars, muted user, rate limit,
delete by a stranger (404), cursor paging without duplicates, heartbeat counts
distinct viewers and expires, report twice, unauthenticated writes (401).

## Known gaps

- The VOD build holds the joined recording in memory (`StorageService::upload`
  takes bytes); bounded by the 900-chunk cap (~1 h at ≤ 720p).
- With R2, playlists are uploaded without a `Cache-Control: no-cache` object
  header (the storage trait has no header parameter); only `/media` (local)
  sets it.
- Live media under `live/{id}/` is kept after the VOD is built (no cleanup job).
- The chat id cursor can, in theory, skip a message whose insert commits after
  a later id was already polled (BIGSERIAL ids are assigned before commit).
