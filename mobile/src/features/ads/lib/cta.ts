const LABELS: Record<string, string> = {
  shop_now: "Shop now",
  learn_more: "Learn more",
  watch_more: "Watch more",
  visit_store: "Visit store",
};

/** Unknown/new server values degrade to a safe generic label. */
export function ctaLabel(cta: string): string {
  return LABELS[cta] ?? "Learn more";
}
