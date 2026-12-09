# live (mobile)

Phone-only live streaming (broadcast model). Design: `docs/superpowers/specs/2026-12-10-live-mobile-design.md`.

- **Go live** (`screens/GoLiveScreen`, Create tab > "Go live"): camera preview + title; `hooks/useGoLive` runs
  `lib/recorderLoop` (4 s `recordAsync` chunks) into `lib/segmentQueue` (ordered upload, backoff, offline pause)
  using `api/segmentTransport` (raw `PUT /live/streams/{id}/segments/{seq}`). `lib/health` drives the indicator.
- **Live now shelf** (`components/LiveShelf`) on the Videos tab; **watch page** (`screens/LiveWatchScreen`): HLS player,
  chat polling every 2 s (`hooks/useLiveChat`), viewer heartbeat every 15 s (`hooks/useViewerHeartbeat`).
- Past streams are VOD rows; Studio Content labels them "past stream" (`ContentItem.was_live`).
- Wire types are PROVISIONAL (`api/types.ts`); reconcile with the backend live design doc.

Tests: `cd mobile && npx jest src/features/live --forceExit` (pure libs, transport, hooks, screens with mocked HTTP + camera).
