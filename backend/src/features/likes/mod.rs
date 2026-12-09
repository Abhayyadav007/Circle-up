//! # `likes` slice
//!
//! Like / unlike a post or a video. Idempotent: liking twice is a no-op,
//! unliking something not liked is a no-op. `likes` rows target exactly one of
//! `post_id` / `video_id`, unique per user per target. Video likes follow the
//! video's visibility (`videos::repository::is_visible`): private → 404.
//!
//! | method | path                  | auth | returns                     |
//! |--------|-----------------------|------|-----------------------------|
//! | PUT    | `/posts/{id}/like`    | yes  | `{ liked: true,  like_count }` |
//! | DELETE | `/posts/{id}/like`    | yes  | `{ liked: false, like_count }` |
//! | POST   | `/videos/{id}/like`   | yes  | `{ liked: true,  like_count }` |
//! | DELETE | `/videos/{id}/like`   | yes  | `{ liked: false, like_count }` |

pub mod dto;
pub mod handlers;
pub mod repository;
pub mod routes;
