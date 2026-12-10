# live (mobile)

Phone-only live streaming (broadcast model). Design: `docs/superpowers/specs/2026-12-10-live-mobile-design.md`.

- **Go live** (`screens/GoLiveScreen`, Create tab > "Go live"): camera preview + title; `hooks/useGoLive` runs
  `lib/recorderLoop` (4 s `recordAsync` chunks) into `lib/segmentQueue` (ordered upload, backoff, offline pause)
  using `api/segmentTransport` (raw `PUT /live/streams/{id}/segments/{seq}`). `lib/health` drives the indicator.
- **Live now shelf** (`components/LiveShelf`) on the Videos tab; **watch page** (`screens/LiveWatchScreen`): HLS player,
  chat polling every 2 s (`hooks/useLiveChat`), viewer heartbeat every 15 s (`hooks/useViewerHeartbeat`).
- Chat moderation: delete (author or stream owner), report, mute (owner).
- Past streams are ordinary VOD videos in Studio Content and Videos.
- Wire types in `api/types.ts` mirror the backend's `features/live/dto.rs`.

Tests: `cd mobile && npx jest src/features/live --forceExit` (pure libs, transport, hooks, screens with mocked HTTP + camera).
