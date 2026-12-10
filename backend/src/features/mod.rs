//! Feature slices. Each submodule is a self-contained vertical: routes →
//! handlers → dto → repository.
//!
//! | slice      | owns                                              | frontend mirror        |
//! |------------|---------------------------------------------------|------------------------|
//! | `auth`     | signup, login, refresh, Google OAuth              | `mobile/features/auth` |
//! | `profiles` | user profile read/update, `me`                    | `.../features/profile` |
//! | `posts`    | create/read/delete posts, image upload presign    | `.../features/post`    |
//! | `likes`    | like / unlike a post                              | `.../features/likes`   |
//! | `comments` | add / list / delete comments                      | `.../features/comments`|
//! | `follows`  | follow / unfollow, followers & following lists    | `.../features/profile` |
//! | `feed`     | cursor-paginated home feed                        | `.../features/feed`    |
//! | `search`   | user search (explore reuses `feed`)               | `.../features/search`  |
//! | `pods`     | communities, channels, chat, moderation, `/pods/ws` | `.../features/pods`  |
//! | `wallet`   | ledger, top-ups, wallet links, superlikes, earnings (TEST MODE) | `.../features/wallet` |

pub mod ads;
pub mod auth;
pub mod comments;
pub mod feed;
pub mod follows;
pub mod likes;
pub mod live;
pub mod media;
pub mod pods;
pub mod posts;
pub mod product_tags;
pub mod profiles;
pub mod search;
pub mod stores;
pub mod studio;
pub mod video_feeds;
pub mod video_pipeline;
pub mod videos;
pub mod views;
pub mod wallet;
