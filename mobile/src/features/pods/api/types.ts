/**
 * Wire types for the Pods API. Source of truth: backend `features/pods/dto.rs` and
 * docs/superpowers/specs/2026-12-10-pods-design.md. Field names not spelled out in that
 * doc are inferred from its vocabulary and are listed in the mobile design doc
 * ("Reconciliation"); this file is the only place to change if they differ.
 */
import type { Page } from "@/api/types";

export type { Page };

export type PodVisibility = "public" | "private";
export type PodRole = "owner" | "admin" | "member";
export type ChannelKind = "text" | "announcement";

/** The fixed reaction set (server rejects anything else). */
export const REACTION_EMOJIS = ["👍", "❤️", "😂", "😮", "😢", "🎉", "🔥", "👀"] as const;
export const MESSAGE_MAX_CHARS = 4000;
export const POD_NAME_MAX = 50;
export const POD_DESCRIPTION_MAX = 500;
export const CHANNEL_NAME_MAX = 32;

export type PodUser = {
  id: string;
  username: string;
  display_name: string | null;
  avatar_url: string | null;
};

export type Pod = {
  id: string;
  name: string;
  description: string;
  icon_url: string | null;
  visibility: PodVisibility;
  owner_id: string;
  member_count: number;
  is_member: boolean;
  /** Caller's role; null when not a member. */
  my_role: PodRole | null;
  /** Visible to members only. */
  invite_code: string | null;
  unread_count: number;
  mention_count: number;
  created_at: string;
};

export type Channel = {
  id: string;
  pod_id: string;
  name: string;
  kind: ChannelKind;
  position: number;
  /** Present for members; 0 otherwise. Capped at 100 by the server. */
  unread_count: number;
  mention_count: number;
};

export type Reaction = { emoji: string; count: number; me: boolean };
/** Reaction as pushed over the socket: counts only (no per-viewer `me`). */
export type ReactionCount = { emoji: string; count: number };

/** Parent of a reply as embedded in `MessageDto.reply_to` (first 100 chars; empty once deleted). */
export type ReplyRef = {
  id: string;
  author_username: string | null;
  body_preview: string;
  deleted: boolean;
};

export type Mention = { id: string; username: string };

export type PodMessage = {
  id: string;
  channel_id: string;
  pod_id: string;
  author: PodUser;
  /** Empty string once deleted (soft delete tombstone). */
  body: string;
  reply_to: ReplyRef | null;
  mentions: Mention[];
  reactions: Reaction[];
  client_nonce: string | null;
  created_at: string;
  updated_at: string;
  edited_at: string | null;
  deleted: boolean;
};

/** Response of the reaction PUT/DELETE: the message's full reaction list (with the caller's `me`). */
export type ReactionsResponse = { message_id?: string; reactions: Reaction[] };

export type Member = {
  user: PodUser;
  role: PodRole;
  online: boolean;
  muted_until: string | null;
  joined_at: string;
};

export type Ban = { user: PodUser; reason: string | null; banned_by?: string | null; created_at: string };

export type CreatePodInput = {
  name: string;
  description?: string;
  visibility: PodVisibility;
};

export type UpdatePodInput = Partial<Pick<Pod, "name" | "description" | "visibility">> & {
  icon_key?: string | null;
};

// --- WebSocket frames -------------------------------------------------------
export type ServerFrame =
  | { type: "ready" }
  | { type: "subscribed"; channel_id: string }
  | { type: "unsubscribed"; channel_id: string }
  | { type: "error"; code: string; message: string }
  | { type: "pong" }
  | { type: "message.created"; channel_id: string; message: PodMessage }
  | { type: "message.updated"; channel_id: string; message: PodMessage }
  | { type: "message.deleted"; channel_id: string; message_id: string }
  | { type: "reaction.updated"; channel_id: string; message_id: string; reactions: ReactionCount[] }
  | { type: "typing"; channel_id: string; user_id: string; username: string }
  | { type: "presence"; pod_id: string; user_id: string; online: boolean }
  | { type: "member.removed"; pod_id: string; user_id: string; reason: string }
  | { type: "resync"; channel_id: string }
  | { type: "channel.deleted"; channel_id: string };
