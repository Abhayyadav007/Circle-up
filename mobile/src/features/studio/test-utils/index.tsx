import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render } from "@testing-library/react-native";
import type { ReactElement } from "react";
import { SafeAreaProvider } from "react-native-safe-area-context";

import type {
  AnalyticsResponse,
  ContentItem,
  DashboardResponse,
  StudioComment,
  StudioSettings,
} from "../api/types";

export function newClient() {
  return new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
}

export function wrapper(client = newClient()) {
  return function Wrapper({ children }: { children: React.ReactNode }) {
    return (
      <SafeAreaProvider
        initialMetrics={{
          frame: { x: 0, y: 0, width: 390, height: 844 },
          insets: { top: 0, left: 0, right: 0, bottom: 0 },
        }}
      >
        <QueryClientProvider client={client}>{children}</QueryClientProvider>
      </SafeAreaProvider>
    );
  };
}

export function renderScreen(ui: ReactElement, client = newClient()) {
  const Wrapper = wrapper(client);
  return { client, ...render(ui, { wrapper: Wrapper }) };
}

export const emptyDashboard: DashboardResponse = {
  subscribers: 0,
  totals: { views: 0, watch_time_ms: 0, videos: 0, posts: 0 },
  last_28_days: { views: 0, watch_time_ms: 0, subscribers_gained: 0 },
  recent_content: [],
  latest_comments: [],
};

export function contentItem(over: Partial<ContentItem> = {}): ContentItem {
  return {
    id: "v1",
    kind: "video",
    title: "My first video",
    status: "ready",
    visibility: "public",
    thumbnail_url: null,
    created_at: "2026-12-01T00:00:00Z",
    published_at: "2026-12-01T00:00:00Z",
    duration_ms: 65_000,
    view_count: 10,
    like_count: 2,
    comment_count: 1,
    failure_reason: null,
    can_edit: true,
    can_delete: true,
    ...over,
  };
}

export function studioComment(over: Partial<StudioComment> = {}): StudioComment {
  return {
    id: "c1",
    body: "Great video!",
    created_at: "2026-12-02T00:00:00Z",
    parent_id: null,
    author: { id: "u2", username: "fan", avatar_url: null },
    target: { kind: "video", id: "v1", title: "My first video" },
    ...over,
  };
}

export function analytics(over: Partial<AnalyticsResponse> = {}): AnalyticsResponse {
  return {
    totals: { views: 0, watch_time_ms: 0, subscribers_gained: 0 },
    series: [
      { date: "2026-12-01", views: 0, watch_time_ms: 0 },
      { date: "2026-12-02", views: 0, watch_time_ms: 0 },
    ],
    top_content: [],
    ...over,
  };
}

export const settingsFixture: StudioSettings = {
  display_name: "Ada",
  bio: "hello",
  avatar_key: null,
  avatar_url: null,
  banner_key: null,
  banner_url: null,
  default_visibility: "public",
};
