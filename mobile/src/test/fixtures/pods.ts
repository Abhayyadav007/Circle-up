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
  author: makePodUser({ id: "u2", username: "bob", display_name: "Bob" }),
  body: "hello",
  reply_to_id: null,
  reply_to: null,
  client_nonce: null,
  reactions: [],
  created_at: "2026-12-10T10:00:01Z",
  updated_at: "2026-12-10T10:00:01Z",
  edited_at: null,
  deleted_at: null,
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
