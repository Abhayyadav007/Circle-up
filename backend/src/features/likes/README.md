# feature: likes

**Responsibility:** the like relationship between a user and a post or a video.
Idempotent on both sides (`ON CONFLICT DO NOTHING` / `DELETE` no-op). Every
response returns the recomputed `like_count` so the client can reconcile
optimistic UI.

| file            | holds                                                      |
|-----------------|------------------------------------------------------------|
| `routes.rs`     | `PUT`/`DELETE /posts/{id}/like`, `POST`/`DELETE /videos/{id}/like` |
| `handlers.rs`   | existence / visibility checks, response shaping             |
| `dto.rs`        | `LikeResponse`                                              |
| `repository.rs` | insert/delete on `likes`, counts                            |

**Videos:** a video the caller cannot open (`videos::repository::is_visible`,
i.e. `visible_to(.., Scope::Direct)`) is 404, for like and unlike alike.

**Frontend mirror:** `mobile/src/features/likes` (feed cards, watch page, reels).
