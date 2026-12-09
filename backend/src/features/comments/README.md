# feature: comments

**Responsibility:** comments on posts and videos, with one level of replies.
Listing is cursor-paginated oldest→newest (new comments append at the bottom
like a chat). Deletion is allowed for the comment's author or the owner of the
post/video; deleting a comment deletes its replies (`ON DELETE CASCADE`).

| file            | holds                                                          |
|-----------------|----------------------------------------------------------------|
| `routes.rs`     | `/posts/{id}/comments`, `/videos/{id}/comments`, `/comments/{id}`, `/comments/{id}/replies` |
| `handlers.rs`   | `top_level_parent`, `may_delete` (pure), visibility checks       |
| `dto.rs`        | `CreateCommentRequest`, `CommentView`, `validate_body` (pure)    |
| `repository.rs` | `Target` (post or video), insert with FK→404, keyset lists, guarded delete |

**Replies:** `POST /comments/{id}/replies`. Replying to a reply attaches to its
top-level parent, so `parent_id` always points at a top-level comment. Lists
(`GET /posts|videos/{id}/comments`) return top-level comments with
`reply_count`; `GET /comments/{id}/replies` returns the replies.

**Visibility:** comments on a video follow `videos::repository::is_visible`. On
a private (or unfinished) video every comment endpoint is 404 for non-owners.

**Frontend mirror:** `mobile/src/features/comments`.
