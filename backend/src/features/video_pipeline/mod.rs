//! `video_pipeline` slice — the background transcoding worker.
//!
//! No HTTP routes. A Tokio task polls the Postgres-backed `video_jobs` queue,
//! downloads each video's original upload, runs it through a
//! [`processor::VideoProcessor`] (the `ffmpeg` implementation lives in
//! [`ffmpeg`]) to produce HLS renditions plus a thumbnail, uploads the results
//! through `StorageService`, and marks the video `ready` or `failed`.
//!
//! See `README.md` in this folder for the job lifecycle.

pub mod ffmpeg;
pub mod hls;
pub mod processor;
pub mod repository;
pub mod reprocess;
pub mod worker;
