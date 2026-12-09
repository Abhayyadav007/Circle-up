import type { Sponsored } from "@/features/ads/api/types";

/**
 * Shared wire types. These mirror the backend `dto.rs` structs 1:1 — when a
 * backend DTO changes, change it here in the same PR.
 */

export type Page<T> = {
  items: T[];
  next_cursor: string | null;
};

export type PostAuthor = {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
};

/** Resized JPEG renditions (thumb 320px wide, medium 1080px wide). Null on old posts. */
export type ImageVariants = {
  thumb_url: string;
  medium_url: string;
};

export type PostView = {
  id: string;
  caption: string;
  /** The original upload; always present. Prefer `image_variants` for display. */
  image_url: string;
  image_variants: ImageVariants | null;
  created_at: string;
  author: PostAuthor;
  like_count: number;
  comment_count: number;
  liked_by_me: boolean;
  /** Present only on items served as ads. */
  sponsored?: Sponsored | null;
};

export type CommentView = {
  id: string;
  body: string;
  created_at: string;
  author: { id: string; username: string; avatar_url: string | null };
  /** Top-level comment this replies to; null for top-level comments. */
  parent_id?: string | null;
  /** Number of replies (always 0 for a reply). */
  reply_count?: number;
  can_delete: boolean;
};

export type ProfileCounts = {
  posts: number;
  followers: number;
  following: number;
};

export type ProfileResponse = {
  id: string;
  username: string;
  display_name: string | null;
  bio: string;
  avatar_url: string | null;
  created_at: string;
  counts: ProfileCounts;
  is_following: boolean | null;
  is_me: boolean;
};

export type UserSummary = {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
};

export type PresignedUpload = {
  url: string;
  method: "PUT";
  headers: [string, string][];
  key: string;
  expires_in: number;
};

// --- Videos (mirrors backend/src/features/videos/dto.rs) -------------------

export type VideoKind = "reel" | "video";
export type VideoVisibility = "public" | "unlisted" | "private";
export type VideoStatus = "uploaded" | "processing" | "ready" | "failed";

export type VideoAuthor = {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
};

export type VideoDto = {
  id: string;
  author: VideoAuthor;
  kind: VideoKind;
  title: string;
  description: string;
  status: VideoStatus;
  visibility: VideoVisibility;
  thumbnail_url: string | null;
  hls_url: string | null;
  duration_ms: number | null;
  width: number | null;
  height: number | null;
  published_at: string | null;
  like_count: number;
  comment_count: number;
  view_count: number;
  viewer_has_liked: boolean;
  /** Present only on items served as ads. */
  sponsored?: Sponsored | null;
};

/** `POST /videos/uploads` body. */
export type CreateVideoUploadRequest = {
  kind: VideoKind;
  title: string;
  size_bytes: number;
  duration_ms?: number;
  content_type?: "video/mp4" | "video/quicktime";
  description?: string;
  visibility?: VideoVisibility;
};

/** `POST /videos/uploads` response (201). `upload_headers` is a list of [name, value] pairs. */
export type CreateVideoUploadResponse = {
  video_id: string;
  source_key: string;
  upload_url: string;
  upload_method: "PUT";
  upload_headers: [string, string][];
  expires_in: number;
};
/** `POST /videos/{id}/views` response. */
export type RecordViewResponse = { counted: boolean };

/** `POST|DELETE /videos/{id}/like` response. */
export type VideoLikeResponse = { liked: boolean; like_count: number };

/**
 * One `/feed` card. Posts carry `kind: "post"` (older servers omit it); reels and
 * long videos are a `VideoDto` whose own `kind` is "reel" | "video".
 */
export type FeedItem = (PostView & { kind?: "post" }) | VideoDto;

export const isVideoItem = (item: FeedItem): item is VideoDto => item.kind === "reel" || item.kind === "video";
