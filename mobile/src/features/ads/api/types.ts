/**
 * Mirrors backend/src/features/ads/{dto,policy}.rs. All amounts are TEST credits (plain integers),
 * never money. `Sponsored` follows docs/superpowers/specs/2026-12-10-stores-ads-design.md (its nested
 * store/product shapes are not in a backend DTO yet; kept permissive).
 */

export type Objective = "views" | "clicks";
export type CampaignStatus = "active" | "paused" | "archived";
export type Placement = "feed" | "reels" | "videos";
export type Cta = "shop_now" | "learn_more" | "watch_more" | "visit_store";

export type Delivery =
  | "serving"
  | "paused"
  | "archived"
  | "scheduled"
  | "ended"
  | "exhausted"
  | "daily_cap_reached"
  | "no_creatives";

export type Credits = {
  balance: number;
  granted_total: number;
  test_mode: boolean;
  grants_enabled: boolean;
  prices: { impression: number; click: number };
};

export type Creative = {
  id: string;
  kind: "video" | "reel" | "post";
  content_id: string;
  headline: string;
  cta: Cta | string;
  product_id: string | null;
  active: boolean;
  created_at: string;
};

export type Campaign = {
  id: string;
  store: { id: string; name: string };
  name: string;
  objective: Objective;
  daily_budget: number;
  total_budget: number;
  spent_total: number;
  spent_today: number;
  starts_at: string;
  ends_at: string | null;
  status: CampaignStatus;
  delivery: Delivery;
  placements: Placement[];
  keywords: string[];
  creatives: Creative[];
  created_at: string;
};

export type CreativeInput = {
  video_id?: string;
  post_id?: string;
  headline: string;
  cta: Cta;
  product_id?: string;
};

export type CreateCampaignInput = {
  store_id: string;
  name: string;
  objective: Objective;
  daily_budget: number;
  total_budget: number;
  starts_at?: string;
  ends_at?: string;
  placements?: Placement[];
  keywords?: string[];
  creatives: CreativeInput[];
};

export type UpdateCampaignInput = {
  name?: string;
  status?: "active" | "paused";
  daily_budget?: number;
  ends_at?: string;
};

export type StatsRange = "7d" | "28d" | "90d";
export type DayStats = { day: string; impressions: number; clicks: number; spend: number };
export type CampaignStats = {
  campaign_id: string;
  range: StatsRange;
  totals: { impressions: number; clicks: number; spend: number; ctr: number };
  days: DayStats[];
};

export type SponsorProduct = {
  id: string;
  title: string;
  price_minor: number;
  currency: string;
  external_url: string;
};

/** Attached to feed/reel/video items served as ads (backend ads/dto.rs `SponsoredInfo`). */
export type Sponsored = {
  /** Always "Sponsored": must be shown. */
  label: string;
  serve_id: string;
  campaign_id: string;
  creative_id: string;
  headline: string;
  cta: string;
  store: { id: string; name: string; logo_url: string | null };
  product: SponsorProduct | null;
};

/** Response of `POST /ads/serves/{id}/impression|click`. */
export type AdEvent = {
  recorded: boolean;
  charged: number;
  destination: { product_id: string; url: string } | null;
};
