import { useCallback, useEffect, useRef } from "react";

import { videosApi } from "../api/videosApi";
import type { PlayerProgress } from "../components/VideoPlayer";
import { shouldRecordView } from "../viewTracking";

/**
 * Returns an `onProgress` handler for `VideoPlayer` that reports one view per
 * mounted video once the watch threshold is passed. Failures are ignored: a
 * lost view must never disturb playback.
 */
export function useViewTracker(videoId: string) {
  const sent = useRef(false);

  useEffect(() => {
    sent.current = false;
  }, [videoId]);

  return useCallback(
    ({ positionMs, durationMs }: PlayerProgress) => {
      if (sent.current || !shouldRecordView(positionMs, durationMs)) return;
      sent.current = true;
      Promise.resolve(videosApi.recordView(videoId, Math.round(positionMs))).catch(() => undefined);
    },
    [videoId],
  );
}
