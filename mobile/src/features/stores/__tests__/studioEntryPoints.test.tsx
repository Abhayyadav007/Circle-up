import { NavigationContext } from "@react-navigation/native";
import { fireEvent, screen } from "@testing-library/react-native";

import { AccountScreen } from "@/features/studio/screens/AccountScreen";
import { ContentScreen } from "@/features/studio/screens/ContentScreen";
import { contentItem } from "@/features/studio/test-utils";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("@/features/auth/api/googleSignIn", () => ({ getGoogleIdToken: jest.fn(), googleSignOut: jest.fn(async () => undefined) }));
const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => {
  const actual = jest.requireActual("@react-navigation/native");
  return { ...actual, useNavigation: () => ({ navigate: mockNavigate }) };
});

beforeEach(() => {
  http.reset();
  mockNavigate.mockReset();
  http.on("GET", "/profiles/me", { id: "u1", username: "ada", display_name: "Ada", bio: "", avatar_url: null, created_at: "2026-01-01T00:00:00Z", counts: { posts: 0, followers: 0, following: 0 }, is_following: null, is_me: true });
});

describe("Account tab Studio rows", () => {
  it("lists_stores_and_ads_and_navigates", async () => {
    renderWithProviders(<AccountScreen />);
    fireEvent.press(await screen.findByText("Stores"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioStores");
    fireEvent.press(screen.getByText("Ads"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioAds");
  });
});

describe("Studio content row tagging", () => {
  const renderContent = () =>
    renderWithProviders(
      <NavigationContext.Provider value={{ navigate: mockNavigate } as never}>
        <ContentScreen />
      </NavigationContext.Provider>,
    );

  it("video_and_reel_tag_via_the_videos_endpoint_and_posts_via_posts", async () => {
    http.on("GET", "/studio/content", {
      items: [contentItem({ id: "v1", title: "Vid" }), contentItem({ id: "p1", kind: "post", title: "Pic", status: null, visibility: null })],
      next_cursor: null,
    });
    renderContent();
    fireEvent.press(await screen.findByLabelText("Tag products on Vid"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioTagProducts", { target: "videos", id: "v1", title: "Vid" });
    fireEvent.press(screen.getByLabelText("Tag products on Pic"));
    expect(mockNavigate).toHaveBeenCalledWith("StudioTagProducts", { target: "posts", id: "p1", title: "Pic" });
  });

  it("items_that_cant_be_edited_have_no_tag_action", async () => {
    http.on("GET", "/studio/content", { items: [contentItem({ id: "v1", title: "Vid", can_edit: false })], next_cursor: null });
    renderContent();
    await screen.findByText("Vid");
    expect(screen.queryByLabelText("Tag products on Vid")).toBeNull();
  });
});
