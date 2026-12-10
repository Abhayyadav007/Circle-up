import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react-native";

import { installMockBackend, mixedFeedPage, page, postCard } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { FeedScreen } from "../screens/FeedScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ navigate: mockNavigate }),
}));

function renderScreen() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <FeedScreen />
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  installMockBackend();
  mockNavigate.mockReset();
});

describe("<FeedScreen /> mixed home feed (HTTP mocked)", () => {
  it("renders_posts_reels_and_videos_together", async () => {
    renderScreen();
    expect(await screen.findByText("Learning Rust")).toBeTruthy(); // video card
    expect(screen.getByText("Quick tip")).toBeTruthy(); // reel card
    expect(screen.getByText(/Sunset over the bay/)).toBeTruthy(); // post card
  });

  it("tapping_a_video_card_opens_the_watch_page", async () => {
    renderScreen();
    fireEvent.press(await screen.findByText("Learning Rust"));
    expect(mockNavigate).toHaveBeenCalledWith("Watch", { videoId: "v1" });
  });

  it("tapping_a_reel_card_opens_the_reels_pager_at_that_reel", async () => {
    renderScreen();
    fireEvent.press(await screen.findByText("Quick tip"));
    expect(mockNavigate).toHaveBeenCalledWith("Reels", { startId: "r1" });
  });

  it("tapping_a_post_comment_button_opens_post_detail", async () => {
    renderScreen();
    await screen.findByText(/Sunset over the bay/);
    fireEvent.press(screen.getByText("💬 1"));
    expect(mockNavigate).toHaveBeenCalledWith("PostDetail", { postId: "p1" });
  });

  it("legacy_post_items_without_a_kind_still_render_as_posts", async () => {
    const { kind: _kind, ...legacy } = postCard() as { kind: string };
    http.on("GET", "/feed", page([legacy]));
    renderScreen();
    expect(await screen.findByText(/Sunset over the bay/)).toBeTruthy();
  });

  it("shows_the_empty_state_for_an_empty_feed", async () => {
    http.on("GET", "/feed", page([]));
    renderScreen();
    expect(await screen.findByText(/Your feed is quiet/)).toBeTruthy();
  });

  it("shows_an_error_with_retry_when_the_feed_fails", async () => {
    http.fail("GET", "/feed", 500, "boom");
    renderScreen();
    expect(await screen.findByText(/Couldn't load your feed/)).toBeTruthy();
    http.on("GET", "/feed", mixedFeedPage());
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
  });

  it("post_cards_have_a_superlike_button_using_the_post_content_type", async () => {
    http.on("GET", "/superlikes/post/p1/summary", { count: 1, total_units: 1, viewer_count: 0 });
    http.on("POST", "/superlikes", { id: "s1", amount_minor: 1000, fee_minor: 100, creator_amount_minor: 900, wallet_balance_minor: 0, created_at: "x" });
    renderScreen();
    await screen.findByText(/Sunset over the bay/);
    // The post card is the only card whose summary is mocked for content type "post".
    fireEvent.press(await screen.findByText("1"));
    fireEvent.press(await screen.findByText("1x · ₹10.00"));
    await screen.findByText("Superlike sent");
    expect(http.callsTo("POST", "/superlikes")[0]!.body).toEqual({ content_type: "post", content_id: "p1", tier: 1 });
  });
});
