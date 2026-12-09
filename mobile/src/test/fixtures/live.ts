import type { Page } from "@/api/types";
import type { LiveChatMessage, LiveStreamDto } from "@/features/live/api/types";

export function makeLiveStream(overrides: Partial<LiveStreamDto> = {}): LiveStreamDto {
  return {
    id: "l1",
    author: { id: "u1", username: "ada", display_name: "Ada L", avatar_url: null },
    title: "Building in public",
    description: "Rust all night",
    status: "live",
    viewer_count: 12,
    started_at: "2026-12-10T20:00:00Z",
    ended_at: null,
    hls_url: "https://cdn.test/live/l1/index.m3u8",
    thumbnail_url: null,
    video_id: null,
    ...overrides,
  };
}

export const makeEndedStream = (overrides: Partial<LiveStreamDto> = {}) =>
  makeLiveStream({ status: "ended", ended_at: "2026-12-10T21:00:00Z", viewer_count: 0, video_id: "v77", ...overrides });

export function makeChatMessage(overrides: Partial<LiveChatMessage> = {}): LiveChatMessage {
  return {
    id: "m1",
    body: "hello 👋",
    created_at: "2026-12-10T20:01:00Z",
    author: { id: "u2", username: "bob", avatar_url: null },
    can_delete: false,
    ...overrides,
  };
}

export const livePage = (items: LiveStreamDto[]): Page<LiveStreamDto> => ({ items, next_cursor: null });
