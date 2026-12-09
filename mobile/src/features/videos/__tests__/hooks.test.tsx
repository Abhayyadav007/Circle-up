import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { makeComment } from "@/test/fixtures";

import { videosApi } from "../api/videosApi";
import { useVideoComments } from "../hooks/useVideoComments";
import { useVideoLike } from "../hooks/useVideoLike";
import { useViewTracker } from "../hooks/useViewTracker";

jest.mock("../api/videosApi", () => ({
  videosApi: {
    like: jest.fn(),
    unlike: jest.fn(),
    recordView: jest.fn(),
    comments: jest.fn(),
    addComment: jest.fn(),
    replies: jest.fn(),
    reply: jest.fn(),
  },
}));
const api = videosApi as jest.Mocked<typeof videosApi>;

function wrapper({ children }: { children: ReactNode }) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return <QueryClientProvider client={client}>{children}</QueryClientProvider>;
}

beforeEach(() => jest.resetAllMocks());

describe("useVideoLike", () => {
  it("like_toggles_optimistically_before_the_server_answers", async () => {
    let resolve!: (v: { liked: boolean; like_count: number }) => void;
    api.like.mockReturnValue(new Promise((r) => (resolve = r)));
    const { result } = renderHook(() => useVideoLike("v1", { liked: false, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    expect(result.current).toMatchObject({ liked: true, count: 4 });

    await act(async () => resolve({ liked: true, like_count: 9 }));
    expect(result.current).toMatchObject({ liked: true, count: 9 });
    expect(api.like).toHaveBeenCalledWith("v1");
  });

  it("like_rolls_back_on_error", async () => {
    api.like.mockRejectedValue({ status: 500 });
    const { result } = renderHook(() => useVideoLike("v1", { liked: false, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    await waitFor(() => expect(result.current).toMatchObject({ liked: false, count: 3 }));
  });

  it("unlikes_when_already_liked", async () => {
    api.unlike.mockResolvedValue({ liked: false, like_count: 2 });
    const { result } = renderHook(() => useVideoLike("v1", { liked: true, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    await waitFor(() => expect(result.current).toMatchObject({ liked: false, count: 2 }));
    expect(api.unlike).toHaveBeenCalledWith("v1");
  });
});

describe("useViewTracker", () => {
  it("records_nothing_before_the_threshold", () => {
    const { result } = renderHook(() => useViewTracker("v1"), { wrapper });
    act(() => result.current({ positionMs: 1000, durationMs: 60_000 }));
    expect(api.recordView).not.toHaveBeenCalled();
  });

  it("records_once_with_watched_ms_after_the_threshold", () => {
    api.recordView.mockResolvedValue({ counted: true });
    const { result } = renderHook(() => useViewTracker("v1"), { wrapper });
    act(() => result.current({ positionMs: 3200, durationMs: 60_000 }));
    act(() => result.current({ positionMs: 9000, durationMs: 60_000 }));
    expect(api.recordView).toHaveBeenCalledTimes(1);
    expect(api.recordView).toHaveBeenCalledWith("v1", 3200);
  });

  it("swallows_a_failed_view_report", async () => {
    api.recordView.mockRejectedValue({ status: 500 });
    const { result } = renderHook(() => useViewTracker("v1"), { wrapper });
    await act(async () => result.current({ positionMs: 5000, durationMs: null }));
    expect(api.recordView).toHaveBeenCalledTimes(1);
  });
});

describe("useVideoComments", () => {
  it("flattens_pages_and_adds_a_comment", async () => {
    api.comments.mockResolvedValue({ items: [makeComment({ id: "c1" })], next_cursor: null });
    api.addComment.mockResolvedValue(makeComment({ id: "c2" }));
    const { result } = renderHook(() => useVideoComments("v1"), { wrapper });

    await waitFor(() => expect(result.current.comments).toHaveLength(1));
    await act(async () => {
      await result.current.add.mutateAsync("hello");
    });
    expect(api.addComment).toHaveBeenCalledWith("v1", "hello");
    await waitFor(() => expect(api.comments).toHaveBeenCalledTimes(2));
  });

  it("replying_posts_to_the_comment_and_refreshes_its_replies", async () => {
    api.comments.mockResolvedValue({ items: [makeComment({ id: "c1", reply_count: 1 })], next_cursor: null });
    api.reply.mockResolvedValue(makeComment({ id: "r1", parent_id: "c1" }));
    const { result } = renderHook(() => useVideoComments("v1"), { wrapper });
    await waitFor(() => expect(result.current.comments).toHaveLength(1));

    await act(async () => {
      await result.current.reply.mutateAsync({ commentId: "c1", body: "yo" });
    });
    expect(api.reply).toHaveBeenCalledWith("c1", "yo");
    // Top-level list is refetched so reply_count updates.
    await waitFor(() => expect(api.comments).toHaveBeenCalledTimes(2));
  });
});
