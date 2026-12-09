import { useCallback, useEffect, useRef, useState } from "react";

import { liveApi } from "../api/liveApi";
import type { LiveChatMessage } from "../api/types";
import { mergeChat } from "../lib/chatMerge";

export const CHAT_POLL_MS = 2_000;
export const CHAT_MAX_LEN = 500;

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

  useEffect(() => {
    cursor.current = undefined;
    setMessages([]);
  }, [streamId]);

  useEffect(() => {
    if (!enabled) return;
    let alive = true;

    const poll = async () => {
      if (inFlight.current) return;
      inFlight.current = true;
      try {
        const page = await liveApi.chat(streamId, cursor.current);
        if (!alive) return;
        if (page.next_cursor) cursor.current = page.next_cursor;
        setMessages((prev) => mergeChat(prev, page.items));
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
        return true;
      } catch {
        return false;
      }
    },
    [streamId],
  );

  const remove = useCallback(
    async (messageId: string) => {
      await liveApi.deleteChat(streamId, messageId);
      setMessages((prev) => mergeChat(prev, [], 200, [messageId]));
    },
    [streamId],
  );

  return { messages, failing, send, remove };
}
