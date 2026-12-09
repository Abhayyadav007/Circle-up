# feature: videos

**Responsibility:** the lifecycle of reels and long videos: mint an upload,
finalize it (enqueue the transcode), read one, edit metadata and visibility,
delete (owner only, also removes stored objects), and list a user's channel.
Transcoding is `video_pipeline`; feeds, likes/comments and views are their own
slices.

| file            | holds                                                                    |
|-----------------|--------------------------------------------------------------------------|
| `routes.rs`     | `/videos/uploads`, `/videos/{id}`, `/videos/{id}/finalize`, `/profiles/{username}/videos` |
| `handlers.rs`   | ownership (404 vs 403), key layout, row→`VideoDto` mapping (`view`)       |
| `dto.rs`        | requests, **`VideoDto`**, upload limits and title/description rules (pure) |
| `repository.rs` | **`visible_to` / `can_view`** (the visibility rule), `SELECT_VIDEO`, queries |

**Visibility rule (reuse it, never re-implement it).**
`repository::visible_to(alias, viewer, scope)` returns a SQL boolean:

- `Scope::Direct` (opened by id): the owner sees everything; others see
  `ready` videos that are `public` or `unlisted`. Private and unfinished → 404.
- `Scope::Listed` (feeds, channel page, search, counts): `ready` + `public`
  only, owner included. Owners manage everything else in Studio.

`can_view` is the same rule in Rust; `tests/videos.rs` checks they agree for
every combination.

**Upload flow.** `POST /videos/uploads` with `{kind, title, size_bytes,
duration_ms?, content_type?, description?, visibility?}` checks the limits
(`VIDEO_MAX_BYTES`, `VIDEO_MAX_SECS`, `REEL_MAX_SECS`) and returns
`{video_id, source_key, upload_url, upload_method, upload_headers, expires_in}`.
The client PUTs the file, then calls `POST /videos/{id}/finalize`, which moves
`uploaded` → `processing` and inserts one `video_jobs` row. Calling it again
is a no-op. Visibility defaults to the channel's `default_visibility`.

**Storage layout.** Source: `videos/{user_id}/{video_id}/source.{mp4|mov}`.
The transcoder should write renditions and the thumbnail under the same
`videos/{user_id}/{video_id}/` prefix.

**Frontend mirror:** `mobile/src/features/videos` (and `reels`, `create`).
