import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { fireEvent, render, screen } from "@testing-library/react-native";

import { FeedScreen } from "@/features/feed/screens/FeedScreen";
import { ProfileScreen } from "@/features/profile/screens/ProfileScreen";
import { VideosScreen } from "@/features/videos/screens/VideosScreen";
import { makeImageVariants, makePost, makeProfile, page, postCard, reelCard, videoCard, installMockBackend } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { PostDetailScreen } from "../screens/PostDetailScreen";


jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

let mockParams: Record<string, unknown> | undefined;
jest.mock("@react-navigation/native", () => ({
  ...jest.requireActual("@react-navigation/native"),
  useNavigation: () => ({ navigate: jest.fn() }),
  useRoute: () => ({ params: mockParams }),
}));

const detailProps = { route: { params: { postId: "p1" } } } as unknown as React.ComponentProps<typeof PostDetailScreen>;
const ORIGINAL = "https://cdn.test/p1.jpg";
const variants = makeImageVariants("p1");

function renderUi(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}

/** URIs of every network image currently rendered. */
const imageUris = () => screen.queryAllByTestId("remote-image").map((i) => i.props.source.uri);

beforeEach(() => {
  installMockBackend();
  mockParams = undefined;
});

describe("feed post cards", () => {
  it("use_the_medium_variant_when_present", async () => {
    http.on("GET", "/feed", page([postCard({ image_variants: variants })]));
    renderUi(<FeedScreen />);
    await screen.findByText(/Sunset over the bay/);
    expect(imageUris()).toContain(variants.medium_url);
    expect(imageUris()).not.toContain(ORIGINAL);
  });

  it("fall_back_to_image_url_when_variants_are_null", async () => {
    http.on("GET", "/feed", page([postCard({ image_variants: null })]));
    renderUi(<FeedScreen />);
    await screen.findByText(/Sunset over the bay/);
    expect(imageUris()).toContain(ORIGINAL);
  });

  it("render_video_and_reel_thumbnails_next_to_posts", async () => {
    renderUi(<FeedScreen />);
    await screen.findByText("Learning Rust");
    expect(imageUris()).toEqual(expect.arrayContaining(["https://cdn.test/v1.jpg"]));
  });
});

describe("post detail", () => {
  beforeEach(() => {
    http.on("GET", "/posts/p1", makePost({ image_variants: variants }));
    http.on("GET", "/posts/p1/comments", page([]));
  });

  it("uses_the_medium_variant", async () => {
    renderUi(<PostDetailScreen {...detailProps} />);
    await screen.findByText(/Sunset over the bay/);
    expect(imageUris()).toContain(variants.medium_url);
  });

  it("falls_back_to_image_url_without_variants", async () => {
    http.on("GET", "/posts/p1", makePost({ image_variants: null }));
    renderUi(<PostDetailScreen {...detailProps} />);
    await screen.findByText(/Sunset over the bay/);
    expect(imageUris()).toContain(ORIGINAL);
  });
});

describe("profile grid", () => {
  beforeEach(() => {
    mockParams = { username: "ada" };
    http.on("GET", "/profiles/ada", makeProfile());
  });

  it("uses_thumb_variants_for_cells_that_have_them_and_originals_for_old_posts", async () => {
    const old = makePost({ id: "p2", image_url: "https://cdn.test/p2.jpg", image_variants: null });
    http.on("GET", "/profiles/ada/posts", page([makePost({ image_variants: variants }), old]));
    renderUi(<ProfileScreen />);
    await screen.findAllByTestId("remote-image");
    expect(imageUris()).toEqual(expect.arrayContaining([variants.thumb_url, "https://cdn.test/p2.jpg"]));
    expect(imageUris()).not.toContain(ORIGINAL);
    expect(imageUris()).not.toContain(variants.medium_url);
  });

  it("shows_a_retry_affordance_for_a_grid_cell_that_fails", async () => {
    http.on("GET", "/profiles/ada/posts", page([makePost({ image_variants: variants })]));
    renderUi(<ProfileScreen />);
    fireEvent(await screen.findByTestId("remote-image"), "error");
    expect(screen.getByLabelText("Retry loading image")).toBeTruthy();
  });
});

describe("video grid", () => {
  it("renders_thumbnails_through_RemoteImage_with_a_retry_on_failure", async () => {
    renderUi(<VideosScreen />);
    await screen.findByText("Learning Rust");
    const thumb = screen.getAllByLabelText("Thumbnail")[0];
    expect(thumb.props.source.uri).toBe("https://cdn.test/v1.jpg");
    fireEvent(thumb, "error");
    expect(screen.getAllByLabelText("Retry loading image").length).toBeGreaterThan(0);
  });

  it("keeps_the_neutral_placeholder_when_a_video_has_no_thumbnail", async () => {
    http.on("GET", "/videos", page([videoCard({ id: "v9", title: "No thumb", thumbnail_url: null })]));
    http.on("GET", "/reels", page([reelCard({ thumbnail_url: null })]));
    renderUi(<VideosScreen />);
    await screen.findByText("No thumb");
    expect(screen.queryByLabelText("Thumbnail")).toBeNull();
    expect(screen.getAllByTestId("remote-image-placeholder").length).toBeGreaterThan(0);
  });
});
