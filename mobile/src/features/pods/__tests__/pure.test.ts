import { nextDelayMs } from "../realtime/backoff";
import { tokenizeMentions } from "../chat/mentions";
import { normalizeInviteCode } from "../invite";

describe("nextDelayMs", () => {
  it("doubles_each_attempt_from_one_second", () => {
    expect([0, 1, 2, 3].map((a) => nextDelayMs(a, () => 0.5))).toEqual([1000, 2000, 4000, 8000]);
  });
  it("caps_at_thirty_seconds", () => {
    expect(nextDelayMs(20, () => 0.5)).toBe(30_000);
  });
  it("applies_plus_minus_twenty_percent_jitter", () => {
    expect(nextDelayMs(0, () => 0)).toBe(800);
    expect(nextDelayMs(0, () => 1)).toBe(1200);
  });
  it("never_exceeds_the_cap_even_with_jitter", () => {
    expect(nextDelayMs(50, () => 1)).toBeLessThanOrEqual(30_000);
  });
  it("treats_negative_attempts_as_zero", () => {
    expect(nextDelayMs(-3, () => 0.5)).toBe(1000);
  });
});

describe("tokenizeMentions", () => {
  it("splits_text_and_mentions", () => {
    expect(tokenizeMentions("hi @ada and @bob_2!")).toEqual([
      { type: "text", text: "hi " },
      { type: "mention", text: "@ada", username: "ada" },
      { type: "text", text: " and " },
      { type: "mention", text: "@bob_2", username: "bob_2" },
      { type: "text", text: "!" },
    ]);
  });
  it("ignores_at_signs_inside_words_like_emails", () => {
    expect(tokenizeMentions("mail me a@b.com")).toEqual([{ type: "text", text: "mail me a@b.com" }]);
  });
  it("handles_empty_and_mention_only", () => {
    expect(tokenizeMentions("")).toEqual([]);
    expect(tokenizeMentions("@ada")).toEqual([{ type: "mention", text: "@ada", username: "ada" }]);
  });
  it("keeps_unicode_text_intact", () => {
    expect(tokenizeMentions("مرحبا @ada 👋")).toEqual([
      { type: "text", text: "مرحبا " },
      { type: "mention", text: "@ada", username: "ada" },
      { type: "text", text: " 👋" },
    ]);
  });
  it("matches_the_server_rules_3_to_30_ascii_word_characters", () => {
    expect(tokenizeMentions("@ab is too short")).toEqual([{ type: "text", text: "@ab is too short" }]);
    expect(tokenizeMentions(`@${"a".repeat(31)}`)).toEqual([{ type: "text", text: `@${"a".repeat(31)}` }]);
    expect(tokenizeMentions(`@${"a".repeat(30)}`)).toHaveLength(1);
    expect(tokenizeMentions("@clé")).toEqual([{ type: "text", text: "@clé" }]);
  });
  it("matches_the_server_on_punctuation_and_double_at", () => {
    expect(tokenizeMentions("(@cleo)")).toEqual([
      { type: "text", text: "(" },
      { type: "mention", text: "@cleo", username: "cleo" },
      { type: "text", text: ")" },
    ]);
    expect(tokenizeMentions("@@cleo")).toEqual([
      { type: "text", text: "@" },
      { type: "mention", text: "@cleo", username: "cleo" },
    ]);
    expect(tokenizeMentions("🎉@dev🎉")[1]).toEqual({ type: "mention", text: "@dev", username: "dev" });
  });
  it("does_not_treat_a_bare_at_as_a_mention", () => {
    expect(tokenizeMentions("@ and @@")).toEqual([{ type: "text", text: "@ and @@" }]);
  });
});

describe("normalizeInviteCode", () => {
  it("uppercases_and_strips_spaces_and_dashes", () => {
    expect(normalizeInviteCode(" ab12-cd34 ")).toBe("AB12CD34");
  });
  it("returns_empty_for_blank", () => {
    expect(normalizeInviteCode("  - ")).toBe("");
  });
});
