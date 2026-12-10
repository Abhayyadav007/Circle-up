import type { QueueStats } from "./segmentQueue";

export type HealthLevel = "good" | "degraded" | "stalled" | "offline" | "failed";
export type Health = { level: HealthLevel; label: string };

export const DEGRADED_BACKLOG = 8;
export const THROTTLE_BACKLOG = 15;
export const AUTO_END_BACKLOG = 30;
export const STALL_MS = 20_000;

/** The broadcaster's connection indicator, derived purely from the upload queue and network state. */
export function streamHealth(
  stats: QueueStats,
  ctx: { online: boolean; now: number; startedAt: number },
): Health {
  if (stats.fatal) return { level: "failed", label: stats.fatal };
  if (!ctx.online || stats.networkDown) return { level: "offline", label: "Offline — reconnecting…" };
  const since = ctx.now - (stats.lastSuccessAt ?? ctx.startedAt);
  if (stats.pending > 0 && since > STALL_MS) return { level: "stalled", label: "Upload stalled" };
  if (stats.pending > DEGRADED_BACKLOG) return { level: "degraded", label: "Connection slow" };
  return { level: "good", label: "Live — connection good" };
}

export const shouldAutoEnd = (pending: number) => pending >= AUTO_END_BACKLOG;
