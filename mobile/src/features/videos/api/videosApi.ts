import { apiClient } from "@/api/client";
import type {
  CommentView,
  Page,
  RecordViewResponse,
  VideoDto,
  VideoLikeResponse,
} from "@/api/types";

export const videosApi = {
  list: ({ cursor, q, limit = 12 }: { cursor?: string; q?: string; limit?: number } = {}) =>
    apiClient.get<Page<VideoDto>>("/videos", { params: { cursor, q, limit } }).then((r) => r.data),

  reels: (cursor?: string, limit = 12) =>
    apiClient.get<Page<VideoDto>>("/reels", { params: { cursor, limit } }).then((r) => r.data),

  get: (id: string) => apiClient.get<VideoDto>(`/videos/${id}`).then((r) => r.data),

  recordView: (id: string, watchedMs: number) =>
    apiClient
      .post<RecordViewResponse>(`/videos/${id}/views`, { watched_ms: watchedMs })
      .then((r) => r.data),

  like: (id: string) => apiClient.post<VideoLikeResponse>(`/videos/${id}/like`).then((r) => r.data),
  unlike: (id: string) => apiClient.delete<VideoLikeResponse>(`/videos/${id}/like`).then((r) => r.data),

  comments: (id: string, cursor?: string) =>
    apiClient
      .get<Page<CommentView>>(`/videos/${id}/comments`, { params: { cursor, limit: 20 } })
      .then((r) => r.data),

  addComment: (id: string, body: string) =>
    apiClient.post<CommentView>(`/videos/${id}/comments`, { body }).then((r) => r.data),

  replies: (commentId: string, cursor?: string) =>
    apiClient
      .get<Page<CommentView>>(`/comments/${commentId}/replies`, { params: { cursor, limit: 20 } })
      .then((r) => r.data),

  reply: (commentId: string, body: string) =>
    apiClient.post<CommentView>(`/comments/${commentId}/replies`, { body }).then((r) => r.data),
};
