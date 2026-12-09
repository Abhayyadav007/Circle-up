//! # `videos` slice
//!
//! Reels and long videos: upload, finalize, read, edit metadata, delete, and a
//! user's channel list. Source bytes go **straight to storage** via a presigned
//! URL; the transcoder (`video_pipeline`) turns them into HLS.
//!
//! Upload flow:
//! 1. `POST /videos/uploads` → `{ video_id, upload_url, upload_headers, ... }`.
//! 2. Client `PUT`s the file to `upload_url`.
//! 3. `POST /videos/{id}/finalize` → enqueues the transcode (idempotent).
//!
//! | method | path                          | auth  | notes                          |
//! |--------|-------------------------------|-------|--------------------------------|
//! | POST   | `/videos/uploads`             | yes   | limits checked, presigned PUT  |
//! | POST   | `/videos/{id}/finalize`       | owner | enqueue job once               |
//! | GET    | `/videos/{id}`                | opt   | private → 404 unless owner     |
//! | PATCH  | `/videos/{id}`                | owner | title / description / visibility |
//! | DELETE | `/videos/{id}`                | owner | row + stored objects           |
//! | GET    | `/profiles/{username}/videos` | opt   | ready + public only (paged)    |
//!
//! The visibility rule is [`repository::visible_to`]; reuse it everywhere.

pub mod dto;
pub mod handlers;
pub mod repository;
pub mod routes;
