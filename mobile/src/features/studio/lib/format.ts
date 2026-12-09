/** Pure display helpers for Studio. Never return NaN: empty channels show zeros. */

export function formatCount(n: number): string {
  if (!Number.isFinite(n)) return "0";
  if (n < 1000) return String(Math.round(n));
  const fmt = (v: number, unit: string) =>
    `${v >= 10 ? Math.round(v) : Math.round(v * 10) / 10}${unit}`;
  if (n < 1_000_000) return fmt(n / 1000, "K");
  return fmt(n / 1_000_000, "M");
}

export function formatWatchTime(ms: number): string {
  if (!Number.isFinite(ms) || ms <= 0) return "0 min";
  const minutes = ms / 60_000;
  if (minutes < 60) return `${Math.round(minutes)} min`;
  return `${Math.round((minutes / 60) * 10) / 10} h`;
}

export function formatDuration(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return "";
  const total = Math.floor(ms / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = String(total % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${s}` : `${m}:${s}`;
}

export type ChartPoint = { x: number; y: number };

/** Map values to SVG coordinates: oldest left, largest at the top (y = 0). */
export function chartGeometry(values: number[], width: number, height: number) {
  const max = Math.max(0, ...values);
  const points: ChartPoint[] = values.map((v, i) => ({
    x: values.length > 1 ? (i / (values.length - 1)) * width : 0,
    y: max > 0 ? height - (v / max) * height : height,
  }));
  return { points, max };
}
