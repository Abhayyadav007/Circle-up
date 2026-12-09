import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { apiClient } from "@/api/client";

import { DashboardScreen } from "../screens/DashboardScreen";
import { contentItem, emptyDashboard, renderScreen, studioComment } from "../test-utils";

jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn() } }));
const get = apiClient.get as jest.Mock;

beforeEach(() => jest.clearAllMocks());

describe("<DashboardScreen />", () => {
  it("dashboard_shows_zero_state", async () => {
    get.mockResolvedValue({ data: emptyDashboard });
    renderScreen(<DashboardScreen />);

    await waitFor(() => expect(screen.getByText("Subscribers")).toBeTruthy());
    expect(screen.queryByText(/NaN/)).toBeNull();
    expect(screen.getByLabelText("Subscribers value").props.children).toBe("0");
    expect(screen.getByText("No videos yet")).toBeTruthy();
    expect(screen.getByText("No comments yet")).toBeTruthy();
    expect(get).toHaveBeenCalledWith("/studio/dashboard");
  });

  it("shows stats, recent content and latest comments", async () => {
    get.mockResolvedValue({
      data: {
        ...emptyDashboard,
        subscribers: 1200,
        last_28_days: { views: 15_000, watch_time_ms: 90 * 60_000, subscribers_gained: 4 },
        recent_content: [contentItem()],
        latest_comments: [studioComment()],
      },
    });
    renderScreen(<DashboardScreen />);

    await waitFor(() => expect(screen.getByText("My first video")).toBeTruthy());
    expect(screen.getByText("1.2K")).toBeTruthy();
    expect(screen.getByText("15K")).toBeTruthy();
    expect(screen.getByText("1.5 h")).toBeTruthy();
    expect(screen.getByText("Great video!")).toBeTruthy();
  });

  it("shows an error with retry when the request fails", async () => {
    get.mockRejectedValueOnce({ status: 500, code: "x", message: "boom" });
    get.mockResolvedValueOnce({ data: emptyDashboard });
    renderScreen(<DashboardScreen />);

    const retry = await screen.findByText("Retry");
    fireEvent.press(retry);
    await waitFor(() => expect(screen.getByText("Subscribers")).toBeTruthy());
  });
});
