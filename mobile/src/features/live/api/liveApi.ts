import { apiClient } from "@/api/client";
import type { Page } from "@/api/types";

import type {
  CreateLiveStreamRequest,
  HeartbeatResponse,
  LiveChatMessage,
  LiveChatPage,
  LiveStreamDto,
} from "./types";

export const liveApi = {
  create: (body: CreateLiveStreamRequest) =>
    apiClient.post<LiveStreamDto>("/live/streams", body).then((r) => r.data),

  /** Streams that are live right now. */
  liveNow: (cursor?: string, limit = 10) =>
    apiClient.get<Page<LiveStreamDto>>("/live/streams", { params: { cursor, limit } }).then((r) => r.data),

  get: (id: string) => apiClient.get<LiveStreamDto>(`/live/streams/${id}`).then((r) => r.data),

  end: (id: string) => apiClient.post<LiveStreamDto>(`/live/streams/${id}/end`).then((r) => r.data),

  /** Messages after `cursor`; without one, the latest `limit`. */
  chat: (id: string, cursor?: string, limit = 50) =>
    apiClient.get<LiveChatPage>(`/live/streams/${id}/chat`, { params: { cursor, limit } }).then((r) => r.data),

  sendChat: (id: string, body: string) =>
    apiClient.post<LiveChatMessage>(`/live/streams/${id}/chat`, { body }).then((r) => r.data),

  deleteChat: (id: string, messageId: number) =>
    apiClient.delete(`/live/streams/${id}/chat/${messageId}`).then(() => undefined),

  mute: (id: string, userId: string) =>
    apiClient.post(`/live/streams/${id}/mutes`, { user_id: userId }).then(() => undefined),

  report: (messageId: number, reason: string) =>
    apiClient.post(`/live/chat/${messageId}/report`, { reason }).then(() => undefined),

  heartbeat: (id: string) =>
    apiClient.post<HeartbeatResponse>(`/live/streams/${id}/heartbeat`).then((r) => r.data),
};
