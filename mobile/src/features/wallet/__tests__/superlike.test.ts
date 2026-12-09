import { SUPERLIKE_TIERS, creatorShare, platformFee } from "../lib/superlike";

describe("superlike tiers", () => {
  it("matches the backend: 1x=₹10, 5x=₹50, 10x=₹100", () => {
    expect(SUPERLIKE_TIERS.map((t) => [t.tier, t.amountMinor])).toEqual([
      [1, 1000],
      [5, 5000],
      [10, 10000],
    ]);
  });
  it("takes a 10% platform fee rounded down and gives the rest to the creator", () => {
    expect(platformFee(1000)).toBe(100);
    expect(creatorShare(1000)).toBe(900);
    expect(platformFee(5)).toBe(0);
    expect(creatorShare(5)).toBe(5);
    expect(platformFee(99) + creatorShare(99)).toBe(99);
  });
});
