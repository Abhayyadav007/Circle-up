import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { http } from "@/test/mockHttp";

import { likeApi } from "../api/likeApi";
import { useLike } from "../hooks/useLike";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={new QueryClient({ defaultOptions: { mutations: { retry: false } } })}>
    {children}
  </QueryClientProvider>
);

beforeEach(() => http.reset());

describe("likeApi", () => {
  it("like_PUTs_and_unlike_DELETEs_the_post_like", async () => {
    http.on("PUT", "/posts/p1/like", { liked: true, like_count: 2 });
    http.on("DELETE", "/posts/p1/like", { liked: false, like_count: 1 });
    expect(await likeApi.like("p1")).toEqual({ liked: true, like_count: 2 });
    expect(await likeApi.unlike("p1")).toEqual({ liked: false, like_count: 1 });
  });
});

describe("useLike", () => {
  it("toggle_flips_optimistically_then_adopts_the_server_count", async () => {
    http.on("PUT", "/posts/p1/like", { liked: true, like_count: 9 });
    const { result } = renderHook(() => useLike("p1", { liked: false, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    expect(result.current).toMatchObject({ liked: true, count: 4 });
    await waitFor(() => expect(result.current.count).toBe(9));
  });

  it("unliking_an_already_liked_post_calls_DELETE", async () => {
    http.on("DELETE", "/posts/p1/like", { liked: false, like_count: 2 });
    const { result } = renderHook(() => useLike("p1", { liked: true, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    expect(result.current).toMatchObject({ liked: false, count: 2 });
    await waitFor(() => expect(http.callsTo("DELETE", "/posts/p1/like")).toHaveLength(1));
  });

  it("a_failed_like_rolls_back_to_the_initial_state", async () => {
    http.fail("PUT", "/posts/p1/like", 500);
    const { result } = renderHook(() => useLike("p1", { liked: false, count: 3 }), { wrapper });

    act(() => result.current.toggle());
    await waitFor(() => expect(result.current).toMatchObject({ liked: false, count: 3 }));
  });
});
