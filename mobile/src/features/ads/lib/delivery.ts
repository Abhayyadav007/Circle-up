import type { Delivery } from "../api/types";

const LABELS: Record<Delivery, string> = {
  serving: "Serving",
  paused: "Paused",
  archived: "Archived",
  scheduled: "Scheduled",
  ended: "Ended",
  exhausted: "Budget used up",
  daily_cap_reached: "Daily budget reached",
  no_creatives: "No ads attached",
};

export function deliveryLabel(d: Delivery): string {
  return LABELS[d] ?? "Unknown";
}
