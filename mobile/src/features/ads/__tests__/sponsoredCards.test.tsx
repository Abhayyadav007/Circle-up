import { screen } from "@testing-library/react-native";

import { PostCard } from "@/features/feed/components/PostCard";
import { ReelItem } from "@/features/reels/components/ReelItem";
import { VideoCard } from "@/features/videos/components/VideoCard";
import { makePost, makeReel, makeSponsored, makeVideo } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { resetReportedImpressions } from "../components/SponsoredBar";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

beforeEach(() => {
  resetReportedImpressions();
  http.reset();
  http.on("POST", "/ads/serves/sv1/impression", {});
  http.on("GET", "/videos/r1/products", { items: [] });
});

describe("sponsored items render the Sponsored strip", () => {
  it("video_card", () => {
    renderWithProviders(<VideoCard video={makeVideo({ sponsored: makeSponsored() })} onPress={jest.fn()} />);
    expect(screen.getByText("Sponsored")).toBeTruthy();
  });
  it("organic_video_card_has_no_label", () => {
    renderWithProviders(<VideoCard video={makeVideo()} onPress={jest.fn()} />);
    expect(screen.queryByText("Sponsored")).toBeNull();
  });
  it("post_card", () => {
    renderWithProviders(<PostCard post={makePost({ sponsored: makeSponsored() })} />);
    expect(screen.getByText("Sponsored")).toBeTruthy();
  });
  it("organic_post_card_has_no_label", () => {
    renderWithProviders(<PostCard post={makePost()} />);
    expect(screen.queryByText("Sponsored")).toBeNull();
  });
  it("reel_item", () => {
    renderWithProviders(<ReelItem reel={makeReel({ id: "r1", sponsored: makeSponsored() })} active height={800} onOpenComments={jest.fn()} />);
    expect(screen.getByText("Sponsored")).toBeTruthy();
  });
});
