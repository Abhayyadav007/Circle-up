/** Stores + ads journey through the real navigator (HTTP faked). */
import { fireEvent, screen } from "@testing-library/react-native";
import { Linking } from "react-native";

import { http } from "@/test/mockHttp";
import { makeCampaign, makeCredits, makeProduct, makeStore, makeTag, makeVideo } from "@/test/fixtures";

import { press, renderApp, signedIn, tapTab } from "./harness";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));
jest.mock("@/features/auth/api/googleSignIn", () => ({ getGoogleIdToken: jest.fn(), googleSignOut: jest.fn(async () => undefined) }));

const me = { id: "u1", username: "ada", display_name: "Ada", bio: "", avatar_url: null, created_at: "2026-01-01T00:00:00Z", counts: { posts: 0, followers: 0, following: 0 }, is_following: null, is_me: true };

beforeEach(() => {
  http.reset();
  signedIn();
  jest.spyOn(Linking, "openURL").mockResolvedValue(true);
  http.on("GET", "/profiles/me", me);
  http.on("GET", "/feed", { items: [], next_cursor: null });
});

describe("stores and ads journeys", () => {
  it("studio_stores_lists_stores_and_opens_the_manager", async () => {
    http.on("GET", "/me/stores", { items: [makeStore()], next_cursor: null });
    http.on("GET", "/stores/s1", makeStore());
    http.on("GET", "/stores/s1/products", { items: [makeProduct()], next_cursor: null });
    renderApp();
    await tapTab("Account");
    await press("Stores");
    await screen.findByText("Ada's Shop");
    await press("Ada's Shop");
    expect(await screen.findByText("Blue mug")).toBeTruthy();
    expect(screen.getByLabelText("Add product")).toBeTruthy();
  });

  it("studio_ads_lists_campaigns_and_opens_stats", async () => {
    http.on("GET", "/ads/credits", makeCredits());
    http.on("GET", "/ads/campaigns", { items: [makeCampaign()], next_cursor: null });
    http.on("GET", "/ads/campaigns/c1", makeCampaign());
    http.on("GET", "/ads/campaigns/c1/stats", { campaign_id: "c1", range: "28d", totals: { impressions: 10, clicks: 1, spend: 10, ctr: 0.1 }, days: [] });
    renderApp();
    await tapTab("Account");
    await press("Ads");
    await screen.findByText("Mug launch");
    await press("Mug launch");
    expect(await screen.findByText("10.00%")).toBeTruthy();
  });

  it("viewer_taps_a_chip_on_the_watch_page_then_the_store_then_the_shop", async () => {
    http.on("GET", "/videos", { items: [makeVideo()], next_cursor: null });
    http.on("GET", "/reels", { items: [], next_cursor: null });
    http.on("GET", "/videos/v1", makeVideo());
    http.on("GET", "/videos/v1/comments", { items: [], next_cursor: null });
    http.on("GET", "/profiles/ada", { ...me, id: "u9", is_me: false, is_following: false });
    http.on("GET", "/videos/v1/products", { items: [makeTag()] });
    http.on("GET", "/stores/s1", makeStore({ is_owner: false }));
    http.on("GET", "/stores/s1/products", { items: [makeProduct()], next_cursor: null });
    renderApp();
    await tapTab("Videos");
    await screen.findByText("Learning Rust");
    await press("Learning Rust");
    await screen.findByText("Blue mug · ₹499.00");
    await press("Blue mug · ₹499.00");
    await press("View store");
    expect(await screen.findByText("Handmade things")).toBeTruthy();
    fireEvent.press(await screen.findByText("Blue mug"));
    fireEvent.press(screen.getByLabelText("Visit shop"));
    expect(Linking.openURL).toHaveBeenCalledWith("https://shop.example/mug");
  });
});
