import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { makeChatMessage, makeEndedStream, makeLiveStream, livePage } from "@/test/fixtures";

import { liveApi } from "../api/liveApi";
import { useLiveNow, useLiveStream } from "../hooks/useLive";
import { useLiveChat } from "../hooks/useLiveChat";
import { useViewerHeartbeat } from "../hooks/useViewerHeartbeat";

jest.mock("../api/liveApi", () => ({
  liveApi: { liveNow: jest.fn(), get: jest.fn(), chat: jest.fn(), sendChat: jest.fn(), deleteChat: jest.fn(), heartbeat: jest.fn() },
}));
const api = liveApi as jest.Mocked<typeof liveApi>;

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

beforeEach(() => {
  jest.resetAllMocks();
  jest.useFakeTimers();
});
afterEach(() => jest.useRealTimers());

const tick = (ms: number) => act(async () => { jest.advanceTimersByTime(ms); });

describe("useLiveNow / useLiveStream", () => {
  it("useLiveNow_returns_the_streams_that_are_live", async () => {
    jest.useRealTimers();
    api.liveNow.mockResolvedValue(livePage([makeLiveStream()]));
    const { result } = renderHook(() => useLiveNow(), { wrapper });
    await waitFor(() => expect(result.current.streams).toHaveLength(1));
  });

  it("useLiveStream_loads_one_stream", async () => {
    jest.useRealTimers();
    api.get.mockResolvedValue(makeEndedStream());
    const { result } = renderHook(() => useLiveStream("l1"), { wrapper });
    await waitFor(() => expect(result.current.data?.status).toBe("ended"));
  });
});

describe("useLiveChat", () => {
  it("polls_every_2_seconds_and_passes_the_cursor", async () => {
    api.chat
      .mockResolvedValueOnce({ items: [makeChatMessage({ id: 1 })], next_cursor: "1" })
      .mockResolvedValue({ items: [makeChatMessage({ id: 2 })], next_cursor: "2" });
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    expect(result.current.messages.map((m) => m.id)).toEqual([1]);
    await tick(2000);
    expect(api.chat).toHaveBeenLastCalledWith("l1", "1");
    expect(result.current.messages.map((m) => m.id)).toEqual([1, 2]);
  });

  it("does_not_poll_when_disabled_and_stops_on_unmount", async () => {
    api.chat.mockResolvedValue({ items: [], next_cursor: null });
    const off = renderHook(() => useLiveChat("l1", { enabled: false }), { wrapper });
    await tick(5000);
    expect(api.chat).not.toHaveBeenCalled();
    off.unmount();
    const on = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    on.unmount();
    api.chat.mockClear();
    await tick(10_000);
    expect(api.chat).not.toHaveBeenCalled();
  });

  it("keeps_the_old_cursor_when_a_poll_returns_no_cursor", async () => {
    api.chat
      .mockResolvedValueOnce({ items: [makeChatMessage()], next_cursor: "1" })
      .mockResolvedValue({ items: [], next_cursor: null });
    renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await tick(2000);
    await tick(2000);
    expect(api.chat).toHaveBeenLastCalledWith("l1", "1");
  });

  it("never_overlaps_polls_when_the_server_is_slow", async () => {
    api.chat.mockReturnValue(new Promise(() => {}));
    renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await tick(8000);
    expect(api.chat).toHaveBeenCalledTimes(1);
  });

  it("flags_failing_after_three_consecutive_poll_errors_and_recovers", async () => {
    api.chat.mockRejectedValue(new Error("net"));
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    expect(result.current.failing).toBe(false);
    await tick(2000);
    await tick(2000);
    expect(result.current.failing).toBe(true);
    api.chat.mockResolvedValue({ items: [], next_cursor: null });
    await tick(2000);
    expect(result.current.failing).toBe(false);
  });

  it("send_adds_the_new_message_immediately_and_trims_the_draft", async () => {
    api.chat.mockResolvedValue({ items: [], next_cursor: null });
    api.sendChat.mockResolvedValue(makeChatMessage({ id: 9, body: "yo" }));
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await act(async () => { await result.current.send("  yo  "); });
    expect(api.sendChat).toHaveBeenCalledWith("l1", "yo");
    expect(result.current.messages.map((m) => m.id)).toEqual([9]);
  });

  it("send_rejects_empty_and_over_long_drafts_locally", async () => {
    api.chat.mockResolvedValue({ items: [], next_cursor: null });
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await act(async () => {
      expect(await result.current.send("   ")).toBe(false);
      expect(await result.current.send("x".repeat(501))).toBe(false);
    });
    expect(api.sendChat).not.toHaveBeenCalled();
  });

  it("send_failure_reports_false_and_keeps_the_list", async () => {
    api.chat.mockResolvedValue({ items: [makeChatMessage()], next_cursor: "1" });
    api.sendChat.mockRejectedValue({ status: 429, message: "slow down" });
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    let ok = true;
    await act(async () => { ok = await result.current.send("hi"); });
    expect(ok).toBe(false);
    expect(result.current.messages).toHaveLength(1);
    expect(result.current.sendError).toBe("slow down");
  });

  it.each([
    [403, "You've been muted in this chat."],
    [409, "This stream has ended."],
    [500, "Couldn't send — try again."],
  ])("explains_a_%i_send_failure", async (status, text) => {
    api.chat.mockResolvedValue({ items: [], next_cursor: null });
    api.sendChat.mockRejectedValue({ status, message: "x" });
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await act(async () => { await result.current.send("hi"); });
    expect(result.current.sendError).toBe(text);
  });

  it("refreshes_the_whole_list_every_30_seconds_so_deleted_messages_disappear", async () => {
    api.chat.mockResolvedValueOnce({ items: [makeChatMessage({ id: 1 })], next_cursor: "1" });
    api.chat.mockImplementation(async (_id, cursor) =>
      cursor ? { items: [], next_cursor: cursor } : { items: [], next_cursor: null },
    );
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    for (let i = 0; i < 14; i++) await tick(2000);
    expect(result.current.messages).toHaveLength(1);
    await tick(2000);
    expect(api.chat).toHaveBeenLastCalledWith("l1", undefined, 100);
    expect(result.current.messages).toHaveLength(0);
  });

  it("remove_deletes_on_the_server_and_hides_the_message", async () => {
    api.chat.mockResolvedValue({ items: [makeChatMessage({ id: 1 })], next_cursor: "1" });
    api.deleteChat.mockResolvedValue(undefined);
    const { result } = renderHook(() => useLiveChat("l1"), { wrapper });
    await tick(0);
    await act(async () => { await result.current.remove(1); });
    expect(api.deleteChat).toHaveBeenCalledWith("l1", 1);
    expect(result.current.messages).toHaveLength(0);
  });
});

describe("useViewerHeartbeat", () => {
  it("beats_immediately_then_every_15_seconds_and_exposes_the_viewer_count", async () => {
    api.heartbeat.mockResolvedValueOnce({ viewer_count: 3 }).mockResolvedValue({ viewer_count: 9 });
    const { result } = renderHook(() => useViewerHeartbeat("l1"), { wrapper });
    await tick(0);
    expect(result.current).toBe(3);
    await tick(15_000);
    expect(api.heartbeat).toHaveBeenCalledTimes(2);
    expect(result.current).toBe(9);
  });

  it("stops_when_disabled_and_ignores_failures", async () => {
    api.heartbeat.mockRejectedValue(new Error("x"));
    const { result, rerender } = renderHook(({ on }) => useViewerHeartbeat("l1", on), {
      wrapper,
      initialProps: { on: true },
    });
    await tick(0);
    expect(result.current).toBeNull();
    rerender({ on: false });
    api.heartbeat.mockClear();
    await tick(60_000);
    expect(api.heartbeat).not.toHaveBeenCalled();
  });
});
