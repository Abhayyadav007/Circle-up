# feature: feed

**Responsibility:** assemble the home timeline. Read-only: it composes `posts`,
`videos` and `follows` and owns no tables of its own.

| file            | holds                                                              |
|-----------------|--------------------------------------------------------------------|
| `routes.rs`     | `/feed`, `/feed/explore`                                            |
| `handlers.rs`   | mixed home (refs → hydrate → reorder), explore (posts only)        |
| `dto.rs`        | `FeedItem` cards, `order_by_ids` (pure), re-export of `PostView`   |
| `repository.rs` | `home_refs` (posts ∪ listed videos keyset), `posts_by_ids`, `explore` |

**`GET /feed`:** posts and listed videos (reels + long videos) by people you
follow plus your own; signed out, everyone's. Items are `FeedItem` cards with
`kind: "post" | "reel" | "video"`. A `post` card is the old `PostView` plus
`kind`, so post-only clients keep working; `reel`/`video` cards are `VideoDto`.
Videos use `videos::repository::visible_to(.., Scope::Listed)` (ready + public only).

**Cursor pagination:** `?limit=1..50&cursor=<opaque>`, keyset on `(time, id)`,
where time is a post's `created_at` or a video's `published_at`. Stable under
inserts, no `OFFSET`, no duplicates across pages.

**`GET /feed/explore`** is unchanged: `{ items: PostView[], next_cursor }`.

**Frontend mirror:** `mobile/src/features/feed`.
