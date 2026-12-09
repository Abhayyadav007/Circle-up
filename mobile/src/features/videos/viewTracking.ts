/** A view counts once the viewer has watched this long (or the whole clip if shorter). */
export const VIEW_THRESHOLD_MS = 3_000;

export function shouldRecordView(watchedMs: number, durationMs: number | null): boolean {
  if (watchedMs <= 0) return false;
  const threshold = durationMs != null ? Math.min(VIEW_THRESHOLD_MS, durationMs) : VIEW_THRESHOLD_MS;
  return watchedMs >= threshold;
}
