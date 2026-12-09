/**
 * Wire types for `/studio/*`. Mirror of backend/src/features/studio/dto.rs
 * (the code, not the plan, is the source of truth). Counts are never null.
 */

export type ContentKind = "reel" | "video" | "post";
export type Visibility = "public" | "unlisted" | "private";
export type AnalyticsRange = "7d" | "28d" | "90d";

export type ContentItem = {
  id: string;
  kind: ContentKind;
  /** Video title, or the post's caption. */
  title: string;
  /** null for posts. */
  status: "uploaded" | "processing" | "ready" | "failed" | null;
  /** null for posts. */
  visibility: Visibility | null;
  thumbnail_url: string | null;
  created_at: string;
  published_at: string | null;
  duration_ms: number | null;
  /** null for posts (no view tracking). */
  view_count: number | null;
  like_count: number;
  comment_count: number;
  failure_reason: string | null;
  /** True for the VOD recording of a finished live stream (PROVISIONAL, see live design doc). */
  was_live?: boolean;
  can_edit: boolean;
  can_delete: boolean;
};

export type RangeTotals = {
  views: number;
  watch_time_ms: number;
  subscribers_gained: number;
};

export type StudioComment = {
  id: string;
  body: string;
  created_at: string;
  parent_id: string | null;
  author: { id: string; username: string; avatar_url: string | null };
  target: { kind: ContentKind; id: string; title: string };
};

export type DashboardResponse = {
  subscribers: number;
  totals: { views: number; watch_time_ms: number; videos: number; posts: number };
  last_28_days: RangeTotals;
  recent_content: ContentItem[];
  latest_comments: StudioComment[];
};

export type SeriesPoint = { date: string; views: number; watch_time_ms: number };

export type TopContent = {
  id: string;
  kind: ContentKind;
  title: string;
  thumbnail_url: string | null;
  views: number;
  watch_time_ms: number;
};

export type AnalyticsResponse = {
  totals: RangeTotals;
  series: SeriesPoint[];
  top_content: TopContent[];
};

export type StudioSettings = {
  display_name: string | null;
  bio: string;
  avatar_key: string | null;
  avatar_url: string | null;
  banner_key: string | null;
  banner_url: string | null;
  default_visibility: Visibility;
};

/** Absent = keep; null clears nullable fields. */
export type UpdateSettings = Partial<{
  display_name: string | null;
  bio: string;
  avatar_key: string | null;
  banner_key: string | null;
  default_visibility: Visibility;
}>;

export type ContentFilter = { kind?: ContentKind; visibility?: Visibility };
