/** Wire types for `/live/*` (PROVISIONAL: see the design doc's "Provisional contract"). */
import type { VideoAuthor } from "@/api/types";

export type LiveStatus = "live" | "ended";

export type LiveStreamDto = {
  id: string;
  author: VideoAuthor;
  title: string;
  description: string;
  status: LiveStatus;
  viewer_count: number;
  started_at: string;
  ended_at: string | null;
  /** Sliding-window playlist while live, `#EXT-X-ENDLIST` once ended. */
  hls_url: string | null;
  thumbnail_url: string | null;
  /** The VOD row created by ending the stream. */
  video_id: string | null;
};

export type LiveChatMessage = {
  id: string;
  body: string;
  created_at: string;
  author: { id: string; username: string; avatar_url: string | null };
  can_delete: boolean;
};

export type CreateLiveStreamRequest = { title: string; description?: string };
export type HeartbeatResponse = { viewer_count: number };
