/**
 * Pure reducers for a channel's message list. Data is kept oldest → newest.
 * Optimistic messages have id `local:<nonce>` and `pending`/`failed` flags; the
 * server echoes the same `client_nonce`, which swaps them for the real message.
 */
import type { PodMessage, PodUser, ReactionCount } from "../api/types";

export type ChatMessage = PodMessage & { pending?: boolean; failed?: boolean };

const LOCAL = "local:";
export const isLocal = (m: { id: string }) => m.id.startsWith(LOCAL);
const t = (iso: string) => Date.parse(iso);

const byTimeThenId = (a: ChatMessage, b: ChatMessage) =>
  t(a.created_at) - t(b.created_at) || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);

/**
 * Server messages by (created_at, id); unconfirmed local messages stay pinned below them,
 * so a skewed device clock can never wedge a pending message into the middle of history.
 */
function sortMessages(list: ChatMessage[]): ChatMessage[] {
  return [...list.filter((m) => !isLocal(m)).sort(byTimeThenId), ...list.filter(isLocal).sort(byTimeThenId)];
}

/** Upsert `incoming` into `existing`: dedupe by id, swap optimistic copies, never go back in time. */
export function mergeMessages(existing: ChatMessage[], incoming: PodMessage[]): ChatMessage[] {
  const byId = new Map<string, ChatMessage>(existing.map((m) => [m.id, m]));
  for (const msg of incoming) {
    if (msg.client_nonce) byId.delete(LOCAL + msg.client_nonce);
    const prev = byId.get(msg.id);
    if (prev) {
      if (prev.deleted && !msg.deleted) continue; // a stale live copy must not resurrect a delete
      if (t(msg.updated_at) < t(prev.updated_at)) continue; // stale
    }
    byId.set(msg.id, msg);
  }
  return sortMessages([...byId.values()]);
}

export function addOptimistic(
  list: ChatMessage[],
  o: { nonce: string; body: string; channelId: string; author: PodUser; replyToId?: string | null; now: string },
): ChatMessage[] {
  const local: ChatMessage = {
    id: LOCAL + o.nonce,
    channel_id: o.channelId,
    pod_id: "",
    author: o.author,
    body: o.body,
    // Only the id matters locally; resolveReply fills the preview from the loaded list.
    reply_to: o.replyToId ? { id: o.replyToId, author_username: null, body_preview: "", deleted: false } : null,
    mentions: [],
    client_nonce: o.nonce,
    reactions: [],
    created_at: o.now,
    updated_at: o.now,
    edited_at: null,
    deleted: false,
    pending: true,
  };
  return sortMessages([...list.filter((m) => m.id !== local.id), local]);
}

export const markFailed = (list: ChatMessage[], nonce: string): ChatMessage[] =>
  list.map((m) => (m.id === LOCAL + nonce ? { ...m, pending: false, failed: true } : m));

export const markPending = (list: ChatMessage[], nonce: string): ChatMessage[] =>
  list.map((m) => (m.id === LOCAL + nonce ? { ...m, pending: true, failed: false } : m));

export const removeLocal = (list: ChatMessage[], nonce: string): ChatMessage[] =>
  list.filter((m) => m.id !== LOCAL + nonce);

/** Tombstone a message. `updated_at` is left alone: it must stay a server timestamp (it drives `since`). */
export const applyDeleted = (list: ChatMessage[], id: string): ChatMessage[] =>
  list.map((m) => (m.id === id ? { ...m, body: "", deleted: true } : m));

/** Replace a message's reactions with the server's list (it carries the caller's `me`). */
export const setReactions = (list: ChatMessage[], id: string, reactions: PodMessage["reactions"]): ChatMessage[] =>
  list.map((m) => (m.id === id ? { ...m, reactions } : m));

/** Socket reaction events carry counts only: keep my own `me` flag for emojis that remain. */
export function applyReactionCounts(list: ChatMessage[], id: string, counts: ReactionCount[]): ChatMessage[] {
  return list.map((m) => {
    if (m.id !== id) return m;
    const mine = new Set(m.reactions.filter((r) => r.me).map((r) => r.emoji));
    return {
      ...m,
      reactions: counts.filter((c) => c.count > 0).map((c) => ({ emoji: c.emoji, count: c.count, me: mine.has(c.emoji) })),
    };
  });
}

export type ResolvedReply = {
  id: string;
  authorName: string | null;
  body: string;
  deleted: boolean;
};

const nameOf = (u: PodUser) => u.display_name ?? u.username;

/** What a reply bubble shows for its parent: the loaded message if we have it (live), else the server preview. */
export function resolveReply(list: ChatMessage[], msg: PodMessage): ResolvedReply | null {
  const ref = msg.reply_to;
  if (!ref) return null;
  const loaded = list.find((m) => m.id === ref.id);
  if (loaded) return { id: loaded.id, authorName: nameOf(loaded.author), body: loaded.body, deleted: loaded.deleted };
  return { id: ref.id, authorName: ref.author_username, body: ref.body_preview, deleted: ref.deleted };
}

/** `since` value for REST catch-up: newest server-side change we have seen. */
export function sinceCursor(list: ChatMessage[]): string | null {
  let best: string | null = null;
  for (const m of list) {
    if (isLocal(m)) continue;
    if (best === null || t(m.updated_at) > t(best)) best = m.updated_at;
  }
  return best;
}
