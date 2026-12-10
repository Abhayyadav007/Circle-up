# HLS playback hardening (feat/15-hls-playback)

Date: 2026-12-10. Scope: Task A of the overnight brief ("HLS black picture in the
iOS simulator").

## Problem as reported

In the iOS simulator the app's AVPlayer plays `/media/videos/<id>/hls/master.m3u8`:
the clock advances and controls show, but the picture is black. The same footage as
a progressive MP4 renders.

## What I measured (old pipeline output)

- Segments: MPEG-TS, video pts starting at **1.467 s** and audio at 1.443 s (mpegts
  mux delay plus B-frame offset). Every segment *did* open on an IDR frame (NAL 5).
- Master playlist: only `BANDWIDTH` and `RESOLUTION`. No `CODECS`, `FRAME-RATE` or
  `INDEPENDENT-SEGMENTS`. GOP length, frame rate, profile/level and colour tags
  were left to libx264 defaults (High@3.0, VFR passthrough, untagged colour).
- **Reproduction attempt.** I created a throwaway iOS 18.3 simulator (the app's
  simulator was left alone), opened the streams in Mobile Safari (AVPlayer) and
  took screenshots. I also ran a macOS AVFoundation probe that pulls decoded frames
  through `AVPlayerItemVideoOutput`. The old TS output **rendered a picture in both**:
  synthetic, seeded reel (portrait) and seeded long video, served by a static
  server and by the real backend `/media` route. So the black picture was **not
  reproduced outside the app**. The cause may be in the app's player layer
  (expo-av `Video` + native controls) rather than the stream. I did not run the dev
  build: it needs the shared Metro/backend and would write a session to the main
  dev DB.

## Decisions

Since the stream deviated from Apple's HLS authoring spec in several ways, and the
task asks for spec-level properties, the pipeline now produces:

| property | decision | why |
|---|---|---|
| segment format | fMP4/CMAF (`init.mp4` + `.m4s`), playlist v7 | Apple's preferred format; no TS mux delay, pts ~0 |
| frame rate | constant; source average snapped to a standard rate, cap 60, default 30 | phone video is VFR; `FRAME-RATE` must be truthful |
| GOP | closed, exactly one 4 s segment (`-g`=`-keyint_min`, `sc_threshold 0`, `+cgop`, forced kf) | IDR at every segment start, aligned across rungs, `INDEPENDENT-SEGMENTS` true |
| codec | H.264 High, level computed per rung (min 3.0), yuv420p, bt709 tags, SAR 1:1 | explicit `CODECS` must match the stream |
| master | `BANDWIDTH` = measured peak (segments ≥1 s; ≥ average), `AVERAGE-BANDWIDTH`, `CODECS`, `RESOLUTION`, `FRAME-RATE`, `INDEPENDENT-SEGMENTS` | required/recommended by the spec; good ABR choices |
| serving | `.m4s` → `video/iso.segment`, `init.mp4` → `video/mp4` (local `/media` + R2 upload) | players reject octet-stream |

Verified after the change: the new fMP4 output renders (picture, correct size) in the
throwaway iOS 18.3 simulator and in the macOS AVPlayer probe, served by the real
backend.

## Re-packaging existing videos

Originals are deleted after transcoding, so `bin/reprocess`
(`tools/reprocess_videos.sh <media-dir>`) rebuilds each video from its top rendition
(stream copy → current processor) and swaps `hls/` + `thumbnail.jpg` in place. Keys
are unchanged, so no DB writes. A failed video keeps its old files. Run against a
scratch copy of seeded media: 16/16 re-packaged, 0 `.ts` left.

## Edge cases covered by tests

24 fps silent source (no `mp4a` in CODECS, one keyframe per segment), VFR source
(constant output step), sub-360 source, portrait, one-frame tail segment (bandwidth),
re-running reprocess (idempotent), broken rendition (reported, untouched), non-UUID
folders, missing media dir, unsafe variant URIs (`..`, absolute, remote).

## Known gaps

- If the black picture is in the app's player layer, this change won't fix it. Next
  step is to check expo-av on the dev build with a reprocessed video.
- HDR (HLG/PQ 10-bit) phone sources are tagged bt709 but **not tone-mapped**: they'll
  look flat but visible. Anamorphic (non-square pixel) sources are scaled by stored
  size.
- Range (206) on `/media` is a separate brief item, not done here.
