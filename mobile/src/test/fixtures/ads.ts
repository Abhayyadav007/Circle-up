import type { Campaign, Credits, Sponsored } from "@/features/ads/api/types";

export const makeCredits = (o: Partial<Credits> = {}): Credits => ({
  balance: 5000,
  granted_total: 5000,
  test_mode: true,
  grants_enabled: true,
  prices: { impression: 1, click: 10 },
  ...o,
});

export function makeCampaign(o: Partial<Campaign> = {}): Campaign {
  return {
    id: "c1",
    store: { id: "s1", name: "Ada's Shop" },
    name: "Mug launch",
    objective: "views",
    daily_budget: 100,
    total_budget: 1000,
    spent_total: 250,
    spent_today: 20,
    starts_at: "2026-12-10T00:00:00Z",
    ends_at: null,
    status: "active",
    delivery: "serving",
    placements: ["feed", "reels", "videos"],
    keywords: [],
    creatives: [
      { id: "cr1", kind: "video", content_id: "v1", headline: "Our mugs", cta: "shop_now", product_id: null, active: true, created_at: "2026-12-10T00:00:00Z" },
    ],
    created_at: "2026-12-10T00:00:00Z",
    ...o,
  };
}

export const makeSponsored = (o: Partial<Sponsored> = {}): Sponsored => ({
  label: "Sponsored",
  serve_id: "sv1",
  campaign_id: "c1",
  creative_id: "cr1",
  headline: "Our mugs",
  cta: "shop_now",
  store: { id: "s1", name: "Ada's Shop", logo_url: null },
  product: null,
  ...o,
});
