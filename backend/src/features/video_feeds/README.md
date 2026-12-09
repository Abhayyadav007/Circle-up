# feature: video_feeds

**Responsibility:** read-only video lists: the reels pager (`GET /reels`) and
the long-video grid with title search (`GET /videos?q=`). The mixed home feed
is `feed`; `/search/videos` in `search` reuses `repository::list`.

| file            | holds                                                               |
|-----------------|---------------------------------------------------------------------|
| `routes.rs`     | `/reels`, `/videos`                                                  |
| `handlers.rs`   | pagination, query trimming, row→`VideoDto` via `videos::handlers::view` |
| `dto.rs`        | `VideosQuery` (items are `videos::dto::VideoDto`)                    |
| `repository.rs` | `list` (kind / title / keyset), `listed_by_ids`, `like_pattern` (pure) |

**Visibility:** every query uses `videos::repository::visible_to(.., Scope::Listed)`
(only `ready` + `public`). Never write the rule by hand.

**Order:** newest published first, keyset on `(published_at, id)`. Engagement
ranking is not implemented yet.

**Frontend mirror:** `mobile/src/features/videos` (grid) and `mobile/src/features/reels`.
