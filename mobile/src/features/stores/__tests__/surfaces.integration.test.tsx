import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { render, screen } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { PostDetailScreen } from "@/features/post/screens/PostDetailScreen";
import { ReelsScreen } from "@/features/reels/screens/ReelsScreen";
import { WatchScreen } from "@/features/videos/screens/WatchScreen";
import { makePost, makeProduct, makeReel, makeTag, makeVideo } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

function wrap(ui: React.ReactElement) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);
}
const props = <T extends keyof import("@/navigation/types").RootStackParamList>(name: T, params: object) =>
  ({ route: { key: "k", name, params }, navigation: { push: jest.fn(), navigate: jest.fn(), goBack: jest.fn() } }) as unknown as RootStackScreenProps<T>;

const chip = { items: [makeTag({ product: makeProduct({ title: "Blue mug" }) })] };

beforeEach(() => {
  http.reset();
  http.on("GET", "/profiles/ada", { id: "u1", username: "ada", is_following: false, is_me: false, counts: { followers: 1 } });
});

describe("product chips on viewer surfaces (HTTP mocked)", () => {
  it("watch_page_shows_tagged_products", async () => {
    http.on("GET", "/videos/v1", makeVideo());
    http.on("GET", "/videos/v1/comments", { items: [], next_cursor: null });
    http.on("GET", "/videos", { items: [], next_cursor: null });
    http.on("GET", "/videos/v1/products", chip);
    wrap(<WatchScreen {...props("Watch", { videoId: "v1" })} />);
    expect(await screen.findByText("Blue mug · ₹499.00")).toBeTruthy();
  });

  it("watch_page_without_tags_has_no_chip_row", async () => {
    http.on("GET", "/videos/v1", makeVideo());
    http.on("GET", "/videos/v1/comments", { items: [], next_cursor: null });
    http.on("GET", "/videos", { items: [], next_cursor: null });
    http.on("GET", "/videos/v1/products", { items: [] });
    wrap(<WatchScreen {...props("Watch", { videoId: "v1" })} />);
    await screen.findByText("Learning Rust");
    expect(screen.queryByLabelText("Tagged products")).toBeNull();
  });

  it("active_reel_shows_tagged_products", async () => {
    http.on("GET", "/reels", { items: [makeReel({ id: "r1" })], next_cursor: null });
    http.on("GET", "/videos/r1/products", chip);
    wrap(<ReelsScreen {...props("Reels", {})} />);
    expect(await screen.findByText("Blue mug · ₹499.00")).toBeTruthy();
  });

  it("post_detail_shows_tagged_products_via_the_posts_endpoint", async () => {
    http.on("GET", "/posts/p1", makePost());
    http.on("GET", "/posts/p1/comments", { items: [], next_cursor: null });
    http.on("GET", "/posts/p1/products", chip);
    wrap(<PostDetailScreen {...props("PostDetail", { postId: "p1" })} />);
    expect(await screen.findByText("Blue mug · ₹499.00")).toBeTruthy();
  });
});
