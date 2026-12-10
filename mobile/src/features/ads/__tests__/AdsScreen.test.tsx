import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";

import { makeCampaign, makeCredits } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { AdsScreen } from "../screens/AdsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const navigate = jest.fn();
const render = () =>
  renderWithProviders(
    <NavigationContext.Provider value={{ navigate } as never}>
      <AdsScreen />
    </NavigationContext.Provider>,
  );

beforeEach(() => {
  http.reset();
  navigate.mockReset();
  http.on("GET", "/ads/credits", makeCredits());
  http.on("GET", "/ads/campaigns", { items: [makeCampaign()], next_cursor: null });
});

describe("<AdsScreen />", () => {
  it("shows_test_credit_balance_and_campaigns_with_spend", async () => {
    render();
    expect(await screen.findByText("5,000 credits")).toBeTruthy();
    expect(screen.getByText("Test credits (not real money)")).toBeTruthy();
    expect(await screen.findByText("Mug launch")).toBeTruthy();
    expect(screen.getByText("Serving · 250 / 1,000 credits")).toBeTruthy();
  });

  it("empty_state_invites_a_first_campaign", async () => {
    http.on("GET", "/ads/campaigns", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("No campaigns yet.")).toBeTruthy();
  });

  it("new_campaign_and_row_taps_navigate", async () => {
    render();
    fireEvent.press(await screen.findByLabelText("New campaign"));
    expect(navigate).toHaveBeenCalledWith("StudioCreateCampaign");
    fireEvent.press(await screen.findByText("Mug launch"));
    expect(navigate).toHaveBeenCalledWith("StudioCampaignStats", { campaignId: "c1" });
  });

  it("pause_sends_status_paused_and_resume_sends_active", async () => {
    http.on("PATCH", "/ads/campaigns/c1", makeCampaign({ status: "paused" }));
    render();
    await act(async () => fireEvent.press(await screen.findByLabelText("Pause Mug launch")));
    expect(http.callsTo("PATCH", "/ads/campaigns/c1")[0]?.body).toEqual({ status: "paused" });
  });

  it("paused_campaign_offers_resume", async () => {
    http.on("GET", "/ads/campaigns", { items: [makeCampaign({ status: "paused", delivery: "paused" })], next_cursor: null });
    http.on("PATCH", "/ads/campaigns/c1", makeCampaign());
    render();
    await act(async () => fireEvent.press(await screen.findByLabelText("Resume Mug launch")));
    expect(http.callsTo("PATCH", "/ads/campaigns/c1")[0]?.body).toEqual({ status: "active" });
  });

  it("archived_campaign_has_no_toggle", async () => {
    http.on("GET", "/ads/campaigns", { items: [makeCampaign({ status: "archived", delivery: "archived" })], next_cursor: null });
    render();
    await screen.findByText("Mug launch");
    expect(screen.queryByLabelText("Pause Mug launch")).toBeNull();
    expect(screen.queryByLabelText("Resume Mug launch")).toBeNull();
  });

  it("failed_pause_shows_the_server_message", async () => {
    http.fail("PATCH", "/ads/campaigns/c1", 400, "campaign is archived");
    render();
    await act(async () => fireEvent.press(await screen.findByLabelText("Pause Mug launch")));
    expect(await screen.findByText("campaign is archived")).toBeTruthy();
  });

  it("grant_button_adds_test_credits_when_enabled", async () => {
    http.on("POST", "/ads/credits/grant", makeCredits({ balance: 6000 }));
    render();
    await act(async () => fireEvent.press(await screen.findByLabelText("Add 1,000 test credits")));
    expect(http.callsTo("POST", "/ads/credits/grant")[0]?.body).toEqual({ amount: 1000 });
  });

  it("grant_button_is_hidden_when_the_server_disables_grants", async () => {
    http.on("GET", "/ads/credits", makeCredits({ grants_enabled: false }));
    render();
    await screen.findByText("5,000 credits");
    expect(screen.queryByLabelText("Add 1,000 test credits")).toBeNull();
  });

  it("failed_load_shows_a_retryable_error", async () => {
    http.fail("GET", "/ads/campaigns", 500);
    render();
    expect(await screen.findByText("Couldn't load your campaigns.")).toBeTruthy();
  });
});
