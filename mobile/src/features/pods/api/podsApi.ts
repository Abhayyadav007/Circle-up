import { apiClient } from "@/api/client";

import { normalizeInviteCode } from "../invite";
import type {
  Ban,
  Channel,
  ChannelKind,
  CreatePodInput,
  Member,
  Page,
  Pod,
  PodMessage,
  PodRole,
  ReactionsResponse,
  UpdatePodInput,
} from "./types";

/** Bounded lists may come back as a bare array or a page; accept both. */
const unwrap = <T>(data: T[] | Page<T>): T[] => (Array.isArray(data) ? data : data.items);

const get = <T>(url: string, params?: Record<string, unknown>) =>
  apiClient.get<T>(url, { params }).then((r) => r.data);
const post = <T>(url: string, body?: unknown) => apiClient.post<T>(url, body).then((r) => r.data);
const patch = <T>(url: string, body?: unknown) => apiClient.patch<T>(url, body).then((r) => r.data);
const del = <T = void>(url: string) => apiClient.delete<T>(url).then((r) => r.data);

export const podsApi = {
  // --- pods
  mine: (cursor?: string, limit = 20) => get<Page<Pod>>("/pods/mine", { cursor, limit }),
  discover: ({ q, cursor, limit = 20 }: { q?: string; cursor?: string; limit?: number } = {}) =>
    get<Page<Pod>>("/pods/discover", { q, cursor, limit }),
  get: (id: string) => get<Pod>(`/pods/${id}`),
  create: (input: CreatePodInput) => post<Pod>("/pods", input),
  update: (id: string, input: UpdatePodInput) => patch<Pod>(`/pods/${id}`, input),
  remove: (id: string) => del(`/pods/${id}`),
  rotateInvite: (id: string) => post<{ invite_code: string }>(`/pods/${id}/invite/rotate`),
  joinByCode: (code: string) => post<Pod>("/pods/join", { invite_code: normalizeInviteCode(code) }),
  join: (id: string) => post<Pod>(`/pods/${id}/join`),
  leave: (id: string) => post<void>(`/pods/${id}/leave`),

  // --- members & moderation
  members: (id: string, cursor?: string) => get<Page<Member>>(`/pods/${id}/members`, { cursor, limit: 50 }),
  setRole: (id: string, userId: string, role: Exclude<PodRole, "owner">) =>
    patch<void>(`/pods/${id}/members/${userId}`, { role }),
  kick: (id: string, userId: string) => post<void>(`/pods/${id}/members/${userId}/kick`),
  mute: (id: string, userId: string, minutes: number) =>
    post<void>(`/pods/${id}/members/${userId}/mute`, { minutes }),
  unmute: (id: string, userId: string) => del(`/pods/${id}/members/${userId}/mute`),
  bans: (id: string) => get<Ban[] | Page<Ban>>(`/pods/${id}/bans`).then(unwrap),
  ban: (id: string, userId: string, reason?: string) =>
    post<void>(`/pods/${id}/bans`, { user_id: userId, reason }),
  unban: (id: string, userId: string) => del(`/pods/${id}/bans/${userId}`),

  // --- channels
  channels: (podId: string) => get<Channel[] | Page<Channel>>(`/pods/${podId}/channels`).then(unwrap),
  createChannel: (podId: string, input: { name: string; kind: ChannelKind }) =>
    post<Channel>(`/pods/${podId}/channels`, input),
  renameChannel: (channelId: string, name: string) => patch<Channel>(`/pods/channels/${channelId}`, { name }),
  deleteChannel: (channelId: string) => del(`/pods/channels/${channelId}`),

  // --- messages
  messages: (channelId: string, cursor?: string, limit = 30) =>
    get<Page<PodMessage>>(`/pods/channels/${channelId}/messages`, { cursor, limit }),
  changes: (channelId: string, since: string, cursor?: string, limit = 50) =>
    get<Page<PodMessage>>(`/pods/channels/${channelId}/changes`, { since, cursor, limit }),
  send: (channelId: string, input: { body: string; reply_to_id?: string | null; client_nonce?: string }) =>
    post<PodMessage>(`/pods/channels/${channelId}/messages`, input),
  markRead: (channelId: string, messageId: string) =>
    post<void>(`/pods/channels/${channelId}/read`, { message_id: messageId }),
  edit: (messageId: string, body: string) => patch<PodMessage>(`/pods/messages/${messageId}`, { body }),
  deleteMessage: (messageId: string) => del(`/pods/messages/${messageId}`),
  react: (messageId: string, emoji: string) =>
    apiClient.put<ReactionsResponse>(`/pods/messages/${messageId}/reactions/${encodeURIComponent(emoji)}`).then((r) => r.data),
  unreact: (messageId: string, emoji: string) =>
    del<ReactionsResponse>(`/pods/messages/${messageId}/reactions/${encodeURIComponent(emoji)}`),
};
