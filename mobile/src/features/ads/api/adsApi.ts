import { apiClient } from "@/api/client";
import type { Page } from "@/api/types";

import type {
  AdEvent,
  Campaign,
  CampaignStats,
  CreateCampaignInput,
  Credits,
  Creative,
  CreativeInput,
  StatsRange,
  UpdateCampaignInput,
} from "./types";

export const adsApi = {
  credits: () => apiClient.get<Credits>("/ads/credits").then((r) => r.data),
  /** Only works when the server enables test grants (`ADS_TEST_GRANTS`). */
  grant: (amount: number) => apiClient.post<Credits>("/ads/credits/grant", { amount }).then((r) => r.data),

  campaigns: (cursor?: string) =>
    apiClient.get<Page<Campaign>>("/ads/campaigns", { params: { cursor, limit: 20 } }).then((r) => r.data),
  campaign: (id: string) => apiClient.get<Campaign>(`/ads/campaigns/${id}`).then((r) => r.data),
  createCampaign: (input: CreateCampaignInput) => apiClient.post<Campaign>("/ads/campaigns", input).then((r) => r.data),
  updateCampaign: (id: string, input: UpdateCampaignInput) =>
    apiClient.patch<Campaign>(`/ads/campaigns/${id}`, input).then((r) => r.data),
  /** DELETE archives and refunds unspent credits. */
  archiveCampaign: (id: string) => apiClient.delete(`/ads/campaigns/${id}`).then(() => undefined),

  addCreative: (campaignId: string, input: CreativeInput) =>
    apiClient.post<Creative>(`/ads/campaigns/${campaignId}/creatives`, input).then((r) => r.data),
  deactivateCreative: (id: string) => apiClient.delete(`/ads/creatives/${id}`).then(() => undefined),

  stats: (id: string, range: StatsRange) =>
    apiClient.get<CampaignStats>(`/ads/campaigns/${id}/stats`, { params: { range } }).then((r) => r.data),

  impression: (serveId: string) => apiClient.post<AdEvent>(`/ads/serves/${serveId}/impression`).then((r) => r.data),
  click: (serveId: string) => apiClient.post<AdEvent>(`/ads/serves/${serveId}/click`).then((r) => r.data),
};
