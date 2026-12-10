/** Click-through rate in 0..1; 0 (never NaN) when nothing was shown. */
export function ctr(clicks: number, impressions: number): number {
  if (impressions <= 0) return 0;
  return Math.min(clicks / impressions, 1);
}

export function formatCtr(rate: number): string {
  return `${(rate * 100).toFixed(2)}%`;
}

/** Share of a budget spent, clamped to 0..1. */
export function spendFraction(spent: number, budget: number): number {
  if (budget <= 0) return 0;
  return Math.min(Math.max(spent / budget, 0), 1);
}

/** Test credits are whole units. */
export function formatCredits(n: number): string {
  const s = Math.trunc(n).toString().replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  return `${s} ${n === 1 ? "credit" : "credits"}`;
}
