export const BASE_MS = 1_000;
export const MAX_MS = 30_000;

/** Reconnect delay for attempt n (0-based): 1s, 2s, 4s … capped, ±20% jitter, never above the cap. */
export function nextDelayMs(attempt: number, random: () => number = Math.random): number {
  const n = Math.max(0, attempt);
  const base = Math.min(BASE_MS * 2 ** Math.min(n, 20), MAX_MS);
  const jitter = 0.8 + 0.4 * random(); // 0.8 … 1.2
  return Math.min(Math.round(base * jitter), MAX_MS);
}
