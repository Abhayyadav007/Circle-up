import { mergeChat } from "../chatMerge";

const m = (id: number) => ({ id });

describe("mergeChat", () => {
  it("appends_new_messages_in_server_order", () => {
    expect(mergeChat([m(1)], [m(2), m(3)]).map((x) => x.id)).toEqual([1, 2, 3]);
  });
  it("drops_duplicates_from_an_overlapping_poll", () => {
    expect(mergeChat([m(1), m(2)], [m(2), m(3)]).map((x) => x.id)).toEqual([1, 2, 3]);
  });
  it("keeps_only_the_newest_cap_messages", () => {
    const many = Array.from({ length: 5 }, (_, i) => m(i));
    expect(mergeChat([], many, 3).map((x) => x.id)).toEqual([2, 3, 4]);
  });
  it("returns_the_same_array_when_nothing_new_arrived", () => {
    const cur = [m(1)];
    expect(mergeChat(cur, [m(1)])).toBe(cur);
    expect(mergeChat(cur, [])).toBe(cur);
  });
  it("removes_a_deleted_message", () => {
    expect(mergeChat([m(1), m(2)], [], 200, [1]).map((x) => x.id)).toEqual([2]);
  });
  it("orders_by_id_when_an_older_message_arrives_after_my_own_send", () => {
    expect(mergeChat([m(5)], [m(4)]).map((x) => x.id)).toEqual([4, 5]);
  });
});
