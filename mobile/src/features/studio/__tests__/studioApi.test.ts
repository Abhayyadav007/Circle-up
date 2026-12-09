import { apiClient } from "@/api/client";

import { studioApi } from "../api/studioApi";

jest.mock("@/api/client", () => ({
  apiClient: { get: jest.fn(), patch: jest.fn(), delete: jest.fn() },
}));

const get = apiClient.get as jest.Mock;
const patch = apiClient.patch as jest.Mock;
const del = apiClient.delete as jest.Mock;

beforeEach(() => jest.clearAllMocks());

describe("studioApi", () => {
  it("dashboard hits /studio/dashboard and returns the body", async () => {
    get.mockResolvedValue({ data: { subscribers: 3 } });
    await expect(studioApi.dashboard()).resolves.toEqual({ subscribers: 3 });
    expect(get).toHaveBeenCalledWith("/studio/dashboard");
  });

  it("content sends kind, visibility and cursor, omitting unset filters", async () => {
    get.mockResolvedValue({ data: { items: [], next_cursor: null } });
    await studioApi.content({ kind: "reel" }, "abc");
    expect(get).toHaveBeenCalledWith("/studio/content", {
      params: { kind: "reel", visibility: undefined, cursor: "abc", limit: 20 },
    });
  });

  it("analytics sends the range", async () => {
    get.mockResolvedValue({ data: {} });
    await studioApi.analytics("7d");
    expect(get).toHaveBeenCalledWith("/studio/analytics", { params: { range: "7d" } });
  });

  it("comments paginates with cursor", async () => {
    get.mockResolvedValue({ data: { items: [], next_cursor: null } });
    await studioApi.comments("c1");
    expect(get).toHaveBeenCalledWith("/studio/comments", { params: { cursor: "c1", limit: 20 } });
  });

  it("settings get and patch use /studio/settings", async () => {
    get.mockResolvedValue({ data: { bio: "" } });
    patch.mockResolvedValue({ data: { bio: "hi" } });
    await studioApi.settings();
    expect(get).toHaveBeenCalledWith("/studio/settings");
    await expect(studioApi.updateSettings({ bio: "hi" })).resolves.toEqual({ bio: "hi" });
    expect(patch).toHaveBeenCalledWith("/studio/settings", { bio: "hi" });
  });

  it("deletes videos and reels via /videos/{id} and posts via /posts/{id}", async () => {
    del.mockResolvedValue({});
    await studioApi.deleteContent({ id: "v1", kind: "reel" });
    expect(del).toHaveBeenLastCalledWith("/videos/v1");
    await studioApi.deleteContent({ id: "v2", kind: "video" });
    expect(del).toHaveBeenLastCalledWith("/videos/v2");
    await studioApi.deleteContent({ id: "p1", kind: "post" });
    expect(del).toHaveBeenLastCalledWith("/posts/p1");
  });

  it("deletes a comment via /comments/{id}", async () => {
    del.mockResolvedValue({});
    await studioApi.deleteComment("c9");
    expect(del).toHaveBeenCalledWith("/comments/c9");
  });
});
