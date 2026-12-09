# video_pipeline

Background transcoding worker. No HTTP routes: `main.rs` spawns it in-process
(`worker::spawn`). It turns an uploaded original into HLS renditions plus a
thumbnail and publishes the video.

| file            | owns                                                             |
|-----------------|------------------------------------------------------------------|
| `processor.rs`  | `VideoProcessor` trait, `ProcessedVideo`, `Rendition`, `ladder_for` |
| `ffmpeg.rs`     | `FfmpegProcessor` (ffprobe + one ffmpeg run per rung), probe parsing |
| `hls.rs`        | pure packaging rules: frame rate, GOP, H.264 level, `CODECS`, measured bandwidth, master playlist |
| `reprocess.rs`  | re-package already transcoded videos in a local media dir (`bin/reprocess`) |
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
its own size. Phone rotation metadata is applied.

## Packaging (what iOS AVPlayer gets)

Follows Apple's HLS authoring spec (decisions and evidence:
`docs/superpowers/specs/2026-12-10-hls-playback-design.md`):

- **fMP4/CMAF segments**: `<rung>/init.mp4` + `seg_NNN.m4s`, playlist version 7.
  Timestamps start at ~0 (no MPEG-TS mux delay).
- **Constant frame rate**: the source's average rate snapped to a standard rate
  (23.976/24/25/29.97/30/50/59.94/60), capped at 60, default 30. Phone recordings
  are variable frame rate.
- **Closed, fixed GOP of one segment** (4 s): `-g`=`-keyint_min`=fps×4,
  `-sc_threshold 0`, `+cgop`, forced keyframes on the grid. Every segment opens on
  an IDR frame and all rungs switch on the same boundaries.
- **H.264 High**, level computed per rung (smallest that fits size × rate, min 3.0),
  yuv420p, bt709 primaries/transfer/matrix, square pixels. AAC-LC 128k stereo
  (`-an` when the source is silent). veryfast, capped CRF 23.
- **Master playlist**: `#EXT-X-INDEPENDENT-SEGMENTS`, and per variant `BANDWIDTH`
  (measured peak segment bitrate; a sub-1 s tail segment doesn't set it, and it's
  never below the average), `AVERAGE-BANDWIDTH`, `CODECS` (e.g.
  `avc1.64001f,mp4a.40.2`), `RESOLUTION`, `FRAME-RATE`.

## Re-packaging existing videos

`backend/tools/reprocess_videos.sh <media-dir>` (or
`cargo run --bin reprocess -- --media-dir <dir> --yes`) rebuilds every
`<media-dir>/videos/<uuid>/hls/` from its top rendition, because originals are
deleted after transcoding. Keys don't change, so the DB isn't touched. A video
that fails keeps its old files and is listed in the output. Re-encoding a
rendition loses a little quality, so this is meant for dev/mock media.

## Config

`FFMPEG_PATH`, `FFPROBE_PATH` (default: on `PATH`), `WORKER_POLL_SECS` (default 5).
If ffmpeg can't run at startup the worker logs an error and doesn't start, so
jobs wait in `queued` instead of burning their attempts.

## Tests

Unit tests sit in each module (`cargo test --lib video_pipeline`). Integration
tests live in `tests/video_pipeline.rs`: the real `FfmpegProcessor` runs on the
fixtures, and the worker runs against a private schema of the test DB with uploads
and reads going through the real router's `/media` route. The `hls_*` tests
generate sources with ffmpeg and check the output with ffprobe: CODECS, RESOLUTION,
FRAME-RATE and measured BANDWIDTH; IDR at every segment start on the 4 s grid;
pts ~0; one keyframe per segment; VFR made constant; bt709/yuv420p/SAR 1:1.
`tests/reprocess.rs` covers re-packaging. ffmpeg tests skip when it isn't
installed.
