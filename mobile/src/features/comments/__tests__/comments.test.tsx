import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, renderHook, waitFor } from "@testing-library/react-native";
import type { ReactNode } from "react";

import { makeComment, page } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { commentApi } from "../api/commentApi";
import { useComments } from "../hooks/useComments";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const wrapper = ({ children }: { children: ReactNode }) => (
  <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })}>
    {children}
  </QueryClientProvider>
);

beforeEach(() => http.reset());

describe("commentApi", () => {
  it("page_requests_30_with_the_cursor", async () => {
    http.on("GET", "/posts/p1/comments", page([makeComment()], "n2"));
    const res = await commentApi.page("p1", "c0");
    expect(res.next_cursor).toBe("n2");
    expect(http.callsTo("GET", "/posts/p1/comments")[0]?.params).toEqual({ cursor: "c0", limit: 30 });
  });

  it("create_posts_the_body_and_remove_deletes_by_id", async () => {
    http.on("POST", "/posts/p1/comments", makeComment({ body: "hi" }));
    http.on("DELETE", "/comments/c1", {});
    expect((await commentApi.create("p1", "hi")).body).toBe("hi");
    await commentApi.remove("c1");
    expect(http.callsTo("DELETE", "/comments/c1")).toHaveLength(1);
  });
});

describe("useComments", () => {
  it("flattens_pages_into_comments", async () => {
    http.on("GET", "/posts/p1/comments", page([makeComment({ id: "a" }), makeComment({ id: "b" })]));
    const { result } = renderHook(() => useComments("p1"), { wrapper });
    await waitFor(() => expect(result.current.comments.map((c) => c.id)).toEqual(["a", "b"]));
  });

  it("adding_a_comment_refetches_the_list", async () => {
    const items = [makeComment({ id: "a" })];
    http.on("GET", "/posts/p1/comments", () => page([...items]));
    http.on("POST", "/posts/p1/comments", () => {
      items.push(makeComment({ id: "n", body: "new" }));
      return items[1];
    });
    const { result } = renderHook(() => useComments("p1"), { wrapper });
    await waitFor(() => expect(result.current.comments).toHaveLength(1));

    await act(async () => {
      await result.current.add.mutateAsync("new");
    });
    await waitFor(() => expect(result.current.comments).toHaveLength(2));
  });

  it("removing_a_comment_refetches_the_list", async () => {
    const items = [makeComment({ id: "a", can_delete: true })];
    http.on("GET", "/posts/p1/comments", () => page([...items]));
    http.on("DELETE", "/comments/a", () => {
      items.length = 0;
      return {};
    });
    const { result } = renderHook(() => useComments("p1"), { wrapper });
    await waitFor(() => expect(result.current.comments).toHaveLength(1));

    await act(async () => {
      await result.current.remove.mutateAsync("a");
    });
    await waitFor(() => expect(result.current.comments).toHaveLength(0));
  });
});
