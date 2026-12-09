import { makeMessage, makePodUser } from "@/test/fixtures/pods";

import {
  addOptimistic,
  applyDeleted,
  applyReactionCounts,
  isLocal,
  markFailed,
  mergeMessages,
  removeLocal,
  resolveReply,
  sinceCursor,
} from "../chat/messageList";

const at = <T,>(a: T[], i: number): T => {
  const v = a.at(i);
  if (v === undefined) throw new Error(`no element at ${i}`);
  return v;
};

const m = (n: number, over = {}) =>
  makeMessage({ id: `m${n}`, body: `msg ${n}`, created_at: `2026-12-10T10:00:0${n}Z`, updated_at: `2026-12-10T10:00:0${n}Z`, ...over });

describe("mergeMessages", () => {
  it("keeps_oldest_to_newest_order_regardless_of_arrival_order", () => {
    expect(mergeMessages([m(3)], [m(1), m(2)]).map((x) => x.id)).toEqual(["m1", "m2", "m3"]);
  });
  it("dedupes_the_same_id_delivered_twice", () => {
    expect(mergeMessages([m(1)], [m(1), m(1)])).toHaveLength(1);
  });
  it("breaks_timestamp_ties_by_id", () => {
    const a = m(1, { id: "b", created_at: "2026-12-10T10:00:00Z" });
    const b = m(1, { id: "a", created_at: "2026-12-10T10:00:00Z" });
    expect(mergeMessages([], [a, b]).map((x) => x.id)).toEqual(["a", "b"]);
  });
  it("newer_updated_at_wins_but_a_stale_copy_never_overwrites", () => {
    const edited = m(1, { body: "edited", updated_at: "2026-12-10T10:05:00Z", edited_at: "2026-12-10T10:05:00Z" });
    expect(mergeMessages([m(1)], [edited])[0]?.body).toBe("edited");
    expect(mergeMessages([edited], [m(1)])[0]?.body).toBe("edited");
  });
  it("a_tombstone_beats_an_older_live_copy", () => {
    const dead = m(1, { body: "", deleted_at: "2026-12-10T10:06:00Z", updated_at: "2026-12-10T10:06:00Z" });
    const out = mergeMessages([m(1)], [dead]);
    expect(at(out, 0).deleted_at).not.toBeNull();
  });
  it("replaces_the_optimistic_copy_with_the_server_message_by_nonce", () => {
    const pending = addOptimistic([], { nonce: "n1", body: "hi", channelId: "c1", author: makePodUser(), now: "2026-12-10T10:00:09Z" });
    const server = m(1, { client_nonce: "n1", body: "hi" });
    const out = mergeMessages(pending, [server]);
    expect(out).toHaveLength(1);
    expect(at(out, 0).id).toBe("m1");
    expect(isLocal(at(out, 0))).toBe(false);
  });
  it("does_not_mutate_its_inputs", () => {
    const a = [m(2)];
    Object.freeze(a);
    expect(() => mergeMessages(a, [m(1)])).not.toThrow();
  });
});

describe("optimistic sending", () => {
  const base = () => addOptimistic([m(1)], { nonce: "n1", body: "yo", channelId: "c1", author: makePodUser(), replyToId: "m1", now: "2026-12-10T10:00:09Z" });

  it("appends_a_pending_local_message_carrying_the_nonce_and_reply", () => {
    const out = base();
    const local = at(out, -1);
    expect(local).toMatchObject({ id: "local:n1", client_nonce: "n1", body: "yo", reply_to_id: "m1", pending: true });
    expect(isLocal(local)).toBe(true);
  });
  it("markFailed_flags_it_for_retry_and_stops_pending", () => {
    const local = markFailed(base(), "n1").find((x) => x.id === "local:n1");
    expect(local).toMatchObject({ failed: true, pending: false });
  });
  it("removeLocal_drops_it", () => {
    expect(removeLocal(base(), "n1").map((x) => x.id)).toEqual(["m1"]);
  });
  it("unconfirmed_local_messages_stay_pinned_below_server_messages_even_with_a_skewed_clock", () => {
    const skewed = addOptimistic([m(1)], { nonce: "n2", body: "x", channelId: "c1", author: makePodUser(), now: "2000-01-01T00:00:00Z" });
    expect(mergeMessages(skewed, [m(5)]).map((x) => x.id)).toEqual(["m1", "m5", "local:n2"]);
    expect(mergeMessages(base(), [m(5)]).map((x) => x.id)).toEqual(["m1", "m5", "local:n1"]);
  });
});

describe("applyDeleted", () => {
  it("clears_the_body_and_sets_deleted_at", () => {
    const out = applyDeleted([m(1)], "m1", "2026-12-10T11:00:00Z");
    expect(at(out, 0)).toMatchObject({ body: "", deleted_at: "2026-12-10T11:00:00Z" });
  });
  it("ignores_unknown_ids", () => {
    expect(applyDeleted([m(1)], "zzz", "2026-12-10T11:00:00Z")).toEqual([m(1)]);
  });
});

describe("applyReactionCounts", () => {
  const withMine = m(1, { reactions: [{ emoji: "👍", count: 2, me: true }] });
  it("updates_counts_and_keeps_my_flag_for_emojis_that_remain", () => {
    const out = applyReactionCounts([withMine], "m1", [{ emoji: "👍", count: 3 }, { emoji: "🔥", count: 1 }]);
    expect(at(out, 0).reactions).toEqual([
      { emoji: "👍", count: 3, me: true },
      { emoji: "🔥", count: 1, me: false },
    ]);
  });
  it("drops_emojis_that_reached_zero_or_disappeared", () => {
    expect(applyReactionCounts([withMine], "m1", [])[0]?.reactions).toEqual([]);
  });
});

describe("resolveReply", () => {
  it("uses_the_embedded_preview_when_the_target_is_not_loaded", () => {
    const msg = m(2, { reply_to_id: "m1", reply_to: { id: "m1", author: makePodUser(), body: "orig", deleted_at: null } });
    expect(resolveReply([msg], msg)).toMatchObject({ body: "orig", deleted: false });
  });
  it("falls_back_to_the_loaded_message", () => {
    const msg = m(2, { reply_to_id: "m1" });
    expect(resolveReply([m(1), msg], msg)).toMatchObject({ body: "msg 1", deleted: false });
  });
  it("marks_deleted_targets", () => {
    const dead = m(1, { body: "", deleted_at: "2026-12-10T11:00:00Z" });
    const msg = m(2, { reply_to_id: "m1" });
    expect(resolveReply([dead, msg], msg)).toMatchObject({ deleted: true });
  });
  it("is_null_without_a_reply_and_unknown_when_target_not_loaded", () => {
    expect(resolveReply([m(1)], m(1))).toBeNull();
    expect(resolveReply([], m(2, { reply_to_id: "gone" }))).toMatchObject({ unknown: true });
  });
});

describe("sinceCursor", () => {
  it("is_the_max_updated_at_of_server_messages_ignoring_local", () => {
    const list = addOptimistic([m(1), m(3, { updated_at: "2026-12-10T10:09:00Z" })], { nonce: "n", body: "x", channelId: "c1", author: makePodUser(), now: "2030-01-01T00:00:00Z" });
    expect(sinceCursor(list)).toBe("2026-12-10T10:09:00Z");
  });
  it("is_null_for_an_empty_list", () => {
    expect(sinceCursor([])).toBeNull();
  });
});
