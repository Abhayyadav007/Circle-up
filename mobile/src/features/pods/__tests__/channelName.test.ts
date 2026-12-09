import { normalizeChannelName } from "../channelName";

describe("normalizeChannelName", () => {
  it("lowercases_and_turns_spaces_into_dashes", () => {
    expect(normalizeChannelName("  Game Night ")).toBe("game-night");
  });
  it("drops_characters_outside_a_to_z_0_9_dash", () => {
    expect(normalizeChannelName("héllo_wörld!#1")).toBe("hllowrld1");
  });
  it("collapses_repeated_dashes_and_trims_them", () => {
    expect(normalizeChannelName("--a   b--")).toBe("a-b");
  });
  it("caps_at_32_characters", () => {
    expect(normalizeChannelName("a".repeat(40))).toHaveLength(32);
  });
  it("returns_empty_for_nothing_usable", () => {
    expect(normalizeChannelName("!!! ???")).toBe("");
    expect(normalizeChannelName("😀")).toBe("");
  });
});
