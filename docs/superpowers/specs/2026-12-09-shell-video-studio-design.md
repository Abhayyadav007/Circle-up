# Project 1 — App shell, video (reels + long video), and Studio

Date: 2026-12-09. Status: draft for approval.

## Intent and the why

Circleup's vision: a creator should do everything in one place with just a
phone camera and mic, instead of juggling YouTube (long video), Instagram
(reels), Discord (community), OBS plus connectors (live), and a store.
The full vision is five projects, built in this order:

1. **Shell + video + Studio** (this document)
2. Live streaming (from phone camera/mic, with chat)
3. Pods (Discord-style groups, channels, realtime chat)
4. Stores + ads (product tags in videos/reels, store management in Studio)
5. Wallet, superlikes, earnings (crypto + UPI, test mode only)

This project lays the foundation the other four sit on: the navigation,
the unified media model, the video pipeline, and the Studio dashboard.

## Goals

- A five-tab, **icon-only** bottom bar: Home, Videos, Create, Pods, Account.
  Top bar carries a wallet icon (placeholder until project 5).
- **Reels**: vertical, full-screen, swipe-to-next, like/comment/share, auto-play,
  behaving like Instagram Reels.
- **Long videos**: a YouTube-style home grid with thumbnails, a watch page with
  adaptive-quality playback, title/description, like, comments, subscribe
  (= existing follow), and a related/up-next list.
- **Video pipeline (approach B)**: upload to R2, a background worker transcodes
  with `ffmpeg` to HLS (360p/720p/1080p, capped at the source's resolution) plus
  thumbnails; the app plays HLS with adaptive quality.
- **Studio** inside the Account tab (phone first), scoped below.
- Keep the existing image posts, feed, likes, comments, follows, search working.
- Everything runs on free tiers. No paid service is required to build or run it.

## Non-goals

- Live streaming, Pods, stores/ads, payments, wallet connection (projects 2-5).
- A separate Studio website (phone first; web can come later).
- DRM, offline downloads, picture-in-picture, casting.
- Automatic captions, copyright matching, recommendation ML (feeds stay
  chronological/engagement-sorted with simple SQL for now).

## Anti-goals

- Anything that needs a paid account to run locally or in CI.
- Rewriting the video pipeline when a paid service is added later: transcoding
  sits behind a trait so Mux or Cloudflare Stream can be swapped in.
- Text labels on the bottom tabs. Icons only (with accessibility labels).

## Constraints

- Backend: Rust, Axum, SQLx, Postgres; vertical-slice features
  (`routes.rs` / `handlers.rs` / `dto.rs` / `repository.rs`), runtime-checked SQL.
- Mobile: Expo SDK 51, React Native 0.74, TypeScript, React Navigation 6,
  TanStack Query. Feature folders mirror the backend.
- Storage goes through the existing `StorageService` trait; DB stores object keys,
  never URLs. R2 free tier (10 GB) is the target store; local storage for dev.
- `ffmpeg` is installed locally (`/opt/homebrew/bin/ffmpeg`). The worker needs a
  machine with CPU; the production host is undecided.
- Expo SDK 51 means `expo-av` (or `expo-video`) for playback; HLS playback
  works natively on iOS and Android through it.
- The dev build already works on the user's simulator; native dependencies are
  allowed (dev build, not Expo Go) but each one needs a rebuild.

## Approaches considered

- **A. Raw MP4 upload, direct playback.** Fastest, free, reuses presigned
  uploads. No adaptive quality, so long videos stutter on weak networks.
  Rejected: does not meet "exactly like YouTube".
- **B. Transcoding worker (chosen).** Postgres-backed job queue, `ffmpeg` to
  HLS renditions + thumbnails, stored in R2. Free to build; needs CPU to run;
  trait-based so it can be swapped.
- **C. Managed service (Mux / Cloudflare Stream).** Least work, but costs money
  from day one. Rejected.

## Design

### Data model (new migrations)

- `videos`: `id`, `author_id`, `kind` (`reel` | `video`), `title`, `description`,
  `status` (`uploaded` | `processing` | `ready` | `failed`), `source_key`,
  `hls_manifest_key`, `thumbnail_key`, `duration_ms`, `width`, `height`,
  `visibility` (`public` | `unlisted` | `private`), `created_at`, `updated_at`,
  `published_at`. Reels are videos with `kind = reel` (vertical, <= 90 s,
  enforced at upload).
- `video_jobs`: Postgres-backed queue (`video_id`, `state`, `attempts`,
  `last_error`, `locked_at`); the worker claims rows with
  `FOR UPDATE SKIP LOCKED`.
- `video_views`: `video_id`, `viewer_id` (nullable), `watched_ms`, `created_at` —
  the raw material for Studio analytics. Counters are derived by query/rollup.
- Likes and comments: extend the existing tables to target videos (a nullable
  `video_id` alongside `post_id`, with a CHECK that exactly one is set), so
  existing posts keep working.
- Subscriptions reuse `follows`.

### Backend slices

- `videos`: create upload (presigned URL for source), finalize (enqueues job),
  get, list by author, update metadata (title, description, visibility),
  delete.
- `video_pipeline` (worker, runs in-process as a Tokio task or as a second binary
  from the same crate): claim job, download source, `ffprobe`, run `ffmpeg` to
  HLS renditions + thumbnail, upload results, mark `ready` or `failed`
  (with retries and a capped attempt count).
- `reels_feed` and `videos_feed`: cursor-paginated (existing keyset pattern).
  Reels feed: ready reels, newest/engagement order. Videos home: ready public
  videos, plus search by title.
- `views`: record a view (deduplicated per viewer per window).
- `studio`: read-only aggregate endpoints for the signed-in creator (below).

### Mobile

- `TabNavigator`: five icon-only tabs; Create opens a sheet (video, reel, image
  post); Pods is a placeholder screen until project 3; Account holds profile +
  Studio entry. Wallet icon in the header opens a "coming soon" sheet.
- Features: `reels` (vertical pager), `videos` (grid + watch screen),
  `studio` (screens below). Upload flow shows progress and processing status.

### Studio scope (this project)

Built with real data: **Dashboard** (recent video performance, latest comments,
subscriber count, quick stats), **Content** (list/filter videos, reels, posts;
edit metadata and visibility; delete), **Analytics** (views, watch time,
subscribers, top content, audience by country/day over time ranges),
**Comments** (list across own content, reply, delete), **Customization**
(profile avatar, banner, channel description), **Settings** (channel defaults).

Placeholders (entries visible, "coming with <project>"): **Earn** (4/5),
**Live** (2), **Subtitles**, **Copyright**, **Audio library**.

## What is decided by the user

Order of the five projects; approach B; the Studio scope above; free tiers
only; production-grade intent; icon-only tab bar with wallet icon at top.

- **Home** is a mixed feed (image posts, reels, long videos), extending the
  existing `feed` slice with video cards. **Videos** is the YouTube-style grid
  with a Reels shelf; tapping a reel opens the full-screen reels pager.
- **Create** records in-app (camera + mic) and also picks from the library. This
  adds a camera dependency and one native rebuild. Reels are capped at 90 s
  while recording; longer library picks are rejected for the reel type.

## Calls I made (not yet confirmed)

- **Privacy is list-level, not file-level.** `private` videos are visible only to
  the owner via the API and are excluded from all feeds, search and counts;
  `unlisted` is reachable by direct link but not listed. The media files sit at
  unguessable R2 keys and are NOT protected by signed URLs yet. True file-level
  privacy (signed URLs / rewritten HLS manifests) is deferred and must be
  revisited before launch.
- **No "audience by country" chart in this project.** Nothing records country,
  and geo-IP needs a licensed database plus a privacy decision. Analytics shows
  views, watch time, subscribers, top content and traffic over time instead.
- **Comment replies are one level deep** (YouTube-style): add a nullable
  `parent_id` to comments; replies of replies attach to the top-level parent.
  Shown on the watch page, reels and existing posts.
- **Image posts in Studio:** listed in Content and deletable, and they count
  toward likes/comments. No visibility field, no view tracking, not part of
  "top content" by views.
- **Limits:** long videos capped at 15 minutes and 1 GB per upload for now. The
  original upload is deleted once transcoding succeeds, to stay inside the R2
  free tier; this rules out re-transcoding later. Limits are config values.
- Builder to resolve: likes use a composite primary key `(user_id, post_id)`, so
  supporting videos means restructuring it; `users.avatar_url` stores a URL,
  contrary to the "keys, not URLs" rule, and should be migrated to a key.

- Reels are videos with `kind = reel`, max 90 s and vertical.
- Playback library choice (`expo-av` vs `expo-video`) is left to the builder
  after a spike on HLS on the simulator.
- Worker runs in-process first, split into its own binary only when needed.
- Studio is phone-first, inside the Account tab.
- Analytics uses SQL aggregates over `video_views`; no external analytics service.

## Left to the builder

Exact HLS ladder and segment length, thumbnail strategy, view-dedup window,
indexing, test strategy, error/retry details, and the screen designs within the
constraints above.
