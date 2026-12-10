import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeCampaign } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import type { CampaignStats } from "../api/types";
import { CampaignStatsScreen } from "../screens/CampaignStatsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const props = { route: { key: "k", name: "StudioCampaignStats", params: { campaignId: "c1" } } } as unknown as RootStackScreenProps<"StudioCampaignStats">;
const stats = (o: Partial<CampaignStats> = {}): CampaignStats => ({
  campaign_id: "c1",
  range: "28d",
  totals: { impressions: 2000, clicks: 50, spend: 2000, ctr: 0.025 },
  days: [
    { day: "2026-12-08", impressions: 1000, clicks: 20, spend: 1000 },
    { day: "2026-12-09", impressions: 1000, clicks: 30, spend: 1000 },
  ],
  ...o,
});

beforeEach(() => {
  http.reset();
  http.on("GET", "/ads/campaigns/c1", makeCampaign());
  http.on("GET", "/ads/campaigns/c1/stats", ({ params }) => stats({ range: params?.range as never }));
});
const render = () => renderWithProviders(<CampaignStatsScreen {...props} />);

describe("<CampaignStatsScreen />", () => {
  it("shows_totals_ctr_and_spend", async () => {
    render();
    expect(await screen.findByLabelText("Impressions value")).toHaveProperty("props.children", "2K");
    expect(screen.getByLabelText("Clicks value")).toHaveProperty("props.children", "50");
    expect(screen.getByLabelText("CTR value")).toHaveProperty("props.children", "2.50%");
    expect(screen.getByLabelText("Spend value")).toHaveProperty("props.children", "2,000 credits");
  });

  it("renders_the_daily_chart", async () => {
    render();
    expect(await screen.findByLabelText("Impressions per day")).toBeTruthy();
  });

  it("zero_activity_shows_zeros_not_nan", async () => {
    http.on("GET", "/ads/campaigns/c1/stats", stats({ totals: { impressions: 0, clicks: 0, spend: 0, ctr: 0 }, days: [] }));
    render();
    expect(await screen.findByLabelText("CTR value")).toHaveProperty("props.children", "0.00%");
    expect(screen.getByLabelText("Impressions value")).toHaveProperty("props.children", "0");
    expect(screen.queryByText(/NaN/)).toBeNull();
  });

  it("switching_range_refetches_with_that_range", async () => {
    render();
    await screen.findByLabelText("CTR value");
    fireEvent.press(screen.getByText("7 days"));
    await waitFor(() => expect(http.callsTo("GET", "/ads/campaigns/c1/stats").some((c) => c.params?.range === "7d")).toBe(true));
  });

  it("shows_campaign_name_and_delivery_status", async () => {
    render();
    expect(await screen.findByText("Mug launch")).toBeTruthy();
    expect(screen.getByText("Serving")).toBeTruthy();
  });

  it("stats_failure_offers_retry", async () => {
    http.fail("GET", "/ads/campaigns/c1/stats", 500);
    render();
    expect(await screen.findByText("Couldn't load stats.")).toBeTruthy();
  });
});
