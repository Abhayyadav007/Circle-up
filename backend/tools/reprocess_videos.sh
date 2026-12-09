#!/usr/bin/env bash
# Re-package every transcoded video under a local media dir with the current
# HLS pipeline (fMP4 segments, CODECS/FRAME-RATE in the master playlist, fixed
# GOP). Object keys stay the same, so the database is not touched.
#
#   backend/tools/reprocess_videos.sh <media-dir>
#
# Rewrites <media-dir>/videos/<uuid>/hls/ and thumbnail.jpg in place. Point it
# at a copy first if in doubt. Uses $CARGO_TARGET_DIR if set.
set -euo pipefail
if [[ $# -ne 1 || ! -d "$1" ]]; then
  echo "usage: $0 <media-dir>   (an existing local media dir, e.g. backend/uploads)" >&2
  exit 2
fi
cd "$(dirname "$0")/.."
exec cargo run --quiet --bin reprocess -- --media-dir "$1" --yes
