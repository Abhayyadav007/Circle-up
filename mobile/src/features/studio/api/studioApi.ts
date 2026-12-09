import { apiClient } from "@/api/client";
import type { Page } from "@/api/types";

import type {
  AnalyticsRange,
  AnalyticsResponse,
  ContentFilter,
  ContentItem,
  DashboardResponse,
  StudioComment,
  StudioSettings,
  UpdateSettings,
} from "./types";

const PAGE_SIZE = 20;

export const studioApi = {
  dashboard: () => apiClient.get<DashboardResponse>("/studio/dashboard").then((r) => r.data),

  content: (filter: ContentFilter, cursor?: string) =>
    apiClient
      .get<Page<ContentItem>>("/studio/content", {
        params: { kind: filter.kind, visibility: filter.visibility, cursor, limit: PAGE_SIZE },
      })
      .then((r) => r.data),

  analytics: (range: AnalyticsRange) =>
    apiClient
      .get<AnalyticsResponse>("/studio/analytics", { params: { range } })
      .then((r) => r.data),

  comments: (cursor?: string) =>
    apiClient
      .get<Page<StudioComment>>("/studio/comments", { params: { cursor, limit: PAGE_SIZE } })
      .then((r) => r.data),

  settings: () => apiClient.get<StudioSettings>("/studio/settings").then((r) => r.data),

  updateSettings: (patch: UpdateSettings) =>
    apiClient.patch<StudioSettings>("/studio/settings", patch).then((r) => r.data),

  /** Videos and reels live under /videos; image posts under /posts. */
  deleteContent: (item: { id: string; kind: ContentItem["kind"] }) =>
    apiClient.delete(item.kind === "post" ? `/posts/${item.id}` : `/videos/${item.id}`),

  deleteComment: (id: string) => apiClient.delete(`/comments/${id}`),
};
