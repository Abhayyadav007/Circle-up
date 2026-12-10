import type { Ban, Channel, Member, Pod, PodMessage, PodUser } from "@/features/pods/api/types";

export const makePodUser = (o: Partial<PodUser> = {}): PodUser => ({
  id: "u1",
  username: "ada",
  display_name: "Ada L",
  avatar_url: null,
  ...o,
});

export const makePod = (o: Partial<Pod> = {}): Pod => ({
  id: "p1",
  name: "Rustaceans",
  description: "We love Rust",
  icon_url: null,
  visibility: "public",
  owner_id: "u1",
  member_count: 12,
  is_member: true,
  my_role: "member",
  invite_code: "AB12CD34",
  unread_count: 0,
  mention_count: 0,
  created_at: "2026-12-01T10:00:00Z",
  ...o,
});

export const makeChannel = (o: Partial<Channel> = {}): Channel => ({
  id: "c1",
  pod_id: "p1",
  name: "general",
  kind: "text",
  position: 0,
  unread_count: 0,
  mention_count: 0,
  ...o,
});

export const makeMessage = (o: Partial<PodMessage> = {}): PodMessage => ({
  id: "m1",
  channel_id: "c1",
  pod_id: "p1",
  author: makePodUser({ id: "u2", username: "bob", display_name: "Bob" }),
  body: "hello",
  reply_to: null,
  mentions: [],
  client_nonce: null,
  reactions: [],
  created_at: "2026-12-10T10:00:01Z",
  updated_at: "2026-12-10T10:00:01Z",
  edited_at: null,
  deleted: false,
  ...o,
});

export const makeMember = (o: Partial<Member> = {}): Member => ({
  user: makePodUser(),
  role: "member",
  online: false,
  muted_until: null,
  joined_at: "2026-12-02T10:00:00Z",
  ...o,
});

export const makeBan = (o: Partial<Ban> = {}): Ban => ({
  user: makePodUser({ id: "u9", username: "spammer" }),
  reason: null,
  created_at: "2026-12-05T10:00:00Z",
  ...o,
});

/**
 * Register the Pods endpoints with the fake HTTP layer using the standard mock catalogue:
 * Rustaceans (member, 3 unread, channels general + news), Chess Club (discoverable),
 * 3 history messages in #general. Pair with `installMockBackend()` for journeys.
 */
export function installPodsMock() {
  // Lazy require: fixtures/index re-exports this file and mockHttp is jest-mocked per test file.
  // eslint-disable-next-line @typescript-eslint/no-require-imports
  const { http } = require("@/test/mockHttp") as typeof import("@/test/mockHttp");
  const rust = makePod({ id: "p1", name: "Rustaceans", unread_count: 3, my_role: "member" });
  const chess = makePod({ id: "p2", name: "Chess Club", is_member: false, my_role: null, invite_code: null, member_count: 40 });
  const msg = (n: number, body: string, over: Partial<PodMessage> = {}) =>
    makeMessage({ id: `m${n}`, body, created_at: `2026-12-10T10:00:0${n}Z`, updated_at: `2026-12-10T10:00:0${n}Z`, ...over });

  http.on("GET", "/profiles/me", { id: "u1", username: "ada", display_name: "Ada L", avatar_url: null, bio: "", created_at: "2026-01-01T00:00:00Z", counts: { posts: 0, followers: 0, following: 0 }, is_following: null, is_me: true });
  http.on("GET", "/pods/mine", { items: [rust], next_cursor: null });
  http.on("GET", "/pods/discover", { items: [rust, chess], next_cursor: null });
  http.on("GET", "/pods/p1", rust);
  http.on("GET", "/pods/p1/channels", {
    items: [makeChannel({ id: "c1", name: "general", unread_count: 3 }), makeChannel({ id: "c2", name: "news", kind: "announcement", position: 1 })],
    next_cursor: null,
  });
  http.on("GET", "/pods/p1/members", { items: [makeMember({ role: "owner", online: true }), makeMember({ user: makePodUser({ id: "u2", username: "bob", display_name: "Bob" }) })], next_cursor: null });
  http.on("GET", "/pods/channels/c1/messages", { items: [msg(3, "see you at 8"), msg(2, "who is joining?"), msg(1, "welcome to the pod")], next_cursor: null });
  http.on("POST", "/pods/channels/c1/read", null);
  return { rust, chess };
}
