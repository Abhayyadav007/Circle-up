import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { apiClient } from "@/api/client";
import { useAuthStore } from "@/store/authStore";

import { AccountScreen } from "../screens/AccountScreen";
import { renderScreen } from "../test-utils";

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  useNavigation: () => ({ navigate: mockNavigate }),
}));
jest.mock("@/api/client", () => ({ apiClient: { get: jest.fn() } }));
jest.mock("@/features/auth/api/googleSignIn", () => ({
  getGoogleIdToken: jest.fn(),
  googleSignOut: jest.fn(async () => undefined),
}));

const get = apiClient.get as jest.Mock;

const me = {
  id: "u1",
  username: "ada",
  display_name: "Ada L",
  bio: "hi",
  avatar_url: null,
  created_at: "2026-01-01T00:00:00Z",
  counts: { posts: 3, followers: 7, following: 2 },
  is_following: null,
  is_me: true,
};

beforeEach(() => {
  jest.clearAllMocks();
  get.mockResolvedValue({ data: me });
});

describe("<AccountScreen />", () => {
  it("shows the profile summary", async () => {
    renderScreen(<AccountScreen />);
    expect(await screen.findByText("Ada L")).toBeTruthy();
    expect(screen.getByText("@ada")).toBeTruthy();
    expect(screen.getByText("7")).toBeTruthy();
    expect(get).toHaveBeenCalledWith("/profiles/me");
  });

  it("lists every Studio section", async () => {
    renderScreen(<AccountScreen />);
    await screen.findByText("Ada L");
    for (const label of [
      "Dashboard", "Content", "Analytics", "Comments", "Customization", "Settings",
      "Earn", "Live", "Subtitles", "Copyright", "Audio library",
    ]) {
      expect(screen.getByText(label)).toBeTruthy();
    }
  });

  it("opens working sections and placeholders", async () => {
    renderScreen(<AccountScreen />);
    await screen.findByText("Ada L");

    fireEvent.press(screen.getByText("Analytics"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioAnalytics");

    fireEvent.press(screen.getByText("Earn"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioEarnings");

    fireEvent.press(screen.getByText("Live"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioPlaceholder", {
      title: "Live",
      project: "Live streaming (project 2)",
    });
  });

  it("earn_is_a_real_section_not_a_coming_soon_placeholder", async () => {
    renderScreen(<AccountScreen />);
    await screen.findByText("Ada L");
    expect(screen.getAllByText("Soon")).toHaveLength(4); // Live, Subtitles, Copyright, Audio library
  });

  it("keeps the sign-out behaviour of the old Profile tab", async () => {
    await useAuthStore.getState().setTokens({ accessToken: "a", refreshToken: "r" });
    renderScreen(<AccountScreen />);
    await screen.findByText("Ada L");

    fireEvent.press(screen.getByText("Log out"));
    await waitFor(() => expect(useAuthStore.getState().isAuthenticated).toBe(false));
  });

  it("shows a retryable error when the profile fails but still lists Studio", async () => {
    get.mockRejectedValueOnce({ status: 500, code: "x", message: "boom" });
    renderScreen(<AccountScreen />);
    expect(await screen.findByText("Couldn't load your profile.")).toBeTruthy();
    expect(screen.getByText("Dashboard")).toBeTruthy();
    expect(screen.getByText("Log out")).toBeTruthy();
  });
});
