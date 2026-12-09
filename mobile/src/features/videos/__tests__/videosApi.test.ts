import { apiClient } from "@/api/client";

import { videosApi } from "../api/videosApi";

jest.mock("@/api/client", () => ({
  apiClient: { get: jest.fn(), post: jest.fn(), delete: jest.fn() },
}));

const client = apiClient as unknown as Record<"get" | "post" | "delete", jest.Mock>;

beforeEach(() => {
  Object.values(client).forEach((m) => m.mockReset().mockResolvedValue({ data: { ok: true } }));
});

describe("videosApi", () => {
  it("lists_long_videos_with_cursor_and_search", async () => {
    await videosApi.list({ cursor: "c1", q: "cats" });
    expect(client.get).toHaveBeenCalledWith("/videos", { params: { cursor: "c1", q: "cats", limit: 12 } });
  });

  it("lists_reels", async () => {
    await videosApi.reels("c2", 10);
    expect(client.get).toHaveBeenCalledWith("/reels", { params: { cursor: "c2", limit: 10 } });
  });

  it("gets_one_video", async () => {
    await videosApi.get("v1");
    expect(client.get).toHaveBeenCalledWith("/videos/v1");
  });

  it("records_a_view_with_watched_ms", async () => {
    await videosApi.recordView("v1", 4200);
    expect(client.post).toHaveBeenCalledWith("/videos/v1/views", { watched_ms: 4200 });
  });

  it("likes_with_post_and_unlikes_with_delete", async () => {
    await videosApi.like("v1");
    await videosApi.unlike("v1");
    expect(client.post).toHaveBeenCalledWith("/videos/v1/like");
    expect(client.delete).toHaveBeenCalledWith("/videos/v1/like");
  });

  it("loads_and_creates_comments_and_replies", async () => {
    await videosApi.comments("v1", "c3");
    await videosApi.addComment("v1", "hi");
    await videosApi.replies("cm1", "c4");
    await videosApi.reply("cm1", "yo");
    expect(client.get).toHaveBeenCalledWith("/videos/v1/comments", { params: { cursor: "c3", limit: 20 } });
    expect(client.post).toHaveBeenCalledWith("/videos/v1/comments", { body: "hi" });
    expect(client.get).toHaveBeenCalledWith("/comments/cm1/replies", { params: { cursor: "c4", limit: 20 } });
    expect(client.post).toHaveBeenCalledWith("/comments/cm1/replies", { body: "yo" });
  });
});
