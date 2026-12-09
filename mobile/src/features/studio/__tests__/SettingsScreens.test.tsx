import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { apiClient } from "@/api/client";

import { CustomizationScreen } from "../screens/CustomizationScreen";
import { SettingsScreen } from "../screens/SettingsScreen";
import { renderScreen, settingsFixture } from "../test-utils";

jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn(), patch: jest.fn() } }));
const get = apiClient.get as jest.Mock;
const patch = apiClient.patch as jest.Mock;

beforeEach(() => {
  jest.clearAllMocks();
  get.mockResolvedValue({ data: settingsFixture });
});

describe("<CustomizationScreen />", () => {
  it("prefills name and bio and saves only what changed", async () => {
    patch.mockResolvedValue({ data: { ...settingsFixture, bio: "new bio" } });
    renderScreen(<CustomizationScreen />);

    const bio = await screen.findByDisplayValue("hello");
    expect(screen.getByDisplayValue("Ada")).toBeTruthy();
    fireEvent.changeText(bio, "new bio");
    fireEvent.press(screen.getByText("Save"));

    await waitFor(() => expect(patch).toHaveBeenCalledWith("/studio/settings", { bio: "new bio" }));
    expect(await screen.findByText("Saved")).toBeTruthy();
  });

  it("clears display name with null when emptied", async () => {
    patch.mockResolvedValue({ data: { ...settingsFixture, display_name: null } });
    renderScreen(<CustomizationScreen />);

    fireEvent.changeText(await screen.findByDisplayValue("Ada"), "  ");
    fireEvent.press(screen.getByText("Save"));
    await waitFor(() =>
      expect(patch).toHaveBeenCalledWith("/studio/settings", { display_name: null }),
    );
  });

  it("disables Save until something changes and surfaces server errors", async () => {
    patch.mockRejectedValue({ status: 400, code: "bad_request", message: "bio must be 500 characters or fewer" });
    renderScreen(<CustomizationScreen />);

    const bio = await screen.findByDisplayValue("hello");
    expect(screen.getByRole("button", { name: "Save" }).props.accessibilityState.disabled).toBe(true);
    fireEvent.changeText(bio, "x");
    fireEvent.press(screen.getByText("Save"));
    expect(await screen.findByText("bio must be 500 characters or fewer")).toBeTruthy();
  });
});

describe("<SettingsScreen />", () => {
  it("shows the current default visibility and updates it", async () => {
    patch.mockResolvedValue({ data: { ...settingsFixture, default_visibility: "private" } });
    renderScreen(<SettingsScreen />);

    await screen.findByText("Default visibility for new uploads");
    fireEvent.press(screen.getByText("Private"));
    await waitFor(() =>
      expect(patch).toHaveBeenCalledWith("/studio/settings", { default_visibility: "private" }),
    );
  });
});
