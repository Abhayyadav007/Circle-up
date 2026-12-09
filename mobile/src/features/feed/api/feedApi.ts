import { apiClient } from "@/api/client";
import type { FeedItem, Page } from "@/api/types";

export const feedApi = {
  async page(
    scope: "home" | "explore",
    cursor?: string,
    limit = 15,
  ): Promise<Page<FeedItem>> {
    const path = scope === "home" ? "/feed" : "/feed/explore";
    const { data } = await apiClient.get<Page<FeedItem>>(path, {
      params: { cursor, limit },
    });
    return data;
  },
};
