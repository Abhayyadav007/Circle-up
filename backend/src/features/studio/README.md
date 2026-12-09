# `studio` slice

Aggregates for the signed-in creator's Studio (Account tab). Every endpoint
requires sign-in and reads only the caller's own data. Editing and deleting
content goes through the `videos` (`PATCH/DELETE /videos/{id}`) and `posts`
(`DELETE /posts/{id}`) slices.

| method | path                 | query                               | returns               |
|--------|----------------------|-------------------------------------|-----------------------|
| GET    | `/studio/dashboard`  |                                     | `DashboardResponse`   |
| GET    | `/studio/content`    | `kind=reel\|video\|post`, `visibility=`, `cursor`, `limit` | `Page<ContentItem>` |
| GET    | `/studio/analytics`  | `range=7d\|28d\|90d` (default 28d)   | `AnalyticsResponse`   |
| GET    | `/studio/comments`   | `cursor`, `limit`                   | `Page<StudioComment>` |
| GET    | `/studio/settings`   |                                     | `SettingsResponse`    |
| PATCH  | `/studio/settings`   | body: any of `display_name`, `bio`, `avatar_key`, `banner_key`, `default_visibility` | `SettingsResponse` |

## Rules

- **Zero state**: every count is an integer; a creator with nothing gets zeros
  and a full series of zero days, never `null` or an error.
- **Days are UTC calendar days**. A range of N days is today plus the N-1 days
  before it; `series` has exactly N points (gaps filled with `generate_series`).
- **Totals**: views and watch time come from `video_views`; `subscribers_gained`
  counts follows of the creator created in the range (unfollows are not
  subtracted). Private and unlisted videos count: this is the owner's view.
- **Content** mixes videos and image posts newest first (keyset on
  `(created_at, id)`). Posts have `status`, `visibility` and `view_count` =
  `null`, `can_edit = false`, `can_delete = true`. A visibility filter leaves
  posts out. Failed videos carry `failure_reason` from `video_jobs.last_error`.
- **Top content**: up to five videos by views in the range (posts have no views).
- **Comments**: every comment (and reply) on the creator's posts and videos,
  newest first, with its target (`kind`, `id`, `title`/caption).
- **Settings**: absent field = unchanged; `null` clears `display_name`,
  `avatar_key`, `banner_key`. Keys must be relative object keys (no URLs, no
  `..`); `default_visibility` must be `public|unlisted|private`; bio ≤ 500,
  display name ≤ 50 characters. `avatar_url` falls back to the legacy
  `users.avatar_url` (e.g. Google picture) when no key is set.

## Tests

- Unit: `policy.rs` (range and filter parsing, settings validation).
- Integration: `backend/tests/studio.rs`.
