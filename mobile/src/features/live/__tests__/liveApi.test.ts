import { makeChatMessage, makeEndedStream, makeLiveStream, livePage } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { liveApi } from "../api/liveApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("liveApi", () => {
  it("create_posts_only_the_title", async () => {
    http.on("POST", "/live/streams", makeLiveStream());
    const s = await liveApi.create({ title: "Hi" });
    expect(s.id).toBe("l1");
    expect(http.callsTo("POST", "/live/streams")[0]?.body).toEqual({ title: "Hi" });
  });

  it("liveNow_lists_with_cursor_and_limit", async () => {
    http.on("GET", "/live/streams", livePage([makeLiveStream()]));
    const page = await liveApi.liveNow("c1", 5);
    expect(page.items).toHaveLength(1);
    expect(http.callsTo("GET", "/live/streams")[0]?.params).toEqual({ cursor: "c1", limit: 5 });
  });

  it("get_and_end_hit_the_stream_routes", async () => {
    http.on("GET", "/live/streams/l1", makeLiveStream());
    http.on("POST", "/live/streams/l1/end", makeEndedStream());
    expect((await liveApi.get("l1")).status).toBe("live");
    expect((await liveApi.end("l1")).vod_video_id).toBe("v77");
  });

  it("chat_polls_with_the_cursor_param", async () => {
    http.on("GET", "/live/streams/l1/chat", { items: [makeChatMessage()], next_cursor: "1" });
    const page = await liveApi.chat("l1", "0");
    expect(page.next_cursor).toBe("1");
    expect(http.callsTo("GET", "/live/streams/l1/chat")[0]?.params).toEqual({ cursor: "0", limit: 50 });
  });

  it("sendChat_posts_the_body_and_deleteChat_removes_a_message", async () => {
    http.on("POST", "/live/streams/l1/chat", makeChatMessage({ body: "yo" }));
    http.on("DELETE", "/live/streams/l1/chat/1", null);
    expect((await liveApi.sendChat("l1", "yo")).body).toBe("yo");
    await liveApi.deleteChat("l1", 1);
    expect(http.callsTo("DELETE", "/live/streams/l1/chat/1")).toHaveLength(1);
  });

  it("mute_and_report_hit_the_moderation_routes", async () => {
    http.on("POST", "/live/streams/l1/mutes", null);
    http.on("POST", "/live/chat/7/report", null);
    await liveApi.mute("l1", "u2");
    await liveApi.report(7, "spam");
    expect(http.callsTo("POST", "/live/streams/l1/mutes")[0]?.body).toEqual({ user_id: "u2" });
    expect(http.callsTo("POST", "/live/chat/7/report")[0]?.body).toEqual({ reason: "spam" });
  });

  it("heartbeat_returns_the_viewer_count", async () => {
    http.on("POST", "/live/streams/l1/heartbeat", { viewer_count: 42 });
    expect(await liveApi.heartbeat("l1")).toEqual({ viewer_count: 42 });
  });
});
