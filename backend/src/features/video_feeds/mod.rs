//! # `video_feeds` slice
//!
//! Read-only lists of videos: the reels pager and the long-video grid (with
//! title search). Items are `videos::dto::VideoDto`; visibility always comes
//! from `videos::repository::visible_to(.., Scope::Listed)`, so only `ready` +
//! `public` videos appear. The mixed home feed lives in `feed`.
//!
//! | method | path                 | auth | contents                                  |
//! |--------|----------------------|------|-------------------------------------------|
//! | GET    | `/reels?cursor=`     | opt  | ready public reels, newest published first |
//! | GET    | `/videos?cursor=&q=` | opt  | ready public long videos; `q` matches title |
//!
//! Pagination: `?limit=1..50&cursor=<opaque>`, keyset on `(published_at, id)`.

pub mod dto;
pub mod handlers;
pub mod repository;
pub mod routes;
