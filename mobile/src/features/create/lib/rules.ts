export type UploadKind = "reel" | "video";

/** Mirrors backend `REEL_MAX_SECS` / `VIDEO_MAX_SECS` defaults. */
export const REEL_MAX_MS = 90_000;
export const VIDEO_MAX_MS = 900_000;

export const REEL_TOO_LONG_MESSAGE = "Reels can be up to 90 seconds.";
export const VIDEO_TOO_LONG_MESSAGE = "Videos can be up to 15 minutes.";

/** Returns an error message when the clip is too long for its kind, else null. */
export function checkDuration(kind: UploadKind, durationMs: number | null | undefined): string | null {
  if (durationMs == null) return null;
  if (kind === "reel" && durationMs > REEL_MAX_MS) return REEL_TOO_LONG_MESSAGE;
  if (kind === "video" && durationMs > VIDEO_MAX_MS) return VIDEO_TOO_LONG_MESSAGE;
  return null;
}

export function formatClock(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}
