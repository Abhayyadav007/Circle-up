//! # `feed` slice
//!
//! Read-only. Assembles the cursor-paginated home timeline from the `follows`
//! graph: posts, reels and long videos mixed, as [`dto::FeedItem`] cards
//! (`kind: "post" | "reel" | "video"`). Explore stays posts-only.
//!
//! | method | path            | auth | contents                                    |
//! |--------|-----------------|------|---------------------------------------------|
//! | GET    | `/feed`         | opt  | posts + listed videos by people you follow (+ your own), keyset on `(time, id)`; everyone's when unauthenticated |
//! | GET    | `/feed/explore` | opt  | recent global posts for Search/Explore      |
//!
//! Pagination: `?limit=1..50&cursor=<opaque>` — see [`crate::core::pagination`].

pub mod dto;
pub mod handlers;
pub mod repository;
pub mod routes;
