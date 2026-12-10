/** Wire types for `/live/*`; mirrors the backend's `features/live/dto.rs`. */
export type LiveStatus = "live" | "ended";

export type LivePerson = { id: string; username: string; display_name: string | null };

export type LiveStreamDto = {
  id: string;
  title: string;
  status: LiveStatus;
  owner: LivePerson;
  started_at: string;
  ended_at: string | null;
  /** HLS playlist; null until the first chunk arrives. */
  playback_url: string | null;
  viewer_count: number;
  /** The recording, once the stream ended with at least one chunk. */
  vod_video_id: string | null;
};

export type LiveChatMessage = {
  id: number;
  body: string;
  created_at: string;
  author: LivePerson;
};

/** Oldest first; poll again with `next_cursor`. */
export type LiveChatPage = { items: LiveChatMessage[]; next_cursor: string | null };

export type CreateLiveStreamRequest = { title: string };
export type HeartbeatResponse = { viewer_count: number };
