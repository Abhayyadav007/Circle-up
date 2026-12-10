import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react-native";

import { VideosScreen } from "@/features/videos/screens/VideosScreen";
import { installMockBackend, makeLiveStream, makeVideo, page } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { LiveShelf } from "../components/LiveShelf";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const mockNavigate = jest.fn();
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ navigate: mockNavigate }),
}));

describe("<LiveShelf />", () => {
  it("renders_nothing_when_no_one_is_live", () => {
    render(<LiveShelf streams={[]} onOpen={jest.fn()} />);
    expect(screen.queryByText("Live now")).toBeNull();
  });

  it("shows_title_author_viewers_and_a_LIVE_badge_per_stream", () => {
    render(<LiveShelf streams={[makeLiveStream({ viewer_count: 1234 })]} onOpen={jest.fn()} />);
    expect(screen.getByText("Live now")).toBeTruthy();
    expect(screen.getByText("LIVE")).toBeTruthy();
    expect(screen.getByText("Building in public")).toBeTruthy();
    expect(screen.getByText(/Grace H/)).toBeTruthy();
    expect(screen.getByText(/1\.2K watching/)).toBeTruthy();
  });

  it("tapping_a_tile_opens_that_stream", () => {
    const onOpen = jest.fn();
    render(<LiveShelf streams={[makeLiveStream({ id: "lx" })]} onOpen={onOpen} />);
    fireEvent.press(screen.getByLabelText("Open live stream Building in public"));
    expect(onOpen).toHaveBeenCalledWith("lx");
  });
});

describe("Videos tab live shelf (HTTP mocked)", () => {
  const renderScreen = () =>
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <VideosScreen />
      </QueryClientProvider>,
    );
  beforeEach(() => {
    http.reset();
    mockNavigate.mockReset();
    http.on("GET", "/reels", page([]));
    http.on("GET", "/videos", page([makeVideo({ title: "Learning Rust" })]));
  });

  it("shows_streams_that_are_live_and_opens_the_live_watch_page", async () => {
    http.on("GET", "/live/streams", page([makeLiveStream({ id: "l9", title: "Late night coding" })]));
    renderScreen();
    fireEvent.press(await screen.findByLabelText("Open live stream Late night coding"));
    expect(mockNavigate).toHaveBeenCalledWith("LiveWatch", { streamId: "l9" });
    expect(screen.getByText("Learning Rust")).toBeTruthy();
  });

  it("the_video_grid_still_works_when_the_live_endpoint_fails", async () => {
    http.fail("GET", "/live/streams", 500);
    renderScreen();
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(screen.queryByText("Live now")).toBeNull();
  });

  it("hides_the_shelf_while_searching", async () => {
    http.on("GET", "/live/streams", page([makeLiveStream()]));
    renderScreen();
    await screen.findByText("Live now");
    fireEvent.changeText(screen.getByPlaceholderText("Search videos"), "rust");
    fireEvent(screen.getByPlaceholderText("Search videos"), "submitEditing");
    expect(await screen.findByText("Learning Rust")).toBeTruthy();
    expect(screen.queryByText("Live now")).toBeNull();
  });
});

describe("default mock backend", () => {
  it("serves_a_live_stream_so_the_app_can_be_demoed_with_mock_data", async () => {
    installMockBackend();
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <VideosScreen />
      </QueryClientProvider>,
    );
    expect(await screen.findByLabelText("Open live stream Building in public")).toBeTruthy();
  });
});
