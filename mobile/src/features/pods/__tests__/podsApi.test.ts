import { http } from "@/test/mockHttp";
import { makeChannel, makeMessage, makePod } from "@/test/fixtures/pods";

import { podsApi } from "../api/podsApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("podsApi", () => {
  it("lists_my_pods_and_discover_with_search_and_cursor", async () => {
    http.on("GET", "/pods/mine", { items: [makePod()], next_cursor: "c2" });
    http.on("GET", "/pods/discover", { items: [], next_cursor: null });
    expect((await podsApi.mine("c1")).next_cursor).toBe("c2");
    await podsApi.discover({ q: "rust", cursor: "d1" });
    expect(http.callsTo("GET", "/pods/mine")[0]?.params).toEqual({ cursor: "c1", limit: 20 });
    expect(http.callsTo("GET", "/pods/discover")[0]?.params).toEqual({ q: "rust", cursor: "d1", limit: 20 });
  });

  it("creates_updates_and_deletes_a_pod", async () => {
    http.on("POST", "/pods", makePod());
    http.on("PATCH", "/pods/p1", makePod());
    http.on("DELETE", "/pods/p1", null);
    await podsApi.create({ name: "N", visibility: "private" });
    await podsApi.update("p1", { name: "M" });
    await podsApi.remove("p1");
    expect(http.callsTo("POST", "/pods")[0]?.body).toEqual({ name: "N", visibility: "private" });
    expect(http.callsTo("PATCH", "/pods/p1")[0]?.body).toEqual({ name: "M" });
    expect(http.callsTo("DELETE", "/pods/p1")).toHaveLength(1);
  });

  it("joins_by_normalised_invite_code_and_by_id", async () => {
    http.on("POST", "/pods/join", makePod());
    http.on("POST", "/pods/p1/join", makePod());
    await podsApi.joinByCode(" ab12-cd34 ");
    await podsApi.join("p1");
    expect(http.callsTo("POST", "/pods/join")[0]?.body).toEqual({ invite_code: "AB12CD34" });
    expect(http.callsTo("POST", "/pods/p1/join")).toHaveLength(1);
  });

  it("leaves_and_rotates_the_invite", async () => {
    http.on("POST", "/pods/p1/leave", null);
    http.on("POST", "/pods/p1/invite/rotate", { invite_code: "NEW" });
    await podsApi.leave("p1");
    expect((await podsApi.rotateInvite("p1")).invite_code).toBe("NEW");
  });

  it("accepts_channels_as_array_or_page", async () => {
    http.on("GET", "/pods/p1/channels", { items: [makeChannel()], next_cursor: null });
    expect(await podsApi.channels("p1")).toHaveLength(1);
    http.on("GET", "/pods/p1/channels", [makeChannel(), makeChannel({ id: "c2" })] as unknown as Record<string, unknown>);
    expect(await podsApi.channels("p1")).toHaveLength(2);
  });

  it("manages_channels", async () => {
    http.on("POST", "/pods/p1/channels", makeChannel());
    http.on("PATCH", "/pods/channels/c1", makeChannel());
    http.on("DELETE", "/pods/channels/c1", null);
    await podsApi.createChannel("p1", { name: "news", kind: "announcement" });
    await podsApi.renameChannel("c1", "chat");
    await podsApi.deleteChannel("c1");
    expect(http.callsTo("POST", "/pods/p1/channels")[0]?.body).toEqual({ name: "news", kind: "announcement" });
    expect(http.callsTo("PATCH", "/pods/channels/c1")[0]?.body).toEqual({ name: "chat" });
  });

  it("pages_history_and_catches_up_since_a_timestamp", async () => {
    http.on("GET", "/pods/channels/c1/messages", { items: [makeMessage()], next_cursor: null });
    http.on("GET", "/pods/channels/c1/changes", { items: [], next_cursor: null });
    await podsApi.messages("c1", "cur");
    await podsApi.changes("c1", "2026-12-10T10:00:00Z", "cc");
    expect(http.callsTo("GET", "/pods/channels/c1/messages")[0]?.params).toEqual({ cursor: "cur", limit: 30 });
    expect(http.callsTo("GET", "/pods/channels/c1/changes")[0]?.params).toEqual({ since: "2026-12-10T10:00:00Z", cursor: "cc", limit: 50 });
  });

  it("sends_edits_deletes_and_marks_read", async () => {
    http.on("POST", "/pods/channels/c1/messages", makeMessage());
    http.on("PATCH", "/pods/messages/m1", makeMessage());
    http.on("DELETE", "/pods/messages/m1", null);
    http.on("POST", "/pods/channels/c1/read", null);
    await podsApi.send("c1", { body: "hi", reply_to_id: "m0", client_nonce: "n1" });
    await podsApi.edit("m1", "new");
    await podsApi.deleteMessage("m1");
    await podsApi.markRead("c1", "m1");
    expect(http.callsTo("POST", "/pods/channels/c1/messages")[0]?.body).toEqual({ body: "hi", reply_to_id: "m0", client_nonce: "n1" });
    expect(http.callsTo("PATCH", "/pods/messages/m1")[0]?.body).toEqual({ body: "new" });
    expect(http.callsTo("POST", "/pods/channels/c1/read")[0]?.body).toEqual({ message_id: "m1" });
  });

  it("reacts_with_a_url_encoded_emoji", async () => {
    const e = encodeURIComponent("👍");
    http.on("PUT", `/pods/messages/m1/reactions/${e}`, { message_id: "m1", reactions: [{ emoji: "👍", count: 1, me: true }] });
    http.on("DELETE", `/pods/messages/m1/reactions/${e}`, { message_id: "m1", reactions: [] });
    expect((await podsApi.react("m1", "👍")).reactions).toHaveLength(1);
    expect((await podsApi.unreact("m1", "👍")).reactions).toEqual([]);
    expect(http.callsTo("PUT", `/pods/messages/m1/reactions/${e}`)).toHaveLength(1);
    expect(http.callsTo("DELETE", `/pods/messages/m1/reactions/${e}`)).toHaveLength(1);
  });

  it("moderates_members", async () => {
    http.on("PATCH", "/pods/p1/members/u2", null);
    http.on("POST", "/pods/p1/members/u2/kick", null);
    http.on("POST", "/pods/p1/members/u2/mute", null);
    http.on("DELETE", "/pods/p1/members/u2/mute", null);
    http.on("POST", "/pods/p1/bans", null);
    http.on("DELETE", "/pods/p1/bans/u2", null);
    http.on("GET", "/pods/p1/members", { items: [], next_cursor: null });
    http.on("GET", "/pods/p1/bans", []as unknown as Record<string, unknown>);
    await podsApi.setRole("p1", "u2", "admin");
    await podsApi.kick("p1", "u2");
    await podsApi.mute("p1", "u2", 60);
    await podsApi.unmute("p1", "u2");
    await podsApi.ban("p1", "u2", "spam");
    await podsApi.unban("p1", "u2");
    expect((await podsApi.members("p1")).items).toEqual([]);
    expect(await podsApi.bans("p1")).toEqual([]);
    expect(http.callsTo("PATCH", "/pods/p1/members/u2")[0]?.body).toEqual({ role: "admin" });
    expect(http.callsTo("POST", "/pods/p1/members/u2/mute")[0]?.body).toEqual({ minutes: 60 });
    expect(http.callsTo("POST", "/pods/p1/bans")[0]?.body).toEqual({ user_id: "u2", reason: "spam" });
  });
});
