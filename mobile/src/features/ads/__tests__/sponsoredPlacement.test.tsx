import { QueryClientProvider } from "@tanstack/react-query";
import { render, screen, waitFor } from "@testing-library/react-native";

import { ReelItem } from "@/features/reels/components/ReelItem";
import { ReelsShelf } from "@/features/videos/components/ReelsShelf";
import { makeReel, makeSponsored } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders, testClient } from "@/test/render";

import { resetReportedImpressions } from "../components/SponsoredBar";
import { itemKey } from "../lib/itemKey";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("expo-av", () => require("@/test/expoAvMock"));

const reel = makeReel({ id: "r1", sponsored: makeSponsored() });
const impressions = () => http.callsTo("POST", "/ads/serves/sv1/impression");

beforeEach(() => {
  resetReportedImpressions();
  http.reset();
  http.on("POST", "/ads/serves/sv1/impression", {});
  http.on("GET", "/videos/r1/products", { items: [] });
});

describe("sponsored placement", () => {
  it("offscreen_reel_records_no_impression_until_it_is_active", async () => {
    const ui = (active: boolean) => <ReelItem reel={reel} active={active} height={800} onOpenComments={jest.fn()} />;
    const client = testClient();
    const { rerender } = render(ui(false), {
      wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider>,
    });
    expect(screen.getByText("Sponsored", { includeHiddenElements: true })).toBeTruthy();
    expect(impressions()).toHaveLength(0);
    rerender(ui(true));
    await waitFor(() => expect(impressions()).toHaveLength(1));
  });

  it("reels_shelf_labels_a_sponsored_tile", () => {
    renderWithProviders(<ReelsShelf reels={[reel, makeReel({ id: "r2" })]} onOpenReel={jest.fn()} />);
    expect(screen.getAllByText("Sponsored")).toHaveLength(1);
  });

  it("an_ad_and_the_same_organic_item_get_different_list_keys", () => {
    expect(itemKey(reel)).not.toBe(itemKey(makeReel({ id: "r1" })));
    expect(itemKey(makeReel({ id: "r1" }))).toBe("r1");
  });
});
