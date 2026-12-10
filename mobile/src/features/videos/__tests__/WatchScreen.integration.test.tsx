import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeComment, makeVideo } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { WatchScreen } from "../screens/WatchScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

const push = jest.fn();
const navigate = jest.fn();

function renderScreen() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  const props = {
    route: { key: "w", name: "Watch", params: { videoId: "v1" } },
    navigation: { push, navigate },
  } as unknown as RootStackScreenProps<"Watch">;
  return render(
    <QueryClientProvider client={client}>
      <WatchScreen {...props} />
    </QueryClientProvider>,
  );
}

const profile = (over = {}) => ({ id: "u1", username: "ada", is_following: false, is_me: false, counts: { followers: 5 }, ...over });

beforeEach(() => {
  http.reset();
  push.mockReset();
  navigate.mockReset();
  http.on("GET", "/videos/v1", makeVideo());
  http.on("GET", "/profiles/ada", profile());
  http.on("GET", "/videos/v1/comments", { items: [makeComment({ body: "Great talk" })], next_cursor: null });
  http.on("GET", "/videos", {
    items: [makeVideo(), makeVideo({ id: "v2", title: "Up next one" })],
    next_cursor: null,
  });
});

const player = () => screen.getByTestId("expo-av-video");

describe("<WatchScreen /> (HTTP mocked)", () => {
  it("shows_the_player_title_author_stats_and_description", async () => {
    renderScreen();
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(player().props.source).toEqual({ uri: "https://cdn.test/v1/master.m3u8" });
    expect(player().props.shouldPlay).toBe(true);
    expect(screen.getByText("1.2K views")).toBeTruthy();
    expect(screen.getByText("A tour")).toBeTruthy();
    expect(screen.getByText("Ada L")).toBeTruthy();
  });

  it("watch_screen_records_view_after_progress", async () => {
    http.on("POST", "/videos/v1/views", { counted: true });
    renderScreen();
    await screen.findByText("Learning Rust");

    act(() => player().props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 1000, durationMillis: 185000 }));
    expect(http.callsTo("POST", "/videos/v1/views")).toHaveLength(0);

    act(() => player().props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 3500, durationMillis: 185000 }));
    act(() => player().props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 6000, durationMillis: 185000 }));
    await waitFor(() => expect(http.callsTo("POST", "/videos/v1/views")).toHaveLength(1));
    expect(http.callsTo("POST", "/videos/v1/views")[0]?.body).toEqual({ watched_ms: 3500 });
  });

  it("liking_posts_and_updates_the_count", async () => {
    http.on("POST", "/videos/v1/like", { liked: true, like_count: 4 });
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Like"));
    await waitFor(() => expect(http.callsTo("POST", "/videos/v1/like")).toHaveLength(1));
    expect(await screen.findByLabelText("Unlike")).toBeTruthy();
    expect(screen.getByText("4")).toBeTruthy();
  });

  it("a_failed_like_rolls_back", async () => {
    http.fail("POST", "/videos/v1/like", 500);
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Like"));
    await waitFor(() => expect(screen.getByLabelText("Like")).toBeTruthy());
    expect(screen.getByText("3")).toBeTruthy();
  });

  it("subscribe_follows_the_author", async () => {
    http.on("PUT", "/profiles/ada/follow", { following: true, followers_count: 6 });
    renderScreen();
    fireEvent.press(await screen.findByText("Subscribe"));
    await waitFor(() => expect(http.callsTo("PUT", "/profiles/ada/follow")).toHaveLength(1));
  });

  it("shows_subscribed_state_and_unsubscribes", async () => {
    http.on("GET", "/profiles/ada", profile({ is_following: true }));
    http.on("DELETE", "/profiles/ada/follow", { following: false, followers_count: 4 });
    renderScreen();
    fireEvent.press(await screen.findByText("Subscribed"));
    await waitFor(() => expect(http.callsTo("DELETE", "/profiles/ada/follow")).toHaveLength(1));
  });

  it("hides_subscribe_on_your_own_video", async () => {
    http.on("GET", "/profiles/ada", profile({ is_me: true }));
    renderScreen();
    await screen.findByText("Learning Rust");
    await waitFor(() => expect(http.callsTo("GET", "/profiles/ada")).toHaveLength(1));
    expect(screen.queryByText("Subscribe")).toBeNull();
  });

  it("shows_comments", async () => {
    renderScreen();
    expect(await screen.findByText(/Great talk/)).toBeTruthy();
  });

  it("up_next_excludes_the_current_video_and_opens_another", async () => {
    renderScreen();
    expect(await screen.findByText("Up next one")).toBeTruthy();
    expect(screen.getAllByText("Learning Rust")).toHaveLength(1);
    fireEvent.press(screen.getByText("Up next one"));
    expect(push).toHaveBeenCalledWith("Watch", { videoId: "v2" });
  });

  it("a_video_still_processing_shows_a_message_not_a_player", async () => {
    http.on("GET", "/videos/v1", makeVideo({ status: "processing", hls_url: null }));
    renderScreen();
    expect(await screen.findByText("This video is still processing. Check back soon.")).toBeTruthy();
    expect(screen.queryByTestId("expo-av-video")).toBeNull();
  });

  it("a_failed_video_shows_why_and_does_not_crash", async () => {
    http.on("GET", "/videos/v1", makeVideo({ status: "failed", hls_url: null }));
    renderScreen();
    expect(await screen.findByText("This video couldn't be processed.")).toBeTruthy();
    expect(screen.getByText("Learning Rust")).toBeTruthy();
  });

  it("an_unknown_or_private_video_shows_not_found", async () => {
    http.fail("GET", "/videos/v1", 404);
    renderScreen();
    expect(await screen.findByText("Video not found")).toBeTruthy();
  });

  it("a_server_error_offers_retry", async () => {
    http.fail("GET", "/videos/v1", 500);
    renderScreen();
    expect(await screen.findByText("Couldn't load this video.")).toBeTruthy();
    http.on("GET", "/videos/v1", makeVideo());
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
  });

  it("superlike_button_sends_a_video_superlike_from_the_watch_page", async () => {
    http.on("GET", "/superlikes/video/v1/summary", { count: 2, total_units: 6, viewer_count: 0 });
    http.on("POST", "/superlikes", { id: "s1", amount_minor: 1000, fee_minor: 100, creator_amount_minor: 900, wallet_balance_minor: 4000, created_at: "x" });
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Superlike"));
    fireEvent.press(await screen.findByText("1x · ₹10.00"));
    expect(await screen.findByText("Superlike sent")).toBeTruthy();
    expect(http.callsTo("POST", "/superlikes")[0]!.body).toEqual({ content_type: "video", content_id: "v1", tier: 1 });
  });
});
