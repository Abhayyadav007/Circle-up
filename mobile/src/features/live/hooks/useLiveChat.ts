import { useCallback, useEffect, useRef, useState } from "react";

import { liveApi } from "../api/liveApi";
import type { LiveChatMessage } from "../api/types";
import { mergeChat } from "../lib/chatMerge";

export const CHAT_POLL_MS = 2_000;
export const CHAT_MAX_LEN = 500;
/** Every Nth poll reloads the latest page, which is how deleted messages disappear. */
const RESYNC_EVERY = 15;
const RESYNC_LIMIT = 100;

function sendErrorText(err: unknown): string {
  const { status, message } = (err ?? {}) as { status?: number; message?: string };
  if (status === 403) return "You've been muted in this chat.";
  if (status === 409) return "This stream has ended.";
  if (status === 429 && message) return message;
  return "Couldn't send — try again.";
}

/**
 * Chat by polling (no WebSocket): asks for messages after the last cursor every 2 s,
 * never overlapping polls. `failing` turns true after 3 consecutive errors so the UI
 * can show a banner; polling keeps going and recovers on its own.
 */
export function useLiveChat(streamId: string, { enabled = true }: { enabled?: boolean } = {}) {
  const [messages, setMessages] = useState<LiveChatMessage[]>([]);
  const [failing, setFailing] = useState(false);
  const cursor = useRef<string | undefined>(undefined);
  const inFlight = useRef(false);
  const errors = useRef(0);
  const polls = useRef(0);
  const [sendError, setSendError] = useState<string | null>(null);

  useEffect(() => {
    cursor.current = undefined;
    polls.current = 0;
    setMessages([]);
  }, [streamId]);

  useEffect(() => {
    if (!enabled) return;
    let alive = true;

    const poll = async () => {
      if (inFlight.current) return;
      inFlight.current = true;
      const n = polls.current++;
      const resync = n > 0 && n % RESYNC_EVERY === 0;
      try {
        const page = resync
          ? await liveApi.chat(streamId, undefined, RESYNC_LIMIT)
          : await liveApi.chat(streamId, cursor.current);
        if (!alive) return;
        if (page.next_cursor) cursor.current = page.next_cursor;
        setMessages((prev) => (resync ? page.items : mergeChat(prev, page.items)));
        errors.current = 0;
        setFailing(false);
      } catch {
        if (!alive) return;
        errors.current += 1;
        if (errors.current >= 3) setFailing(true);
      } finally {
        inFlight.current = false;
      }
    };

    void poll();
    const id = setInterval(poll, CHAT_POLL_MS);
    return () => {
      alive = false;
      clearInterval(id);
    };
  }, [streamId, enabled]);

  const send = useCallback(
    async (draft: string): Promise<boolean> => {
      const body = draft.trim();
      if (!body || body.length > CHAT_MAX_LEN) return false;
      try {
        const sent = await liveApi.sendChat(streamId, body);
        setMessages((prev) => mergeChat(prev, [sent]));
        setSendError(null);
        return true;
      } catch (err) {
        setSendError(sendErrorText(err));
        return false;
      }
    },
    [streamId],
  );

  const remove = useCallback(
    async (messageId: number) => {
      await liveApi.deleteChat(streamId, messageId);
      setMessages((prev) => mergeChat(prev, [], 200, [messageId]));
    },
    [streamId],
  );

  return { messages, failing, sendError, send, remove };
}
