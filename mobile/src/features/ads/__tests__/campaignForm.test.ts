import { MAX_BUDGET, parseKeywords, validateCampaignForm } from "../lib/campaignForm";

const base = {
  storeId: "s1",
  name: "Launch",
  objective: "views" as const,
  dailyBudget: "100",
  totalBudget: "1000",
  days: "",
  placements: ["feed" as const],
  keywords: "",
  contentKind: "video" as const,
  contentId: "v1",
  headline: "Buy now",
  cta: "shop_now" as const,
  balance: 5000,
  now: new Date("2026-12-10T00:00:00Z"),
};

describe("parseKeywords", () => {
  it("splits_trims_lowercases_and_dedupes", () => {
    expect(parseKeywords(" Mugs, coffee ,MUGS,, ")).toEqual(["mugs", "coffee"]);
    expect(parseKeywords("")).toEqual([]);
  });
});

describe("validateCampaignForm", () => {
  it("builds_a_create_payload", () => {
    const r = validateCampaignForm(base);
    expect(r).toEqual({
      ok: true,
      value: {
        store_id: "s1",
        name: "Launch",
        objective: "views",
        daily_budget: 100,
        total_budget: 1000,
        placements: ["feed"],
        keywords: [],
        creatives: [{ video_id: "v1", headline: "Buy now", cta: "shop_now" }],
      },
    });
  });
  it("uses_post_id_for_posts_and_video_id_for_reels", () => {
    const post = validateCampaignForm({ ...base, contentKind: "post", contentId: "p1" });
    expect(post.ok && post.value.creatives[0]).toEqual({ post_id: "p1", headline: "Buy now", cta: "shop_now" });
    const reel = validateCampaignForm({ ...base, contentKind: "reel", contentId: "r1" });
    expect(reel.ok && reel.value.creatives[0]?.video_id).toBe("r1");
  });
  it("days_sets_an_end_date", () => {
    const r = validateCampaignForm({ ...base, days: "7" });
    expect(r.ok && r.value.ends_at).toBe("2026-12-17T00:00:00.000Z");
  });
  it("rejects_missing_choices_and_bad_text", () => {
    const r = validateCampaignForm({ ...base, storeId: "", name: " ", contentId: "", headline: "x".repeat(91), placements: [] });
    expect(r).toEqual({
      ok: false,
      errors: {
        store: "Choose a store.",
        name: "Enter a campaign name.",
        content: "Choose what to promote.",
        headline: "Headline can be up to 90 characters.",
        placements: "Choose at least one placement.",
      },
    });
  });
  it("rejects_bad_budgets", () => {
    for (const [daily, total, key] of [["0", "10", "dailyBudget"], ["abc", "10", "dailyBudget"], ["20", "10", "dailyBudget"], ["1", "0", "totalBudget"], ["1", String(MAX_BUDGET + 1), "totalBudget"], ["1.5", "10", "dailyBudget"]] as const) {
      const r = validateCampaignForm({ ...base, dailyBudget: daily, totalBudget: total });
      expect(r.ok).toBe(false);
      expect(!r.ok && key in r.errors).toBe(true);
    }
  });
  it("rejects_a_budget_above_the_balance", () => {
    const r = validateCampaignForm({ ...base, totalBudget: "6000", balance: 5000 });
    expect(!r.ok && r.errors.totalBudget).toBe("Not enough test credits.");
  });
  it("rejects_bad_days_and_too_many_keywords", () => {
    expect(validateCampaignForm({ ...base, days: "0" }).ok).toBe(false);
    expect(validateCampaignForm({ ...base, days: "x" }).ok).toBe(false);
    const kw = Array.from({ length: 21 }, (_, i) => `k${i}`).join(",");
    const r = validateCampaignForm({ ...base, keywords: kw });
    expect(!r.ok && r.errors.keywords).toBe("Use up to 20 keywords of 40 characters or fewer.");
  });
});
