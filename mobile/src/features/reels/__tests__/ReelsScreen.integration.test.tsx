import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react-native";
import { Dimensions, Share } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeComment, makeVideo } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { ReelsScreen } from "../screens/ReelsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

const goBack = jest.fn();
const H = Dimensions.get("window").height;

const reel = (n: number, over = {}) =>
  makeVideo({
    id: `r${n}`,
    kind: "reel",
    title: `Reel ${n}`,
    hls_url: `https://cdn.test/r${n}.m3u8`,
    like_count: n * 10,
    ...over,
  });

function renderScreen(startId?: string) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  const props = {
    route: { key: "r", name: "Reels", params: { startId } },
    navigation: { goBack },
  } as unknown as RootStackScreenProps<"Reels">;
  return render(
    <QueryClientProvider client={client}>
      <ReelsScreen {...props} />
    </QueryClientProvider>,
  );
}

const players = () => screen.queryAllByTestId("expo-av-video");
const swipeTo = (index: number) =>
  fireEvent(screen.getByTestId("reels-list"), "momentumScrollEnd", {
    nativeEvent: { contentOffset: { x: 0, y: index * H }, contentSize: { height: 99999, width: 1 }, layoutMeasurement: { height: H, width: 1 } },
  });

beforeEach(() => {
  http.reset();
  goBack.mockReset();
  http.on("GET", "/reels", { items: [reel(1), reel(2), reel(3)], next_cursor: null });
  http.on("GET", "/videos/r1/comments", { items: [makeComment({ body: "reel comment" })], next_cursor: null });
});

describe("<ReelsScreen /> (HTTP mocked)", () => {
  it("only_visible_reel_plays", async () => {
    renderScreen();
    await screen.findByText("Reel 1");
    expect(players()).toHaveLength(1);
    expect(players()[0].props.source).toEqual({ uri: "https://cdn.test/r1.m3u8" });
    expect(players()[0].props.shouldPlay).toBe(true);
    expect(players()[0].props.isLooping).toBe(true);

    act(() => swipeTo(1));
    await waitFor(() => expect(players()[0].props.source).toEqual({ uri: "https://cdn.test/r2.m3u8" }));
    expect(players()).toHaveLength(1);
  });

  it("starts_at_the_reel_the_shelf_opened", async () => {
    renderScreen("r3");
    await screen.findByText("Reel 3");
    expect(players()).toHaveLength(1);
    expect(players()[0].props.source).toEqual({ uri: "https://cdn.test/r3.m3u8" });
  });

  it("swipe_loads_next_page_near_end", async () => {
    http.on("GET", "/reels", (req) =>
      req.params?.cursor === "p2"
        ? { items: [reel(4), reel(5)], next_cursor: null }
        : { items: [reel(1), reel(2), reel(3)], next_cursor: "p2" },
    );
    renderScreen();
    await screen.findByText("Reel 1");
    expect(http.callsTo("GET", "/reels").filter((c) => c.params?.cursor === "p2")).toHaveLength(0);

    act(() => swipeTo(1)); // 2 reels left -> within the lookahead window
    await waitFor(() =>
      expect(http.callsTo("GET", "/reels").filter((c) => c.params?.cursor === "p2")).toHaveLength(1),
    );
    // The new page is appended: its reels can be reached by swiping on.
    await waitFor(() => {
      act(() => swipeTo(3)); // clamps to the last loaded reel until page 2 has arrived
      expect(players()[0].props.source).toEqual({ uri: "https://cdn.test/r4.m3u8" });
    });
  });

  it("like_toggles_optimistically_and_rolls_back_on_error", async () => {
    http.fail("POST", "/videos/r1/like", 500);
    renderScreen();
    await screen.findByText("Reel 1");

    fireEvent.press(screen.getByLabelText("Like reel"));
    expect(screen.getByLabelText("Unlike reel")).toBeTruthy(); // optimistic
    expect(screen.getByText("11")).toBeTruthy();

    await waitFor(() => expect(screen.getByLabelText("Like reel")).toBeTruthy()); // rolled back
    expect(screen.getByText("10")).toBeTruthy();
  });

  it("like_confirms_with_the_server_count", async () => {
    http.on("POST", "/videos/r1/like", { liked: true, like_count: 7 });
    renderScreen();
    await screen.findByText("Reel 1");
    fireEvent.press(screen.getByLabelText("Like reel"));
    expect(await screen.findByText("7")).toBeTruthy();
  });

  it("records_one_view_for_the_playing_reel", async () => {
    http.on("POST", "/videos/r1/views", { counted: true });
    renderScreen();
    await screen.findByText("Reel 1");
    act(() => players()[0].props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 4000, durationMillis: 30000 }));
    act(() => players()[0].props.onPlaybackStatusUpdate({ isLoaded: true, positionMillis: 5000, durationMillis: 30000 }));
    await waitFor(() => expect(http.callsTo("POST", "/videos/r1/views")).toHaveLength(1));
  });

  it("comment_button_opens_a_sheet_with_the_comments_and_closes", async () => {
    renderScreen();
    await screen.findByText("Reel 1");
    fireEvent.press(screen.getByLabelText("Comments"));
    expect(await screen.findByText(/reel comment/)).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Close comments"));
    await waitFor(() => expect(screen.queryByText(/reel comment/)).toBeNull());
  });

  it("share_opens_the_system_share_sheet", async () => {
    const share = jest.spyOn(Share, "share").mockResolvedValue({ action: "sharedAction" });
    renderScreen();
    await screen.findByText("Reel 1");
    fireEvent.press(screen.getByLabelText("Share"));
    expect(share).toHaveBeenCalledWith(expect.objectContaining({ message: expect.stringContaining("Reel 1") }));
    share.mockRestore();
  });

  it("back_button_leaves_the_pager", async () => {
    renderScreen();
    await screen.findByText("Reel 1");
    fireEvent.press(screen.getByLabelText("Back"));
    expect(goBack).toHaveBeenCalled();
  });

  it("an_untitled_reel_shows_its_author_only", async () => {
    http.on("GET", "/reels", { items: [reel(1, { title: "" })], next_cursor: null });
    renderScreen();
    expect(await screen.findByText("@ada")).toBeTruthy();
  });

  it("shows_an_empty_state", async () => {
    http.on("GET", "/reels", { items: [], next_cursor: null });
    renderScreen();
    expect(await screen.findByText("No reels yet.")).toBeTruthy();
    expect(players()).toHaveLength(0);
  });

  it("shows_an_error_with_retry", async () => {
    http.fail("GET", "/reels", 500);
    renderScreen();
    expect(await screen.findByText("Couldn't load reels.")).toBeTruthy();
    http.on("GET", "/reels", { items: [reel(1)], next_cursor: null });
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Reel 1")).toBeTruthy();
  });

  it("superlike_button_on_a_reel_uses_the_video_content_type", async () => {
    http.on("GET", "/reels", { items: [reel(1)], next_cursor: null });
    http.on("GET", "/superlikes/video/r1/summary", { count: 0, total_units: 0, viewer_count: 0 });
    http.on("POST", "/superlikes", { id: "s1", amount_minor: 5000, fee_minor: 500, creator_amount_minor: 4500, wallet_balance_minor: 0, created_at: "x" });
    renderScreen();
    fireEvent.press((await screen.findAllByLabelText("Superlike"))[0]!);
    fireEvent.press(await screen.findByText("5x · ₹50.00"));
    await screen.findByText("Superlike sent");
    expect(http.callsTo("POST", "/superlikes")[0]!.body).toEqual({ content_type: "video", content_id: "r1", tier: 5 });
  });
});
