import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { FakeWebSocket } from "@/test/fakeWebSocket";
import { makeMessage, makePodUser } from "@/test/fixtures/pods";
import { http } from "@/test/mockHttp";

import { useChannelChat } from "../hooks/useChannelChat";
import { PodsRealtimeProvider } from "../realtime/PodsRealtimeProvider";
import { PodsSocket } from "../realtime/socket";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const me = makePodUser({ id: "me", username: "me" });
const msg = (n: number, over = {}) =>
  makeMessage({ id: `m${n}`, body: `msg ${n}`, created_at: `2026-12-10T10:00:0${n}Z`, updated_at: `2026-12-10T10:00:0${n}Z`, ...over });

let socket: PodsSocket;

function setup(opts: { channelId?: string; podId?: string; typingTtlMs?: number } = {}) {
  socket = new PodsSocket({
    url: async () => "ws://x/pods/ws?token=t",
    WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket,
    random: () => 0,
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <PodsRealtimeProvider socket={socket}>{children}</PodsRealtimeProvider>
  );
  const hook = renderHook(
    () => useChannelChat({ channelId: opts.channelId ?? "c1", podId: opts.podId ?? "p1", me, typingTtlMs: opts.typingTtlMs }),
    { wrapper },
  );
  return hook;
}

const openSocket = async () => {
  await waitFor(() => expect(FakeWebSocket.instances.length).toBeGreaterThan(0));
  act(() => FakeWebSocket.last().open());
};
const push = (frame: unknown) => act(() => FakeWebSocket.last().receive(frame));
const ids = (r: { current: { messages: { id: string }[] } }) => r.current.messages.map((m) => m.id);

beforeEach(() => {
  http.reset();
  FakeWebSocket.reset();
  // history is newest first
  http.on("GET", "/pods/channels/c1/messages", { items: [msg(3), msg(2), msg(1)], next_cursor: null });
  http.on("POST", "/pods/channels/c1/read", null);
});

describe("useChannelChat: history", () => {
  it("loads_history_oldest_to_newest_and_marks_the_newest_read", async () => {
    const { result } = setup();
    await waitFor(() => expect(ids(result)).toEqual(["m1", "m2", "m3"]));
    expect(result.current.loading).toBe(false);
    expect(result.current.hasOlder).toBe(false);
    await waitFor(() => expect(http.callsTo("POST", "/pods/channels/c1/read")[0]?.body).toEqual({ message_id: "m3" }));
  });

  it("pages_older_messages_with_the_cursor", async () => {
    http.on("GET", "/pods/channels/c1/messages", (req) =>
      req.params?.cursor === "older"
        ? { items: [msg(1)], next_cursor: null }
        : { items: [msg(3), msg(2)], next_cursor: "older" },
    );
    const { result } = setup();
    await waitFor(() => expect(ids(result)).toEqual(["m2", "m3"]));
    expect(result.current.hasOlder).toBe(true);
    await act(async () => {
      await result.current.loadOlder();
    });
    expect(ids(result)).toEqual(["m1", "m2", "m3"]);
    expect(result.current.hasOlder).toBe(false);
  });

  it("does_not_request_another_page_while_one_is_loading_or_none_remain", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.loadOlder();
    });
    expect(http.callsTo("GET", "/pods/channels/c1/messages")).toHaveLength(1);
  });

  it("an_empty_channel_is_an_empty_list_not_an_error", async () => {
    http.on("GET", "/pods/channels/c1/messages", { items: [], next_cursor: null });
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    expect(result.current.messages).toEqual([]);
    expect(result.current.error).toBeNull();
    expect(http.callsTo("POST", "/pods/channels/c1/read")).toHaveLength(0);
  });

  it("a_failed_load_exposes_the_error_and_retry_recovers", async () => {
    http.fail("GET", "/pods/channels/c1/messages", 500);
    const { result } = setup();
    await waitFor(() => expect(result.current.error).not.toBeNull());
    http.on("GET", "/pods/channels/c1/messages", { items: [msg(1)], next_cursor: null });
    await act(async () => {
      await result.current.reload();
    });
    expect(ids(result)).toEqual(["m1"]);
    expect(result.current.error).toBeNull();
  });

  it("a_403_on_load_marks_the_chat_forbidden", async () => {
    http.fail("GET", "/pods/channels/c1/messages", 403);
    const { result } = setup();
    await waitFor(() => expect(result.current.forbidden).toBe(true));
  });
});

describe("useChannelChat: realtime", () => {
  it("subscribes_once_the_socket_opens", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    expect(FakeWebSocket.last().sentFrames()).toContainEqual({ type: "subscribe", channel_id: "c1" });
  });

  it("switching_channels_unsubscribes_the_old_one_and_subscribes_the_new_one", async () => {
    http.on("GET", "/pods/channels/c2/messages", { items: [], next_cursor: null });
    const shared = new PodsSocket({ url: async () => "ws://x", WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket });
    const { result, rerender } = renderHook(({ channelId }: { channelId: string }) => useChannelChat({ channelId, podId: "p1", me }), {
      initialProps: { channelId: "c1" },
      wrapper: ({ children }: { children: ReactNode }) => <PodsRealtimeProvider socket={shared}>{children}</PodsRealtimeProvider>,
    });
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    rerender({ channelId: "c2" });
    const frames = FakeWebSocket.last().sentFrames();
    expect(frames).toContainEqual({ type: "unsubscribe", channel_id: "c1" });
    expect(frames).toContainEqual({ type: "subscribe", channel_id: "c2" });
  });

  it("appends_live_messages_dedupes_repeats_and_ignores_other_channels", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    push({ type: "message.created", channel_id: "c1", message: msg(4) });
    push({ type: "message.created", channel_id: "c1", message: msg(4) });
    push({ type: "message.created", channel_id: "other", message: msg(5, { channel_id: "other" }) });
    expect(ids(result)).toEqual(["m1", "m2", "m3", "m4"]);
  });

  it("applies_edits_deletes_and_reaction_counts", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    push({ type: "message.updated", channel_id: "c1", message: msg(2, { body: "edited", edited_at: "2026-12-10T10:05:00Z", updated_at: "2026-12-10T10:05:00Z" }) });
    push({ type: "message.deleted", channel_id: "c1", message_id: "m1" });
    push({ type: "reaction.updated", channel_id: "c1", message_id: "m3", reactions: [{ emoji: "🔥", count: 2 }] });
    const byId = Object.fromEntries(result.current.messages.map((m) => [m.id, m]));
    expect(byId.m2?.body).toBe("edited");
    expect(byId.m1?.deleted_at).not.toBeNull();
    expect(byId.m1?.body).toBe("");
    expect(byId.m3?.reactions).toEqual([{ emoji: "🔥", count: 2, me: false }]);
  });

  it("shows_typing_users_until_they_expire", async () => {
    const { result } = setup({ typingTtlMs: 60 });
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    push({ type: "typing", channel_id: "c1", user_id: "u7", username: "zed" });
    expect(result.current.typing).toEqual(["zed"]);
    await waitFor(() => expect(result.current.typing).toEqual([]));
  });

  it("flags_removal_when_i_am_kicked_and_when_the_channel_is_deleted", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    push({ type: "member.removed", channel_id: "x", pod_id: "p1", user_id: "someone-else", reason: "kick" });
    expect(result.current.removed).toBe(false);
    push({ type: "member.removed", pod_id: "p1", user_id: "me", reason: "kick" });
    expect(result.current.removed).toBe(true);
    push({ type: "channel.deleted", channel_id: "c1" });
    expect(result.current.channelGone).toBe(true);
  });

  it("sends_typing_throttled_to_one_per_three_seconds", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    act(() => result.current.notifyTyping());
    act(() => result.current.notifyTyping());
    const typingFrames = FakeWebSocket.last().sentFrames().filter((f) => f.type === "typing");
    expect(typingFrames).toEqual([{ type: "typing", channel_id: "c1" }]);
  });
});

describe("useChannelChat: reconnect and catch-up", () => {
  it("after_a_drop_it_resubscribes_and_merges_changes_since_the_last_update", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    http.on("GET", "/pods/channels/c1/changes", {
      items: [msg(4), msg(2, { body: "", deleted_at: "2026-12-10T10:07:00Z", updated_at: "2026-12-10T10:07:00Z" })],
      next_cursor: null,
    });
    const first = FakeWebSocket.last();
    act(() => first.drop());
    await waitFor(() => expect(FakeWebSocket.instances).toHaveLength(2), { timeout: 3000 });
    act(() => FakeWebSocket.last().open());

    await waitFor(() => expect(ids(result)).toEqual(["m1", "m2", "m3", "m4"]));
    expect(result.current.messages.find((m) => m.id === "m2")?.deleted_at).not.toBeNull();
    expect(FakeWebSocket.last().sentFrames()).toContainEqual({ type: "subscribe", channel_id: "c1" });
    expect(http.callsTo("GET", "/pods/channels/c1/changes")[0]?.params).toMatchObject({ since: "2026-12-10T10:00:03Z" });
  });

  it("catch_up_follows_pagination_until_done", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    http.on("GET", "/pods/channels/c1/changes", (req) =>
      req.params?.cursor === "next" ? { items: [msg(5)], next_cursor: null } : { items: [msg(4)], next_cursor: "next" },
    );
    push({ type: "resync", channel_id: "c1" });
    await waitFor(() => expect(ids(result)).toEqual(["m1", "m2", "m3", "m4", "m5"]));
  });

  it("a_failing_catch_up_does_not_break_the_chat", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    http.fail("GET", "/pods/channels/c1/changes", 500);
    push({ type: "resync", channel_id: "c1" });
    await waitFor(() => expect(http.callsTo("GET", "/pods/channels/c1/changes")).toHaveLength(1));
    expect(ids(result)).toEqual(["m1", "m2", "m3"]);
  });

  it("exposes_the_connection_status", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    expect(result.current.connection).toBe("open");
    act(() => FakeWebSocket.last().drop());
    expect(result.current.connection).toBe("reconnecting");
  });
});

describe("useChannelChat: sending", () => {
  it("shows_the_message_immediately_then_swaps_in_the_server_copy", async () => {
    let release!: () => void;
    http.on("POST", "/pods/channels/c1/messages", (req) => {
      const body = req.body as { client_nonce: string; body: string };
      return new Promise((r) => {
        release = () => r(msg(9, { body: body.body, client_nonce: body.client_nonce, created_at: "2026-12-10T10:00:09Z" }));
      });
    });
    // mockHttp wraps handler output in { data }, so a promise result is awaited by axios-like callers
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));

    let sending!: Promise<void>;
    act(() => {
      sending = result.current.send("hi there", "m1");
    });
    const local = result.current.messages.at(-1);
    expect(local).toMatchObject({ body: "hi there", pending: true, reply_to_id: "m1" });
    expect(local?.id.startsWith("local:")).toBe(true);

    await act(async () => {
      release();
      await sending;
    });
    expect(result.current.messages.at(-1)).toMatchObject({ id: "m9", body: "hi there" });
    expect(result.current.messages.filter((m) => m.body === "hi there")).toHaveLength(1);
    const sent = http.callsTo("POST", "/pods/channels/c1/messages")[0]?.body as Record<string, unknown>;
    expect(sent).toMatchObject({ body: "hi there", reply_to_id: "m1" });
    expect(typeof sent.client_nonce).toBe("string");
  });

  it("the_socket_echo_arriving_before_the_http_response_does_not_duplicate", async () => {
    let nonce = "";
    http.on("POST", "/pods/channels/c1/messages", (req) => {
      nonce = (req.body as { client_nonce: string }).client_nonce;
      return msg(9, { body: "hi", client_nonce: nonce, created_at: "2026-12-10T10:00:09Z" });
    });
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await openSocket();
    await act(async () => {
      await result.current.send("hi");
      push({ type: "message.created", channel_id: "c1", message: msg(9, { body: "hi", client_nonce: nonce, created_at: "2026-12-10T10:00:09Z" }) });
    });
    expect(result.current.messages.filter((m) => m.body === "hi")).toHaveLength(1);
  });

  it("trims_and_refuses_blank_and_oversized_bodies_without_a_request", async () => {
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.send("   \n ");
      await result.current.send("x".repeat(4001));
    });
    expect(http.callsTo("POST", "/pods/channels/c1/messages")).toHaveLength(0);
    expect(result.current.messages).toHaveLength(3);
  });

  it("accepts_a_body_of_exactly_4000_characters_and_unicode", async () => {
    http.on("POST", "/pods/channels/c1/messages", (req) => msg(9, { body: (req.body as { body: string }).body, client_nonce: (req.body as { client_nonce: string }).client_nonce }));
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.send("😀".repeat(2000));
    });
    expect(http.callsTo("POST", "/pods/channels/c1/messages")).toHaveLength(1);
  });

  it("a_failed_send_stays_visible_as_failed_and_retry_reuses_the_nonce", async () => {
    http.fail("POST", "/pods/channels/c1/messages", 500);
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.send("flaky");
    });
    const failed = result.current.messages.at(-1);
    expect(failed).toMatchObject({ body: "flaky", failed: true, pending: false });
    const nonce = failed?.client_nonce as string;

    http.on("POST", "/pods/channels/c1/messages", (req) => msg(9, { body: "flaky", client_nonce: (req.body as { client_nonce: string }).client_nonce }));
    await act(async () => {
      await result.current.retry(nonce);
    });
    expect(result.current.messages.at(-1)).toMatchObject({ id: "m9", body: "flaky" });
    const calls = http.callsTo("POST", "/pods/channels/c1/messages");
    expect((calls[1]?.body as { client_nonce: string }).client_nonce).toBe(nonce);
  });

  it("discard_removes_a_failed_message", async () => {
    http.fail("POST", "/pods/channels/c1/messages", 500);
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.send("nope");
    });
    act(() => result.current.discard(result.current.messages.at(-1)?.client_nonce as string));
    expect(ids(result)).toEqual(["m1", "m2", "m3"]);
  });

  it("rate_limit_and_permission_errors_are_surfaced", async () => {
    http.on("POST", "/pods/channels/c1/messages", () => {
      throw { status: 429, code: "rate_limited", message: "Slow down" };
    });
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.send("spam");
    });
    expect(result.current.sendError).toEqual({ code: "rate_limited", message: "Slow down" });
    expect(result.current.messages.at(-1)?.failed).toBe(true);

    http.on("POST", "/pods/channels/c1/messages", () => {
      throw { status: 403, code: "muted", message: "You are muted" };
    });
    await act(async () => {
      await result.current.send("again");
    });
    expect(result.current.sendError).toEqual({ code: "muted", message: "You are muted" });
  });
});

describe("useChannelChat: message actions", () => {
  it("edits_a_message_and_merges_the_server_copy", async () => {
    http.on("PATCH", "/pods/messages/m2", msg(2, { body: "fixed", edited_at: "2026-12-10T10:09:00Z", updated_at: "2026-12-10T10:09:00Z" }));
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.edit("m2", "  fixed  ");
    });
    expect(http.callsTo("PATCH", "/pods/messages/m2")[0]?.body).toEqual({ body: "fixed" });
    expect(result.current.messages.find((m) => m.id === "m2")?.body).toBe("fixed");
  });

  it("deletes_a_message_into_a_tombstone", async () => {
    http.on("DELETE", "/pods/messages/m2", null);
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.remove("m2");
    });
    expect(result.current.messages.find((m) => m.id === "m2")).toMatchObject({ body: "", deleted_at: expect.any(String) });
  });

  it("toggles_a_reaction_with_put_then_delete_using_the_server_copy_for_me", async () => {
    const e = encodeURIComponent("🔥");
    http.on("PUT", `/pods/messages/m2/reactions/${e}`, msg(2, { reactions: [{ emoji: "🔥", count: 1, me: true }], updated_at: "2026-12-10T10:10:00Z" }));
    http.on("DELETE", `/pods/messages/m2/reactions/${e}`, msg(2, { reactions: [], updated_at: "2026-12-10T10:11:00Z" }));
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.toggleReaction("m2", "🔥");
    });
    expect(result.current.messages.find((m) => m.id === "m2")?.reactions).toEqual([{ emoji: "🔥", count: 1, me: true }]);
    await act(async () => {
      await result.current.toggleReaction("m2", "🔥");
    });
    expect(result.current.messages.find((m) => m.id === "m2")?.reactions).toEqual([]);
    expect(http.callsTo("DELETE", `/pods/messages/m2/reactions/${e}`)).toHaveLength(1);
  });

  it("a_failed_action_reports_the_error_and_keeps_the_message", async () => {
    http.fail("DELETE", "/pods/messages/m2", 403);
    const { result } = setup();
    await waitFor(() => expect(result.current.loading).toBe(false));
    await act(async () => {
      await result.current.remove("m2");
    });
    expect(result.current.actionError).toMatchObject({ status: 403 });
    expect(result.current.messages.find((m) => m.id === "m2")?.deleted_at).toBeNull();
  });
});

describe("useChannelChat: switching channels", () => {
  it("does_not_leak_messages_between_channels", async () => {
    http.on("GET", "/pods/channels/c2/messages", { items: [msg(7, { channel_id: "c2" })], next_cursor: null });
    http.on("POST", "/pods/channels/c2/read", null);
    const shared = new PodsSocket({ url: async () => "ws://x", WebSocketImpl: FakeWebSocket as unknown as typeof WebSocket });
    const { result, rerender } = renderHook(
      ({ channelId }: { channelId: string }) => useChannelChat({ channelId, podId: "p1", me }),
      {
        initialProps: { channelId: "c1" },
        wrapper: ({ children }: { children: ReactNode }) => (
          <PodsRealtimeProvider socket={shared}>{children}</PodsRealtimeProvider>
        ),
      },
    );
    await waitFor(() => expect(ids(result)).toEqual(["m1", "m2", "m3"]));
    rerender({ channelId: "c2" });
    await waitFor(() => expect(ids(result)).toEqual(["m7"]));
  });
});
