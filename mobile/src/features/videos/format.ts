/** "3:05" or "1:02:05". Missing/negative durations read as "0:00". */
export function formatDuration(ms: number | null | undefined): string {
  const total = Math.max(0, Math.floor((ms ?? 0) / 1000));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const ss = String(s).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
}

/** 1200 -> "1.2K", 15000 -> "15K", 2500000 -> "2.5M". */
export function formatCount(n: number): string {
  const abbreviate = (value: number, suffix: string) =>
    `${value >= 10 ? Math.floor(value) : Math.floor(value * 10) / 10}${suffix}`;
  if (n >= 1_000_000) return abbreviate(n / 1_000_000, "M");
  if (n >= 1_000) return abbreviate(n / 1_000, "K");
  return String(n);
}
