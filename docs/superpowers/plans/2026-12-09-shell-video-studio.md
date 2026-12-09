# Shell, Video and Studio Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the icon-only five-tab shell, reels and long-video upload/playback with an HLS transcoding worker, and a YouTube-Studio-style dashboard in the Account tab.

**Architecture:** New backend slices (`videos`, `video_pipeline`, `views`, `studio`) follow the existing `routes.rs / handlers.rs / dto.rs / repository.rs` pattern. A Postgres-backed job queue feeds an in-process Tokio worker that runs `ffmpeg` behind a `VideoProcessor` trait. Mobile adds `reels`, `videos`, `studio` feature folders mirroring the backend and rewrites `TabNavigator`.

**Tech Stack:** Rust, Axum, SQLx, Postgres, `ffmpeg`/`ffprobe`; Expo SDK 51, React Native 0.74, TypeScript, React Navigation 6, TanStack Query.

**Spec:** `docs/superpowers/specs/2026-12-09-shell-video-studio-design.md`

## Global Constraints

- Free tiers only; no paid service needed to build, run or test.
- Postgres stores object keys, never URLs; resolve with `StorageService::get_url`.
- Runtime-checked SQL (`query_as`), no `query!` macros.
- Vertical slices: `routes.rs` (paths) → `handlers.rs` → `dto.rs` → `repository.rs`; each slice has a README.
- Mobile feature folders mirror backend slices; tabs are icons only (with `accessibilityLabel`s).
- Reels: `kind = reel`, vertical, at most 90 s. Long videos: at most 15 min and 1 GB; limits are config values.
- HLS renditions 360p/720p/1080p, never upscaled past the source; thumbnail per video.
- Original upload is deleted from storage after a successful transcode.
- `private` = owner-only via API and excluded from feeds/search/counts; `unlisted` = link-only. No file-level signed URLs yet.
- Comment replies are one level deep (`parent_id` always points at a top-level comment).
- No "audience by country" anywhere.
- Existing image posts, feed, likes, comments, follows and search must keep passing their current behavior.
- Mobile needs one native rebuild (camera); build recipe: `xcodebuild … CODE_SIGN_IDENTITY="-" IPHONEOS_DEPLOYMENT_TARGET=15.1` (Expo CLI cannot find Simulator.app here).

## Branch and test protocol (applies to every task)

- **TDD is mandatory.** No production code without a failing test first: write the test, run it and watch it fail for the expected reason, write minimal code, run it green, then refactor. Each task's Step 1 test list is the minimum, not the maximum.
- **Two test layers per task.** *Unit tests* cover pure logic with no database or network (e.g. `ladder_for`, visibility rules, reply flattening, upload-limit checks; mobile components and hooks with mocked API). *Integration tests* drive the real Axum router against a real Postgres test database (backend) or real screens against a mocked HTTP layer plus a final run against the live backend (mobile). A task is not done without both.
- **One branch and one worktree per task**: branch `feat/<NN>-<slug>` (e.g. `feat/02-videos-slice`) in worktree `.worktrees/<NN>-<slug>`. Agents never commit to `main` and never work in the main checkout.
- **Separate test databases**: each worktree uses its own database `circleup_test_<NN>` (create it with `createdb`; `DATABASE_URL` points at it), so parallel integration tests cannot interfere.
- **Merge gate (manager only)**: before a branch merges to `main` it must be rebased on current `main` and pass `cargo test`, `cargo clippy -- -D warnings`, `cd mobile && npx jest && npx tsc --noEmit` (whichever apply) on the branch. The manager re-runs them, then merges with `--no-ff` and re-runs the full suite on `main`. A failing gate sends the branch back to its agent.
- Baseline on `main` before this work: 4 Rust tests and 4 mobile tests pass.

## Review Focus

- Upload finalized twice, or finalized for a file that was never uploaded → second call is a no-op, missing file ends `failed` with a message, never a stuck `processing`.
- Corrupt, zero-byte, or audio-only upload → job `failed` after capped attempts, owner sees the reason in Studio Content, app never crashes on the watch page.
- Source smaller than 360p → only renditions at or below source height are produced; playlist still plays.
- A viewer opens a `private` or `unlisted` video id they should not see → 404 for private (non-owner), reachable for unlisted, absent from every list/search/feed.
- Worker killed mid-job → `locked_at` expires and another claim picks the job up; no duplicate renditions in storage.
- Reply to a reply → attaches to the top-level parent; deleting a parent deletes its replies.
- A creator with zero videos or zero views opens Dashboard/Analytics → empty states with zeros, not errors or NaN.
- Reel longer than 90 s picked from library → rejected with a clear message before upload.

---

## Team and order (herdr panes)

The manager (this session) dispatches roles into herdr panes, checks each deliverable, and merges. Dependencies decide parallelism:

- Wave 1 (sequential): Task 1.
- Wave 2 (parallel, backend): Tasks 2, 3, 4, 5, 6 — each owns separate slice folders; only `app.rs`/`mod.rs` one-line merges overlap and the manager resolves them.
- Wave 3 (parallel, mobile, after API contract in Wave 2 lands): Tasks 7, 8, 9, 10, 11.
- Wave 4: Task 12 (QA).

### Task 1: Database schema (Data engineer)

**Files:**
- Create: `backend/migrations/0007_videos.sql`, `0008_video_engagement.sql`, `0009_avatar_key.sql`
- Test: `backend/tests/migrations.rs`

**Interfaces:**
- Produces: tables `videos`, `video_jobs`, `video_views`; `likes(user_id, post_id NULL, video_id NULL)` with a CHECK that exactly one is set and unique indexes on `(user_id, post_id)` and `(user_id, video_id)`; `comments.video_id`, `comments.parent_id` (nullable, FK to comments, ON DELETE CASCADE) with a CHECK that exactly one of `post_id`/`video_id` is set; `users.avatar_key` replacing `avatar_url`; new `users.banner_key TEXT NULL` and `users.default_visibility TEXT NOT NULL DEFAULT 'public'` (same CHECK as videos).
- Enums as `TEXT` + CHECK: `videos.kind IN ('reel','video')`, `videos.status IN ('uploaded','processing','ready','failed')`, `videos.visibility IN ('public','unlisted','private')`, `video_jobs.state IN ('queued','running','done','failed')`.

- [ ] **Step 1: Write failing test `migrations_apply_and_enforce_constraints`** in `backend/tests/migrations.rs`: after running migrations on a test DB, inserting a `likes` row with both ids NULL fails; inserting a `videos` row with `kind='live'` fails; inserting a comment with `parent_id` pointing at a reply (not top-level) is allowed at DB level (handler enforces flattening).
- [ ] **Step 2: Run** `cargo test --test migrations` → FAIL (tables missing).
- [ ] **Step 3: Write the three migrations** per the Interfaces block; existing likes rows keep working (copy-then-swap primary key); backfill `avatar_key` from `avatar_url` where the URL starts with the storage public base, else leave NULL.
- [ ] **Step 4: Run** `cargo test --test migrations` → PASS; run `cargo test` for regressions.
- [ ] **Step 5: Commit** `feat(db): videos, jobs, views, engagement and avatar key migrations`.

### Task 2: Videos slice (API engineer)

**Files:**
- Create: `backend/src/features/videos/{mod,routes,handlers,dto,repository}.rs`, `README.md`
- Modify: `backend/src/features/mod.rs`, `backend/src/app.rs` (one `.merge` line), `backend/src/core/config.rs` (limits)
- Test: `backend/tests/videos.rs`

**Interfaces:**
- Produces routes under `/api/v1`: `POST /videos/uploads` → `{video_id, upload_url, source_key}` (body `{kind, title, size_bytes}`; rejects over-limit); `POST /videos/{id}/finalize` (enqueues job, idempotent); `GET /videos/{id}`; `PATCH /videos/{id}` (`title`, `description`, `visibility`); `DELETE /videos/{id}`; `GET /profiles/{username}/videos?cursor=`.
- `VideoDto { id, author, kind, title, description, status, visibility, thumbnail_url, hls_url, duration_ms, width, height, published_at, like_count, comment_count, view_count, viewer_has_liked }`.
- `Config`: `VIDEO_MAX_BYTES` (default 1 GiB), `VIDEO_MAX_SECS` (900), `REEL_MAX_SECS` (90).

- [ ] **Step 1: Write failing tests** `create_upload_rejects_oversize`, `finalize_twice_enqueues_one_job`, `private_video_404s_for_non_owner`, `unlisted_video_reachable_by_id`, `patch_visibility_owner_only`.
- [ ] **Step 2: Run** `cargo test --test videos` → FAIL.
- [ ] **Step 3: Implement slice** following the `posts` slice as the pattern; visibility rules centralized in one `repository::visible_to(viewer)` SQL fragment reused by Tasks 4 and 6.
- [ ] **Step 4: Run** tests → PASS.
- [ ] **Step 5: Commit** `feat(videos): upload, finalize, metadata and visibility`.

### Task 3: Transcoding pipeline (Media engineer)

**Files:**
- Create: `backend/src/features/video_pipeline/{mod,worker,processor,ffmpeg,repository}.rs`
- Modify: `backend/src/main.rs` (spawn worker), `backend/src/core/config.rs` (`FFMPEG_PATH`, `WORKER_POLL_SECS`)
- Test: `backend/tests/video_pipeline.rs`, fixture `backend/tests/fixtures/{sample_720p.mp4,tiny_240p.mp4,audio_only.mp3,empty.mp4}`

**Interfaces:**
- `trait VideoProcessor { async fn process(&self, source: &Path, out_dir: &Path) -> Result<ProcessedVideo, AppError>; }`
- `ProcessedVideo { duration_ms: i64, width: i32, height: i32, renditions: Vec<Rendition>, thumbnail: PathBuf, manifest: PathBuf }`
- `fn ladder_for(source_height: i32) -> Vec<Rendition>` (360/720/1080 filtered to ≤ source height, minimum one rung).
- Job claim: `SELECT … FROM video_jobs WHERE state='queued' OR (state='running' AND locked_at < now() - interval '10 minutes') FOR UPDATE SKIP LOCKED LIMIT 1`; max 3 attempts.

- [ ] **Step 1: Write failing tests** `ladder_never_upscales` (240p → one rung, 720p → 360+720, 1080p → all three), `process_sample_produces_manifest_and_thumbnail`, `audio_only_job_fails_with_reason`, `zero_byte_source_fails_after_three_attempts`, `expired_lock_is_reclaimed`.
- [ ] **Step 2: Run** `cargo test --test video_pipeline` → FAIL.
- [ ] **Step 3: Implement** `FfmpegProcessor` (ffprobe for metadata, one ffmpeg invocation per rung writing `.m3u8` + `.ts`, master playlist), worker loop uploading outputs via `StorageService`, deleting source on success, setting `videos.status/hls_manifest_key/thumbnail_key`, recording `last_error` on failure.
- [ ] **Step 4: Run** tests → PASS (tests skip with a clear message if `ffmpeg` is absent).
- [ ] **Step 5: Commit** `feat(pipeline): ffmpeg HLS worker with job queue`.

### Task 4: Feeds (API engineer)

**Files:**
- Create: `backend/src/features/video_feeds/{mod,routes,handlers,dto,repository}.rs`
- Modify: `backend/src/features/feed/{dto,repository}.rs` (mixed cards), `search` (video title search)
- Test: `backend/tests/video_feeds.rs`

**Interfaces:**
- Consumes: `repository::visible_to` from Task 2.
- Produces: `GET /reels?cursor=`, `GET /videos?cursor=&q=`; `GET /feed` now returns `FeedItem` enum `{ kind: "post" | "reel" | "video", … }` ordered by `(created_at, id)` keyset; existing post-only clients keep working because `kind:"post"` items keep their old fields.

- [ ] **Step 1: Write failing tests** `reels_feed_excludes_non_ready_and_non_public`, `videos_feed_search_by_title`, `home_feed_mixes_kinds_in_time_order`, `feed_pagination_has_no_duplicates_across_pages`.
- [ ] **Step 2: Run** → FAIL. **Step 3: Implement.** **Step 4: Run** → PASS, plus existing feed tests.
- [ ] **Step 5: Commit** `feat(feed): reels, videos and mixed home feed`.

### Task 5: Likes, comments and replies for videos (API engineer)

**Files:**
- Modify: `backend/src/features/likes/*`, `backend/src/features/comments/*`
- Test: `backend/tests/video_engagement.rs`

**Interfaces:**
- Produces: `POST/DELETE /videos/{id}/like`, `GET/POST /videos/{id}/comments`, `POST /comments/{id}/replies`; `CommentDto` gains `parent_id: Option<Uuid>` and `reply_count`.
- Replying to a reply attaches to the top-level parent (`parent_id` flattened in the handler).

- [ ] **Step 1: Write failing tests** `like_video_is_idempotent`, `reply_to_reply_attaches_to_top_level`, `deleting_parent_removes_replies`, `comment_on_private_video_forbidden_for_non_owner`.
- [ ] **Step 2–4:** run FAIL → implement → run PASS, including existing post like/comment tests.
- [ ] **Step 5: Commit** `feat(engagement): video likes and one-level replies`.

### Task 6: Views and Studio endpoints (Analytics engineer)

**Files:**
- Create: `backend/src/features/views/*`, `backend/src/features/studio/*`
- Test: `backend/tests/studio.rs`

**Interfaces:**
- Produces: `POST /videos/{id}/views` body `{watched_ms}` (dedupe: one counted view per viewer per video per 30 minutes; anonymous viewers allowed); `GET /studio/dashboard`; `GET /studio/content?kind=&visibility=&cursor=`; `GET /studio/analytics?range=7d|28d|90d` → `{ totals: {views, watch_time_ms, subscribers_gained}, series: [{date, views, watch_time_ms}], top_content: [...] }`; `GET /studio/comments?cursor=`; `GET/PATCH /studio/settings` (`display_name`, `bio`, `avatar_key`, `banner_key`, `default_visibility`) backing Customization and Settings. All scoped to the signed-in creator.

- [ ] **Step 1: Write failing tests** `view_deduped_within_window`, `analytics_zero_state_returns_zeros`, `studio_content_includes_posts_as_deletable_only`, `studio_endpoints_scoped_to_owner`, `analytics_range_excludes_older_rows`.
- [ ] **Step 2–4:** FAIL → implement (SQL aggregates, `generate_series` for date gaps) → PASS.
- [ ] **Step 5: Commit** `feat(studio): views tracking and creator analytics`.

### Task 7: Mobile shell (Mobile shell engineer)

**Files:**
- Modify: `mobile/src/navigation/{TabNavigator,types}.tsx`, `mobile/package.json` (`@expo/vector-icons` if not present)
- Create: `mobile/src/components/{WalletButton,ComingSoonSheet}.tsx`, `mobile/src/features/pods/screens/PodsScreen.tsx`
- Test: `mobile/src/navigation/__tests__/TabNavigator.test.tsx`

**Interfaces:**
- `MainTabParamList = { Home; Videos; Create; Pods; Account }`; icon-only tabs with `tabBarAccessibilityLabel`; header right = `<WalletButton />` opening `ComingSoonSheet`.
- Consumes: existing `FeedScreen`, `ProfileScreen`. Produces placeholders other tasks replace: `VideosScreen`, `CreateScreen`, `AccountScreen` import paths fixed as `@/features/videos/screens/VideosScreen`, `@/features/create/screens/CreateScreen`, `@/features/studio/screens/AccountScreen`.

- [ ] **Step 1: Write failing test** `renders_five_icon_tabs_without_text_labels` (asserts five accessibility labels and no visible tab text) and `wallet_icon_opens_coming_soon`.
- [ ] **Step 2:** `cd mobile && npx jest` → FAIL. **Step 3:** implement. **Step 4:** jest + `npx tsc --noEmit` pass.
- [ ] **Step 5: Commit** `feat(mobile): icon-only five-tab shell with wallet placeholder`.

### Task 8: Videos tab and watch page (Mobile video engineer)

**Files:**
- Create: `mobile/src/features/videos/{api/videosApi.ts,hooks/useVideos.ts,screens/VideosScreen.tsx,screens/WatchScreen.tsx,components/{VideoCard,ReelsShelf,VideoPlayer}.tsx}`
- Modify: `mobile/package.json` (playback library chosen after the spike below), `mobile/src/api/types.ts`
- Test: `mobile/src/features/videos/__tests__/`

**Interfaces:**
- `VideoDto` TypeScript type mirrors Task 2. `VideoPlayer({ hlsUrl, autoplay, loop, onProgress })` is the single player component Tasks 9 reuses.
- Spike first: confirm HLS with adaptive quality plays on the iOS simulator using `expo-av` vs `expo-video`; record the choice in the PR description.

- [ ] **Step 1: Spike** — play the Task 3 sample manifest in both libraries; pick the one that switches rungs and seeks; note it.
- [ ] **Step 2: Write failing tests** `video_card_shows_thumbnail_title_author`, `watch_screen_records_view_after_progress`, `shelf_opens_reels_pager`.
- [ ] **Step 3: Implement** grid, shelf, watch page (like, comments with replies, subscribe via follows, up-next list); empty and error states.
- [ ] **Step 4:** jest + `tsc` pass. **Step 5: Commit** `feat(mobile): videos grid and watch page`.

### Task 9: Reels pager (Mobile video engineer)

**Files:**
- Create: `mobile/src/features/reels/{screens/ReelsScreen.tsx,components/ReelItem.tsx,hooks/useReels.ts}`
- Test: `mobile/src/features/reels/__tests__/`

**Interfaces:**
- Consumes `VideoPlayer` (Task 8) and `GET /reels`. `ReelsScreen` route param `{ startId?: string }`.

- [ ] **Step 1: Write failing tests** `only_visible_reel_plays`, `swipe_loads_next_page_near_end`, `like_toggles_optimistically_and_rolls_back_on_error`.
- [ ] **Step 2–4:** FAIL → implement vertical full-screen `FlatList` with `pagingEnabled`, one player mounted at a time, overlay actions, comment sheet → PASS.
- [ ] **Step 5: Commit** `feat(mobile): full-screen reels pager`.

### Task 10: Create flow with camera (Mobile create engineer)

**Files:**
- Create: `mobile/src/features/create/{screens/CreateScreen.tsx,screens/RecordScreen.tsx,screens/DetailsScreen.tsx,api/uploadApi.ts,hooks/useUpload.ts}`
- Modify: `mobile/package.json` (`expo-camera`, `expo-av`/chosen player), `mobile/app.json` (camera/mic permission strings)
- Test: `mobile/src/features/create/__tests__/`

**Interfaces:**
- Consumes `POST /videos/uploads` and `/finalize`. `uploadVideo(file, {kind,title,description,visibility}, onProgress): Promise<VideoDto>`.
- Reel recording auto-stops at 90 s; library picks over 90 s as a reel are rejected before upload with the message "Reels can be up to 90 seconds."

- [ ] **Step 1: Write failing tests** `reel_over_90s_rejected_before_upload`, `upload_reports_progress_then_finalizes`, `failed_upload_shows_retry`.
- [ ] **Step 2–4:** FAIL → implement choice sheet (video, reel, image post), record, pick, details, progress/processing status → PASS; native rebuild per Global Constraints and verify camera permission prompt on the simulator.
- [ ] **Step 5: Commit** `feat(mobile): in-app recording and upload flow`.

### Task 11: Studio screens (Studio engineer)

**Files:**
- Create: `mobile/src/features/studio/{api/studioApi.ts,screens/{AccountScreen,DashboardScreen,ContentScreen,AnalyticsScreen,CommentsScreen,CustomizationScreen,SettingsScreen,PlaceholderScreen}.tsx,components/{StatCard,LineChart}.tsx}`
- Test: `mobile/src/features/studio/__tests__/`

**Interfaces:**
- Consumes Task 6 endpoints. `AccountScreen` lists Studio sections; Earn, Live, Subtitles, Copyright, Audio library open `PlaceholderScreen` with "Coming with <project>".

- [ ] **Step 1: Write failing tests** `dashboard_shows_zero_state`, `content_filters_by_kind`, `analytics_range_switch_refetches`, `placeholder_sections_show_coming_soon`.
- [ ] **Step 2–4:** FAIL → implement (simple SVG line chart via `react-native-svg`) → PASS.
- [ ] **Step 5: Commit** `feat(mobile): Studio dashboard, content, analytics, comments`.

### Task 12: End-to-end QA (QA engineer)

**Files:**
- Create: `docs/superpowers/plans/2026-12-09-qa-checklist.md`

- [ ] **Step 1:** With backend + Metro running, install the build on the simulator; record a reel and a long video; confirm both reach `ready`, play with adaptive quality, appear in Home/Videos/Reels, and show in Studio.
- [ ] **Step 2:** Walk every Review Focus line manually; record result per line.
- [ ] **Step 3:** `cargo test`, `cargo clippy -- -D warnings`, `cd mobile && npx jest && npx tsc --noEmit` all pass.
- [ ] **Step 4: Commit** `docs: QA checklist results for project 1`.
