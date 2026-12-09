import { http } from "@/test/mockHttp";
import { makeCampaign, makeCredits } from "@/test/fixtures";

import { adsApi } from "../api/adsApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
beforeEach(() => http.reset());

describe("adsApi", () => {
  it("reads_credits_and_grants_test_credits", async () => {
    http.on("GET", "/ads/credits", makeCredits());
    http.on("POST", "/ads/credits/grant", makeCredits({ balance: 6000 }));
    expect((await adsApi.credits()).balance).toBe(5000);
    expect((await adsApi.grant(1000)).balance).toBe(6000);
    expect(http.callsTo("POST", "/ads/credits/grant")[0]?.body).toEqual({ amount: 1000 });
  });

  it("lists_creates_and_patches_campaigns", async () => {
    http.on("GET", "/ads/campaigns", { items: [makeCampaign()], next_cursor: null });
    http.on("POST", "/ads/campaigns", makeCampaign());
    http.on("PATCH", "/ads/campaigns/c1", makeCampaign({ status: "paused" }));
    http.on("DELETE", "/ads/campaigns/c1", null);
    await adsApi.campaigns("cur");
    expect(http.callsTo("GET", "/ads/campaigns")[0]?.params).toEqual({ cursor: "cur", limit: 20 });
    await adsApi.createCampaign({
      store_id: "s1", name: "N", objective: "views", daily_budget: 1, total_budget: 2,
      creatives: [{ video_id: "v1", headline: "H", cta: "shop_now" }],
    });
    await adsApi.updateCampaign("c1", { status: "paused" });
    await adsApi.archiveCampaign("c1");
    expect(http.callsTo("PATCH", "/ads/campaigns/c1")[0]?.body).toEqual({ status: "paused" });
    expect(http.callsTo("DELETE", "/ads/campaigns/c1")).toHaveLength(1);
  });

  it("fetches_stats_for_a_range", async () => {
    http.on("GET", "/ads/campaigns/c1/stats", { campaign_id: "c1", range: "7d", totals: { impressions: 0, clicks: 0, spend: 0, ctr: 0 }, days: [] });
    await adsApi.stats("c1", "7d");
    expect(http.callsTo("GET", "/ads/campaigns/c1/stats")[0]?.params).toEqual({ range: "7d" });
  });

  it("records_impression_and_click_for_a_serve", async () => {
    http.on("POST", "/ads/serves/sv1/impression", {});
    http.on("POST", "/ads/serves/sv1/click", {});
    await adsApi.impression("sv1");
    await adsApi.click("sv1");
    expect(http.callsTo("POST", "/ads/serves/sv1/impression")).toHaveLength(1);
    expect(http.callsTo("POST", "/ads/serves/sv1/click")).toHaveLength(1);
  });

  it("adds_and_deactivates_creatives", async () => {
    http.on("POST", "/ads/campaigns/c1/creatives", {});
    http.on("DELETE", "/ads/creatives/cr1", null);
    await adsApi.addCreative("c1", { post_id: "p1", headline: "H", cta: "learn_more" });
    await adsApi.deactivateCreative("cr1");
    expect(http.callsTo("POST", "/ads/campaigns/c1/creatives")[0]?.body).toEqual({ post_id: "p1", headline: "H", cta: "learn_more" });
  });
});
