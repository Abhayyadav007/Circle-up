import { useEffect, useState } from "react";

import { liveApi } from "../api/liveApi";

export const HEARTBEAT_MS = 15_000;

/** Tells the server this viewer is watching (every 15 s) and returns the live viewer count. */
export function useViewerHeartbeat(streamId: string, enabled = true): number | null {
  const [count, setCount] = useState<number | null>(null);

  useEffect(() => {
    if (!enabled) return;
    let alive = true;
    const beat = () =>
      liveApi
        .heartbeat(streamId)
        .then((r) => alive && setCount(r.viewer_count))
        .catch(() => undefined);
    void beat();
    const id = setInterval(beat, HEARTBEAT_MS);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [streamId, enabled]);

  return count;
}
