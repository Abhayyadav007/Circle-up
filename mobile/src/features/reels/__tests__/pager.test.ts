import { activeIndexFromOffset, shouldLoadMore, startIndexFor } from "../pager";

describe("activeIndexFromOffset", () => {
  it("snaps_to_the_nearest_page", () => {
    expect(activeIndexFromOffset(0, 800, 5)).toBe(0);
    expect(activeIndexFromOffset(799, 800, 5)).toBe(1);
    expect(activeIndexFromOffset(1600, 800, 5)).toBe(2);
  });
  it("clamps_to_the_list", () => {
    expect(activeIndexFromOffset(-50, 800, 5)).toBe(0);
    expect(activeIndexFromOffset(99_999, 800, 5)).toBe(4);
  });
  it("is_zero_before_the_height_is_measured_or_with_no_items", () => {
    expect(activeIndexFromOffset(500, 0, 5)).toBe(0);
    expect(activeIndexFromOffset(500, 800, 0)).toBe(0);
  });
});

describe("shouldLoadMore", () => {
  it("loads_when_within_two_of_the_end", () => {
    expect(shouldLoadMore(3, 5, true)).toBe(true);
    expect(shouldLoadMore(4, 5, true)).toBe(true);
  });
  it("waits_while_far_from_the_end", () => {
    expect(shouldLoadMore(2, 5, true)).toBe(false);
  });
  it("never_loads_without_a_next_page", () => {
    expect(shouldLoadMore(4, 5, false)).toBe(false);
  });
});

describe("startIndexFor", () => {
  const reels = [{ id: "a" }, { id: "b" }, { id: "c" }];
  it("finds_the_start_reel", () => {
    expect(startIndexFor(reels, "c")).toBe(2);
  });
  it("falls_back_to_the_first_reel", () => {
    expect(startIndexFor(reels, undefined)).toBe(0);
    expect(startIndexFor(reels, "zzz")).toBe(0);
  });
});
