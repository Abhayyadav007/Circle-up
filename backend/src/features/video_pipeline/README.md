# video_pipeline

Background transcoding worker. No HTTP routes: `main.rs` spawns it in-process
(`worker::spawn`). It turns an uploaded original into HLS renditions plus a
thumbnail and publishes the video.

| file            | owns                                                             |
|-----------------|------------------------------------------------------------------|
| `processor.rs`  | `VideoProcessor` trait, `ProcessedVideo`, `Rendition`, `ladder_for` |
| `ffmpeg.rs`     | `FfmpegProcessor` (ffprobe + one ffmpeg run per rung), probe parsing, master playlist |
| `worker.rs`     | `Worker` poll loop, download, upload, outcomes, `spawn`          |
| `repository.rs` | queue SQL on `video_jobs` and the worker-owned `videos` columns |

## Job lifecycle

1. Task 2's finalize inserts a `video_jobs` row (`queued`). One job per video (UNIQUE).
2. `claim` takes the oldest `queued` job, or a `running` one whose `locked_at` is
   older than 10 minutes (its worker died), with `FOR UPDATE SKIP LOCKED`. The claim
   increments `attempts` and sets the video to `processing`.
3. The worker downloads `videos.source_key` (straight from local storage, or over
   HTTP from `StorageService::get_url` for R2), transcodes it, and uploads every
   output under `videos/<video_id>/…` (`hls/master.m3u8`, `hls/<rung>p/index.m3u8`,
   `hls/<rung>p/seg_NNN.ts`, `thumbnail.jpg`). Keys are deterministic, so a retry
   overwrites instead of duplicating.
4. On success: job `done`, video `ready` with keys, duration, dimensions and
   `published_at`; `source_key` is cleared and the original deleted.
5. On error: `last_error` is set (creator-readable, max 500 chars) and the job goes
   back to `queued` until the 3rd failure, which marks job and video `failed`.

While transcoding, the worker refreshes `locked_at` every 60 s. The attempt number
is the ownership token: a worker whose job was reclaimed (or whose video was
deleted) cannot complete or fail it. A deleted video's outputs are removed. A job
whose worker died on its last attempt is marked `failed` ("transcoding stopped
unexpectedly"), so it never stays stuck in `processing`.

## Ladder

360p / 720p / 1080p, measured on the **short edge** (a vertical reel's 720p rung
is 720 px wide), never above the source. A source below 360 gets a single rung at
its own size. 4 s segments with keyframes forced on the same grid, H.264
(veryfast, capped CRF 23) + AAC 128k (`-an` when the source is silent). Phone
rotation metadata is applied.

## Config

`FFMPEG_PATH`, `FFPROBE_PATH` (default: on `PATH`), `WORKER_POLL_SECS` (default 5).
If ffmpeg can't run at startup the worker logs an error and doesn't start, so
jobs wait in `queued` instead of burning their attempts.

## Tests

Unit tests sit in each module (`cargo test --lib video_pipeline`). Integration
tests live in `tests/video_pipeline.rs`: the real `FfmpegProcessor` runs on the
fixtures, and the worker runs against a private schema of the test DB with uploads
and reads going through the real router's `/media` route. ffmpeg tests skip when
it isn't installed.
