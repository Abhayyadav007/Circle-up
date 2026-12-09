import type {
  AnalyticsResponse,
  ContentItem,
  DashboardResponse,
  StudioComment,
  StudioSettings,
} from "@/features/studio/api/types";

export const emptyDashboard: DashboardResponse = {
  subscribers: 0,
  totals: { views: 0, watch_time_ms: 0, videos: 0, posts: 0 },
  last_28_days: { views: 0, watch_time_ms: 0, subscribers_gained: 0 },
  recent_content: [],
  latest_comments: [],
};

export function makeContentItem(over: Partial<ContentItem> = {}): ContentItem {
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

export function makeStudioComment(over: Partial<StudioComment> = {}): StudioComment {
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

export function makeAnalytics(over: Partial<AnalyticsResponse> = {}): AnalyticsResponse {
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

export const populatedAnalytics = (range: "7d" | "28d" | "90d" = "28d"): AnalyticsResponse =>
  makeAnalytics({
    totals: { views: range === "7d" ? 40 : 400, watch_time_ms: 3_600_000, subscribers_gained: 5 },
    series: [
      { date: "2026-12-01", views: 10, watch_time_ms: 600_000 },
      { date: "2026-12-02", views: 30, watch_time_ms: 3_000_000 },
    ],
    top_content: [
      { id: "v1", kind: "video", title: "Learning Rust", thumbnail_url: null, views: 300, watch_time_ms: 2_000_000 },
    ],
  });

export function populatedDashboard(): DashboardResponse {
  return {
    subscribers: 12,
    totals: { views: 1500, watch_time_ms: 7_200_000, videos: 3, posts: 2 },
    last_28_days: { views: 400, watch_time_ms: 3_600_000, subscribers_gained: 5 },
    recent_content: [makeContentItem({ title: "Learning Rust" })],
    latest_comments: [makeStudioComment({ body: "Loved the tour" })],
  };
}

export const makeSettings = (over: Partial<StudioSettings> = {}): StudioSettings => ({
  display_name: "Ada",
  bio: "hello",
  avatar_key: null,
  avatar_url: null,
  banner_key: null,
  banner_url: null,
  default_visibility: "public",
  ...over,
});
