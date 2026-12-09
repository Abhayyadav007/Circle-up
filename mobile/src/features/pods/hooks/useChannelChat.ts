import { useCallback, useEffect, useRef, useState } from "react";

import { podsApi } from "../api/podsApi";
import { MESSAGE_MAX_CHARS, type PodMessage, type PodUser, type ServerFrame } from "../api/types";
import {
  addOptimistic,
  applyDeleted,
  applyReactionCounts,
  markFailed,
  markPending,
  mergeMessages,
  removeLocal,
  setReactions,
  sinceCursor,
  type ChatMessage,
} from "../chat/messageList";
import { usePodsRealtime } from "../realtime/PodsRealtimeProvider";
import type { SocketStatus } from "../realtime/socket";

type Err = { status?: number; code?: string; message?: string };
const asErr = (e: unknown): Err => (e && typeof e === "object" ? (e as Err) : {});

const TYPING_THROTTLE_MS = 3_000;
const READ_DEBOUNCE_MS = 800;

let nonceCounter = 0;
/** Unique per send; the server de-duplicates retries by (channel, author, nonce). */
const newNonce = () => `${Date.now().toString(36)}-${(nonceCounter++).toString(36)}-${Math.random().toString(36).slice(2, 8)}`;

const validBody = (raw: string) => {
  const text = raw.trim();
  return text && Array.from(text).length <= MESSAGE_MAX_CHARS ? text : null;
};

export type ChatController = ReturnType<typeof useChannelChat>;

/**
 * Everything a chat screen needs for one channel: paged history, live updates over the
 * socket, REST catch-up after reconnects, optimistic sending with retry, and message
 * actions. List logic lives in the pure reducers in `chat/messageList`.
 */
export function useChannelChat({
  channelId,
  podId,
  me,
  typingTtlMs = 4_000,
}: {
  channelId: string;
  podId: string;
  me: PodUser;
  typingTtlMs?: number;
}) {
  const { socket, acquire } = usePodsRealtime();

  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const messagesRef = useRef<ChatMessage[]>([]);
  const update = useCallback((fn: (prev: ChatMessage[]) => ChatMessage[]) => {
    setMessages((prev) => {
      const next = fn(prev);
      messagesRef.current = next;
      return next;
    });
  }, []);

  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<Err | null>(null);
  const [forbidden, setForbidden] = useState(false);
  const [hasOlder, setHasOlder] = useState(false);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [typing, setTyping] = useState<string[]>([]);
  const [connection, setConnection] = useState<SocketStatus>(socket.status);
  const [removed, setRemoved] = useState(false);
  const [channelGone, setChannelGone] = useState(false);
  const [sendError, setSendError] = useState<{ code: string; message: string } | null>(null);
  const [actionError, setActionError] = useState<Err | null>(null);

  const cursorRef = useRef<string | null>(null);
  const loadingOlderRef = useRef(false);
  const channelRef = useRef(channelId);
  channelRef.current = channelId;
  const meRef = useRef(me);
  meRef.current = me;
  const typingTimers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const lastTypingSent = useRef(0);
  const readTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const scheduleRead = useCallback(() => {
    if (readTimer.current) clearTimeout(readTimer.current);
    const cid = channelRef.current;
    readTimer.current = setTimeout(() => {
      readTimer.current = null;
      const newest = [...messagesRef.current].reverse().find((m) => !m.id.startsWith("local:"));
      if (newest && cid === channelRef.current) podsApi.markRead(cid, newest.id).catch(() => undefined);
    }, READ_DEBOUNCE_MS);
  }, []);

  // ---- history -------------------------------------------------------------
  const load = useCallback(async () => {
    const cid = channelRef.current;
    setLoading(true);
    setError(null);
    try {
      const page = await podsApi.messages(cid);
      if (cid !== channelRef.current) return;
      cursorRef.current = page.next_cursor;
      setHasOlder(page.next_cursor !== null);
      update((prev) => mergeMessages(prev, page.items));
      const newest = page.items[0];
      if (newest) podsApi.markRead(cid, newest.id).catch(() => undefined);
    } catch (e) {
      if (cid !== channelRef.current) return;
      if (asErr(e).status === 403) setForbidden(true);
      else setError(asErr(e));
    } finally {
      if (cid === channelRef.current) setLoading(false);
    }
  }, [update]);

  useEffect(() => {
    // New channel: reset everything, then load.
    messagesRef.current = [];
    setMessages([]);
    cursorRef.current = null;
    loadingOlderRef.current = false;
    setHasOlder(false);
    setForbidden(false);
    setRemoved(false);
    setChannelGone(false);
    setSendError(null);
    setActionError(null);
    setTyping([]);
    void load();
  }, [channelId, load]);

  const loadOlder = useCallback(async () => {
    const cid = channelRef.current;
    const cursor = cursorRef.current;
    if (!cursor || loadingOlderRef.current) return;
    loadingOlderRef.current = true;
    setLoadingOlder(true);
    try {
      const page = await podsApi.messages(cid, cursor);
      if (cid !== channelRef.current) return;
      cursorRef.current = page.next_cursor;
      setHasOlder(page.next_cursor !== null);
      update((prev) => mergeMessages(prev, page.items));
    } catch (e) {
      if (cid === channelRef.current) setActionError(asErr(e));
    } finally {
      loadingOlderRef.current = false;
      if (cid === channelRef.current) setLoadingOlder(false);
    }
  }, [update]);

  // ---- catch-up after reconnect / resync -------------------------------------
  const catchUp = useCallback(async () => {
    const cid = channelRef.current;
    const since = sinceCursor(messagesRef.current);
    if (!since) return void load();
    try {
      let cursor: string | undefined;
      do {
        const page = await podsApi.changes(cid, since, cursor);
        if (cid !== channelRef.current) return;
        update((prev) => mergeMessages(prev, page.items));
        cursor = page.next_cursor ?? undefined;
      } while (cursor);
      scheduleRead();
    } catch {
      // Best effort: live events and the next reconnect will repair the list.
    }
  }, [load, scheduleRead, update]);

  // ---- realtime -----------------------------------------------------------------
  useEffect(() => {
    const cid = channelId;
    const release = acquire();
    setConnection(socket.status);

    const showTyping = (username: string) => {
      const timers = typingTimers.current;
      const existing = timers.get(username);
      if (existing) clearTimeout(existing);
      setTyping((t) => (t.includes(username) ? t : [...t, username]));
      timers.set(
        username,
        setTimeout(() => {
          timers.delete(username);
          setTyping((t) => t.filter((u) => u !== username));
        }, typingTtlMs),
      );
    };

    const onFrame = (raw: Record<string, unknown>) => {
      const f = raw as ServerFrame;
      switch (f.type) {
        case "message.created":
        case "message.updated":
          if (f.channel_id !== cid) return;
          update((prev) => mergeMessages(prev, [f.message]));
          if (f.type === "message.created") scheduleRead();
          return;
        case "message.deleted":
          if (f.channel_id === cid) update((prev) => applyDeleted(prev, f.message_id));
          return;
        case "reaction.updated":
          if (f.channel_id === cid) update((prev) => applyReactionCounts(prev, f.message_id, f.reactions));
          return;
        case "typing":
          if (f.channel_id === cid) showTyping(f.username);
          return;
        case "resync":
          if (f.channel_id === cid) void catchUp();
          return;
        case "channel.deleted":
          if (f.channel_id === cid) setChannelGone(true);
          return;
        case "member.removed":
          if (f.pod_id === podId && f.user_id === meRef.current.id) setRemoved(true);
          return;
        default:
          return;
      }
    };

    const subscribe = () => void socket.send({ type: "subscribe", channel_id: cid });
    const offFrame = socket.onFrame(onFrame);
    const offStatus = socket.onStatus((status, info) => {
      setConnection(status);
      if (status === "open") {
        subscribe();
        if (info?.reconnected) void catchUp();
      }
    });
    if (socket.status === "open") subscribe();

    const timers = typingTimers.current;
    return () => {
      if (socket.status === "open") socket.send({ type: "unsubscribe", channel_id: cid });
      offFrame();
      offStatus();
      timers.forEach(clearTimeout);
      timers.clear();
      if (readTimer.current) clearTimeout(readTimer.current);
      readTimer.current = null;
      release();
    };
  }, [socket, acquire, channelId, podId, typingTtlMs, update, catchUp, scheduleRead]);

  // ---- sending ----------------------------------------------------------------------
  const deliver = useCallback(
    async (nonce: string, text: string, replyToId: string | null) => {
      const cid = channelRef.current;
      try {
        const sent = await podsApi.send(cid, { body: text, reply_to_id: replyToId ?? undefined, client_nonce: nonce });
        if (cid === channelRef.current) update((prev) => mergeMessages(prev, [sent]));
      } catch (e) {
        if (cid !== channelRef.current) return;
        const err = asErr(e);
        update((prev) => markFailed(prev, nonce));
        setSendError({ code: err.code ?? "error", message: err.message ?? "Couldn't send" });
      }
    },
    [update],
  );

  const send = useCallback(
    async (body: string, replyToId?: string | null) => {
      const text = validBody(body);
      if (!text) return;
      const nonce = newNonce();
      setSendError(null);
      update((prev) =>
        addOptimistic(prev, { nonce, body: text, channelId: channelRef.current, author: meRef.current, replyToId, now: new Date().toISOString() }),
      );
      await deliver(nonce, text, replyToId ?? null);
    },
    [deliver, update],
  );

  const retry = useCallback(
    async (nonce: string) => {
      const m = messagesRef.current.find((x) => x.id === `local:${nonce}`);
      if (!m) return;
      setSendError(null);
      update((prev) => markPending(prev, nonce));
      await deliver(nonce, m.body, m.reply_to?.id ?? null);
    },
    [deliver, update],
  );

  const discard = useCallback((nonce: string) => update((prev) => removeLocal(prev, nonce)), [update]);

  const notifyTyping = useCallback(() => {
    const now = Date.now();
    if (now - lastTypingSent.current < TYPING_THROTTLE_MS) return;
    if (socket.send({ type: "typing", channel_id: channelRef.current })) lastTypingSent.current = now;
  }, [socket]);

  // ---- message actions ------------------------------------------------------------------
  const run = useCallback(async (fn: () => Promise<void>) => {
    setActionError(null);
    try {
      await fn();
    } catch (e) {
      setActionError(asErr(e));
    }
  }, []);

  const merge = useCallback((m: PodMessage) => update((prev) => mergeMessages(prev, [m])), [update]);

  const edit = useCallback(
    (id: string, body: string) =>
      run(async () => {
        const text = validBody(body);
        if (!text) return;
        merge(await podsApi.edit(id, text));
      }),
    [merge, run],
  );

  const remove = useCallback(
    (id: string) =>
      run(async () => {
        await podsApi.deleteMessage(id);
        update((prev) => applyDeleted(prev, id));
      }),
    [run, update],
  );

  const toggleReaction = useCallback(
    (id: string, emoji: string) =>
      run(async () => {
        const mine = messagesRef.current.find((m) => m.id === id)?.reactions.find((r) => r.emoji === emoji)?.me;
        const res = mine ? await podsApi.unreact(id, emoji) : await podsApi.react(id, emoji);
        update((prev) => setReactions(prev, id, res.reactions));
      }),
    [run, update],
  );

  return {
    messages,
    loading,
    error,
    forbidden,
    hasOlder,
    loadingOlder,
    typing,
    connection,
    removed,
    channelGone,
    sendError,
    actionError,
    reload: load,
    loadOlder,
    send,
    retry,
    discard,
    notifyTyping,
    edit,
    remove,
    toggleReaction,
  };
}
