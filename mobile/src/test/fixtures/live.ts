import type { Page } from "@/api/types";
import type { LiveChatMessage, LiveStreamDto } from "@/features/live/api/types";

/** Shapes mirror the backend's `features/live/dto.rs`. */
export function makeLiveStream(overrides: Partial<LiveStreamDto> = {}): LiveStreamDto {
  return {
    id: "l1",
    title: "Building in public",
    status: "live",
    owner: { id: "u9", username: "grace", display_name: "Grace H" },
    started_at: "2026-12-10T20:00:00Z",
    ended_at: null,
    playback_url: "https://cdn.test/live/l1/index.m3u8",
    viewer_count: 12,
    vod_video_id: null,
    ...overrides,
  };
}

export const makeEndedStream = (overrides: Partial<LiveStreamDto> = {}) =>
  makeLiveStream({ status: "ended", ended_at: "2026-12-10T21:00:00Z", viewer_count: 0, vod_video_id: "v77", ...overrides });

export function makeChatMessage(overrides: Partial<LiveChatMessage> = {}): LiveChatMessage {
  return {
    id: 1,
    body: "hello 👋",
    created_at: "2026-12-10T20:01:00Z",
    author: { id: "u2", username: "bob", display_name: null },
    ...overrides,
  };
}

export const livePage = (items: LiveStreamDto[]): Page<LiveStreamDto> => ({ items, next_cursor: null });
