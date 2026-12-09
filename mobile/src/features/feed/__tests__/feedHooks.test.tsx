import { QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { mixedFeedPage, page, postCard } from "@/test/fixtures";
import { testClient } from "@/test/render";
import { http } from "@/test/mockHttp";

import { feedApi } from "../api/feedApi";
import { useFeed } from "../hooks/useFeed";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={testClient()}>{children}</QueryClientProvider>
);

beforeEach(() => http.reset());

describe("feedApi.page", () => {
  it("home_uses_/feed_and_explore_uses_/feed/explore_with_cursor_and_limit", async () => {
    http.on("GET", "/feed", page([]));
    http.on("GET", "/feed/explore", page([]));
    await feedApi.page("home", "c1", 5);
    await feedApi.page("explore");
    expect(http.callsTo("GET", "/feed")[0]?.params).toEqual({ cursor: "c1", limit: 5 });
    expect(http.callsTo("GET", "/feed/explore")[0]?.params).toEqual({ cursor: undefined, limit: 15 });
  });
});

describe("useFeed", () => {
  it("flattens_mixed_cards_across_pages_and_follows_next_cursor", async () => {
    http.on("GET", "/feed", (req) =>
      req.params?.cursor === "n1" ? page([postCard({ id: "p9" })]) : mixedFeedPage("n1"),
    );
    const { result } = renderHook(() => useFeed("home"), { wrapper });
    await waitFor(() => expect(result.current.items).toHaveLength(3));
    expect(result.current.hasNextPage).toBe(true);

    await act(async () => {
      await result.current.fetchNextPage();
    });
    await waitFor(() => expect(result.current.items).toHaveLength(4));
    expect(result.current.hasNextPage).toBe(false);
  });

  it("starts_with_no_items_and_exposes_errors", async () => {
    http.fail("GET", "/feed", 500);
    const { result } = renderHook(() => useFeed("home"), { wrapper });
    expect(result.current.items).toEqual([]);
    await waitFor(() => expect(result.current.isError).toBe(true));
  });
});
