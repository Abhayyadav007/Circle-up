//! # `comments` slice
//!
//! Add, list (cursor-paginated, oldest→newest), reply to and delete comments
//! on posts and videos. Lists show top-level comments with `reply_count`;
//! replies are one level deep (a reply to a reply attaches to its top-level
//! parent). A comment can be deleted by its author **or** by the owner of the
//! post/video; deleting a comment deletes its replies. Comments on a video
//! follow its visibility (`videos::repository::is_visible`): private → 404.
//!
//! | method | path                      | auth  | returns              |
//! |--------|---------------------------|-------|----------------------|
//! | POST   | `/posts/{id}/comments`    | yes   | `CommentView`        |
//! | GET    | `/posts/{id}/comments`    | opt   | `Page<CommentView>`  |
//! | POST   | `/videos/{id}/comments`   | yes   | `CommentView`        |
//! | GET    | `/videos/{id}/comments`   | opt   | `Page<CommentView>`  |
//! | POST   | `/comments/{id}/replies`  | yes   | `CommentView`        |
//! | GET    | `/comments/{id}/replies`  | opt   | `Page<CommentView>`  |
//! | DELETE | `/comments/{id}`          | owner | 204                  |

pub mod dto;
pub mod handlers;
pub mod repository;
pub mod routes;
