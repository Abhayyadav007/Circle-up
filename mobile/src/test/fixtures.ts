import type { CommentView, VideoDto } from "@/api/types";

export function makeVideo(overrides: Partial<VideoDto> = {}): VideoDto {
  return {
    id: "v1",
    author: { id: "u1", username: "ada", display_name: "Ada L", avatar_url: null },
    kind: "video",
    title: "Learning Rust",
    description: "A tour",
    status: "ready",
    visibility: "public",
    thumbnail_url: "https://cdn.test/v1.jpg",
    hls_url: "https://cdn.test/v1/master.m3u8",
    duration_ms: 185_000,
    width: 1920,
    height: 1080,
    published_at: "2026-12-01T10:00:00Z",
    like_count: 3,
    comment_count: 2,
    view_count: 1_200,
    viewer_has_liked: false,
    ...overrides,
  };
}

export function makeComment(overrides: Partial<CommentView> = {}): CommentView {
  return {
    id: "c1",
    body: "Nice one",
    created_at: "2026-12-02T10:00:00Z",
    author: { id: "u2", username: "bob", avatar_url: null },
    parent_id: null,
    reply_count: 0,
    can_delete: false,
    ...overrides,
  };
}
