//! `media`: serving and accepting stored objects at `/media/*` for the
//! local-disk storage backend (dev). R2 serves objects from its own domain.
//!
//! * `GET/HEAD /media/{*key}` with HTTP Range (206/416), `ETag`, `If-Range`,
//!   `If-None-Match` and correct content types.
//! * `PUT /media/{*key}` stands in for a presigned R2 upload.
//!
//! See `README.md` in this folder.

pub mod handlers;
pub mod routes;
