# feature: search

**Responsibility:** back the Search/Explore screen. User search (`ILIKE` on
username / display name) and video title search (`GET /search/videos?q=`, via
`video_feeds::repository::list`, listed videos only); post discovery is served by
`feed::explore`. Swap the repository for Postgres FTS or a search service later —
the route contract doesn't change.

| file            | holds                                  |
|-----------------|----------------------------------------|
| `routes.rs`     | `GET /search/users`, `GET /search/videos` |
| `handlers.rs`   | min-length guard, query parsing         |
| `repository.rs` | `ILIKE` match returning `UserSummary`   |

**Frontend mirror:** `mobile/src/features/search`.
