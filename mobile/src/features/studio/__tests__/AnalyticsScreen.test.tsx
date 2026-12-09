import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { apiClient } from "@/api/client";

import { AnalyticsScreen } from "../screens/AnalyticsScreen";
import { analytics, renderScreen } from "../test-utils";

jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn() } }));
const get = apiClient.get as jest.Mock;

beforeEach(() => jest.clearAllMocks());

describe("<AnalyticsScreen />", () => {
  it("defaults to 28 days and shows zero totals without NaN", async () => {
    get.mockResolvedValue({ data: analytics() });
    renderScreen(<AnalyticsScreen />);

    await screen.findByText("Views");
    expect(get).toHaveBeenCalledWith("/studio/analytics", { params: { range: "28d" } });
    expect(screen.queryByText(/NaN/)).toBeNull();
    expect(screen.getByText("No top content yet")).toBeTruthy();
    expect(screen.getByLabelText("Views over time")).toBeTruthy();
  });

  it("analytics_range_switch_refetches", async () => {
    get.mockResolvedValue({ data: analytics() });
    renderScreen(<AnalyticsScreen />);
    await screen.findByText("Views");

    get.mockResolvedValue({
      data: analytics({
        totals: { views: 42, watch_time_ms: 0, subscribers_gained: 0 },
        top_content: [
          { id: "v1", kind: "video", title: "Top one", thumbnail_url: null, views: 42, watch_time_ms: 60_000 },
        ],
      }),
    });
    fireEvent.press(screen.getByText("7 days"));

    await waitFor(() =>
      expect(get).toHaveBeenLastCalledWith("/studio/analytics", { params: { range: "7d" } }),
    );
    expect(await screen.findByText("Top one")).toBeTruthy();
    expect(screen.getByText("42")).toBeTruthy();
  });
});
