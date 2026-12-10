import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen, waitFor } from "@testing-library/react-native";

import { makeVideo } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { VideosScreen } from "../screens/VideosScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ navigate: mockNavigate }),
}));

function renderScreen() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <VideosScreen />
    </QueryClientProvider>,
  );
}

const reel = makeVideo({ id: "r1", kind: "reel", title: "" });
const vids = [makeVideo({ id: "v1", title: "Learning Rust" }), makeVideo({ id: "v2", title: "Async deep dive" })];

beforeEach(() => {
  http.reset();
  mockNavigate.mockReset();
  http.on("GET", "/reels", { items: [reel], next_cursor: null });
  http.on("GET", "/videos", { items: vids, next_cursor: null });
});

describe("<VideosScreen /> (HTTP mocked)", () => {
  it("shows_the_reels_shelf_and_video_grid", async () => {
    renderScreen();
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(screen.getByText("Async deep dive")).toBeTruthy();
    expect(screen.getByText("Reels")).toBeTruthy();
    expect(screen.getByLabelText("Open reel 1")).toBeTruthy();
  });

  it("tapping_a_video_opens_the_watch_page", async () => {
    renderScreen();
    fireEvent.press(await screen.findByText("Async deep dive"));
    expect(mockNavigate).toHaveBeenCalledWith("Watch", { videoId: "v2" });
  });

  it("tapping_a_reel_opens_the_reels_pager_at_that_reel", async () => {
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Open reel 1"));
    expect(mockNavigate).toHaveBeenCalledWith("Reels", { startId: "r1" });
  });

  it("tapping_an_author_opens_their_profile", async () => {
    renderScreen();
    fireEvent.press((await screen.findAllByLabelText("Open ada's profile"))[0]);
    expect(mockNavigate).toHaveBeenCalledWith("UserProfile", { username: "ada" });
  });

  it("searching_by_title_sends_q", async () => {
    renderScreen();
    await screen.findByText("Learning Rust");
    http.on("GET", "/videos", { items: [vids[1]], next_cursor: null });
    const input = screen.getByPlaceholderText("Search videos");
    fireEvent.changeText(input, "async");
    fireEvent(input, "submitEditing");
    // Boolean assert: a failing poll that prints a host element is slow enough to exhaust the waitFor timeout. await waitFor(() => expect(screen.queryByText("Learning Rust") === null).toBe(true));
    expect(http.callsTo("GET", "/videos").some((c) => c.params?.q === "async")).toBe(true);
  });

  it("loads_the_next_page_at_the_end_of_the_list", async () => {
    http.on("GET", "/videos", (req) =>
      req.params?.cursor === "p2"
        ? { items: [makeVideo({ id: "v3", title: "Page two video" })], next_cursor: null }
        : { items: vids, next_cursor: "p2" },
    );
    renderScreen();
    const list = await screen.findByTestId("videos-list");
    fireEvent(list, "endReached");
    expect(await screen.findByText("Page two video")).toBeTruthy();
  });

  it("shows_an_empty_state_with_no_videos", async () => {
    http.on("GET", "/reels", { items: [], next_cursor: null });
    http.on("GET", "/videos", { items: [], next_cursor: null });
    renderScreen();
    expect(await screen.findByText("No videos yet.")).toBeTruthy();
    expect(screen.queryByText("Reels")).toBeNull();
  });

  it("shows_an_error_with_retry_and_recovers", async () => {
    http.fail("GET", "/videos", 500);
    renderScreen();
    expect(await screen.findByText("Couldn't load videos.")).toBeTruthy();
    http.on("GET", "/videos", { items: vids, next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
  });

  it("still_shows_videos_when_the_reels_shelf_fails", async () => {
    http.fail("GET", "/reels", 500);
    renderScreen();
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(screen.queryByText("Reels")).toBeNull();
  });
});
