import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";

import { makeCampaign, makeCredits, makeStore } from "@/test/fixtures";
import { contentItem } from "@/features/studio/test-utils";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { CreateCampaignScreen } from "../screens/CreateCampaignScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const replace = jest.fn();
const render = () =>
  renderWithProviders(
    <NavigationContext.Provider value={{ replace } as never}>
      <CreateCampaignScreen />
    </NavigationContext.Provider>,
  );
const fill = (label: string, v: string) => fireEvent.changeText(screen.getByLabelText(label), v);
const submit = () => act(async () => fireEvent.press(screen.getByLabelText("Launch campaign")));

beforeEach(() => {
  http.reset();
  replace.mockReset();
  http.on("GET", "/ads/credits", makeCredits());
  http.on("GET", "/me/stores", { items: [makeStore(), makeStore({ id: "s2", name: "Paused", status: "paused" })], next_cursor: null });
  http.on("GET", "/studio/content", {
    items: [contentItem({ id: "v1", title: "My first video" }), contentItem({ id: "v2", title: "Private cut", visibility: "private" }), contentItem({ id: "v3", title: "Still processing", status: "processing" })],
    next_cursor: null,
  });
});

async function fillValid() {
  fireEvent.press(await screen.findByLabelText("Store Ada's Shop"));
  fireEvent.press(await screen.findByLabelText("Promote My first video"));
  fill("Campaign name", "Launch");
  fill("Daily budget", "100");
  fill("Total budget", "1000");
  fill("Headline", "Our mugs");
}

describe("<CreateCampaignScreen />", () => {
  it("offers_only_active_stores_and_publicly_listed_ready_content", async () => {
    render();
    expect(await screen.findByLabelText("Store Ada's Shop")).toBeTruthy();
    expect(screen.queryByLabelText("Store Paused")).toBeNull();
    expect(await screen.findByLabelText("Promote My first video")).toBeTruthy();
    expect(screen.queryByLabelText("Promote Private cut")).toBeNull();
    expect(screen.queryByLabelText("Promote Still processing")).toBeNull();
  });

  it("invalid_form_shows_errors_and_sends_nothing", async () => {
    render();
    await screen.findByLabelText("Store Ada's Shop");
    await submit();
    expect(screen.getByText("Choose a store.")).toBeTruthy();
    expect(screen.getByText("Enter a campaign name.")).toBeTruthy();
    expect(http.callsTo("POST", "/ads/campaigns")).toHaveLength(0);
  });

  it("creates_the_campaign_with_one_creative_and_opens_its_stats", async () => {
    http.on("POST", "/ads/campaigns", makeCampaign({ id: "new" }));
    render();
    await fillValid();
    fireEvent.press(screen.getByLabelText("Objective clicks"));
    await submit();
    expect(http.callsTo("POST", "/ads/campaigns")[0]?.body).toEqual({
      store_id: "s1",
      name: "Launch",
      objective: "clicks",
      daily_budget: 100,
      total_budget: 1000,
      placements: ["feed", "reels", "videos"],
      keywords: [],
      creatives: [{ video_id: "v1", headline: "Our mugs", cta: "shop_now" }],
    });
    expect(replace).toHaveBeenCalledWith("StudioCampaignStats", { campaignId: "new" });
  });

  it("a_budget_above_the_balance_is_rejected_locally", async () => {
    render();
    await fillValid();
    fill("Total budget", "9000");
    await submit();
    expect(screen.getByText("Not enough test credits.")).toBeTruthy();
    expect(http.callsTo("POST", "/ads/campaigns")).toHaveLength(0);
  });

  it("server_rejection_is_shown_and_nothing_navigates", async () => {
    http.fail("POST", "/ads/campaigns", 400, "insufficient credits");
    render();
    await fillValid();
    await submit();
    expect(await screen.findByText("insufficient credits")).toBeTruthy();
    expect(replace).not.toHaveBeenCalled();
  });

  it("no_active_store_tells_the_user_to_create_one", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("Create a store before running ads.")).toBeTruthy();
  });

  it("placements_can_be_toggled_off", async () => {
    http.on("POST", "/ads/campaigns", makeCampaign({ id: "new" }));
    render();
    await fillValid();
    fireEvent.press(screen.getByLabelText("Placement reels"));
    await submit();
    expect((http.callsTo("POST", "/ads/campaigns")[0]?.body as { placements: string[] }).placements).toEqual(["feed", "videos"]);
  });
});
