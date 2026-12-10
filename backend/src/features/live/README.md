# `live` slice

Phone-only live streaming over HLS (~10 s latency), REST chat and viewer
counts. Design: `docs/superpowers/specs/2026-12-10-live-design.md`.

## Flow

1. `POST /api/v1/live/streams {title}` → 201 stream (one live stream per user;
   a stale one with no activity for 60 s is ended automatically).
2. The phone records ~4 s MP4 chunks and uploads each with
   `PUT /api/v1/live/streams/{id}/segments/{seq}` (raw body, `seq` from 0).
   - 201: the next chunk was accepted. 200: an idempotent replay (same sha256).
   - 409: a gap/future seq (message names the expected one), a changed replay,
     an ended stream, or more than 900 chunks.
   - 413 over 16 MiB. 400 empty/undecodable. 422 when the converted chunk is
     longer than 6.5 s.
   The stream row is locked across convert → store → playlist, so concurrent
   uploads serialize.
3. Each chunk is converted (`LiveConverter`, ffmpeg) to H.264/AAC MPEG-TS, with
   the short edge ≤ 720, 30 fps CFR, a 2 s GOP and a silent track if needed. It
   is stored at `live/{id}/seg_NNNNN.ts`; `live/{id}/index.m3u8` is rewritten
   as a 6-segment sliding window with `#EXT-X-DISCONTINUITY` between chunks.
   `/media` serves live playlists with `Cache-Control: no-cache`; segments stay
   immutable.
4. Viewers play `playback_url`, poll chat every 2 s
   (`GET …/chat?cursor=<last id>`), and send `POST …/heartbeat` (every ~10 s)
   for the viewer count (signed-in viewers seen ≤ 30 s ago).
5. `POST …/end` (owner, idempotent) appends `#EXT-X-ENDLIST`, creates a public
   `videos` row (`vod_video_id`), and in the background joins every stored
   chunk into its `source.mp4` and finalizes it. The normal transcoding worker
   then makes it a regular video (Studio, Videos).

## Endpoints (`/api/v1`)

| method | path | auth |
|---|---|---|
| POST | `/live/streams` | user |
| GET | `/live/streams?cursor=&limit=` (live now, newest first) | public |
| GET | `/live/streams/{id}` | public |
| POST | `/live/streams/{id}/end` | owner (404 otherwise) |
| PUT | `/live/streams/{id}/segments/{seq}` | owner (404 otherwise) |
| POST | `/live/streams/{id}/heartbeat` | user |
| GET | `/live/streams/{id}/chat?cursor=&limit=` | public |
| POST | `/live/streams/{id}/chat` | user; 403 muted, 409 ended, 429 > 5 per 10 s |
| DELETE | `/live/streams/{id}/chat/{message_id}` | author or stream owner |
| POST | `/live/streams/{id}/mutes {user_id}` | owner |
| POST | `/live/chat/{message_id}/report {reason?}` | user |

## Files

- `rules.rs`: pure seq decision and title/chat/reason validation.
- `playlist.rs`: pure live playlist rendering.
- `converter.rs`: `LiveConverter` trait and the ffmpeg implementation.
- `service.rs`: ingest, create/end, and the VOD build.
- `repository.rs`: SQL. `handlers.rs`, `dto.rs`, `routes.rs`.
- Migration: `0020_live.sql`.

## Tests

- Unit: `cargo test --lib features::live`.
- Integration: `cargo test --test live` (real ffmpeg for HTTP ingest and VOD;
  a fake converter for window/concurrency cases).
- The seed bin seeds one ended stream with chat per creator, plus one live
  stream with three playable chunks.
