# `views` slice

Records a view of a reel or long video. Studio analytics aggregate over the raw
`video_views` rows written here.

| method | path                 | auth     | body              | returns          |
|--------|----------------------|----------|-------------------|------------------|
| POST   | `/videos/{id}/views` | optional | `{ watched_ms }`  | `{ counted }`    |

## Rules

- **Who can view** (`policy::can_view`): only `ready` videos; `public` and
  `unlisted` for anyone (signed in or not), `private` for the owner only.
  Anything else is `404` (a private video's existence is never revealed).
  This is a small local copy of the videos slice's visibility rule; fold it
  into `videos::repository::visible_to` when the slices are consolidated.
- **Dedupe**: a signed-in viewer counts as one view per video per 30 minutes
  (`policy::DEDUPE_WINDOW_MINUTES`). A repeat report inside the window only
  raises that view's `watched_ms` (keeps the max), and returns
  `counted: false`. A per-(viewer, video) advisory lock stops concurrent
  reports from double counting.
- **Signed-out viewers** cannot be told apart (no IP or device tracking), so
  each of their reports counts as a view.
- **`watched_ms`**: negative → `400`; clamped to 24 h and to the video's
  `duration_ms` when known.

## Tests

- Unit: `policy.rs` (visibility, watched_ms validation).
- Integration: `backend/tests/studio.rs` (`view_*`, `concurrent_*`, …).
