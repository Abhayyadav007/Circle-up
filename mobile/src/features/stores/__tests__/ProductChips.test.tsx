import { fireEvent, screen, waitFor } from "@testing-library/react-native";
import { NavigationContext } from "@react-navigation/native";
import { Linking } from "react-native";

import { makeProduct, makeTag } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { ProductChips } from "../components/ProductChips";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const mockNavigate = jest.fn();

let openURL: jest.SpyInstance;
beforeEach(() => {
  http.reset();
  jest.clearAllMocks();
  openURL = jest.spyOn(Linking, "openURL").mockResolvedValue(true);
});

const render = () =>
  renderWithProviders(
    <NavigationContext.Provider value={{ navigate: mockNavigate } as never}>
      <ProductChips target="videos" id="v1" />
    </NavigationContext.Provider>,
  );

describe("<ProductChips />", () => {
  it("shows_a_chip_per_tag_with_title_and_price", async () => {
    http.on("GET", "/videos/v1/products", {
      items: [makeTag(), makeTag({ product: makeProduct({ id: "p2", title: "Red mug", price_minor: 0 }), position: 1 })],
    });
    render();
    expect(await screen.findByText("Blue mug · ₹499.00")).toBeTruthy();
    expect(screen.getByText("Red mug · ₹0.00")).toBeTruthy();
  });

  it("renders_nothing_when_there_are_no_tags", async () => {
    http.on("GET", "/videos/v1/products", { items: [] });
    render();
    await waitFor(() => expect(http.callsTo("GET", "/videos/v1/products")).toHaveLength(1));
    expect(screen.queryByLabelText("Tagged products")).toBeNull();
  });

  it("renders_nothing_when_the_tag_request_fails", async () => {
    http.fail("GET", "/videos/v1/products", 500);
    render();
    await waitFor(() => expect(http.callsTo("GET", "/videos/v1/products")).toHaveLength(1));
    expect(screen.queryByLabelText("Tagged products")).toBeNull();
  });

  it("tapping_a_chip_opens_the_product_sheet", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag()] });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    expect(screen.getByText("Holds coffee")).toBeTruthy();
    expect(screen.getByText("Ada's Shop")).toBeTruthy();
    expect(screen.getByText("5 in stock")).toBeTruthy();
  });

  it("visit_shop_opens_the_external_url", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag()] });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    fireEvent.press(screen.getByLabelText("Visit shop"));
    expect(openURL).toHaveBeenCalledWith("https://shop.example/mug");
  });

  it("refuses_to_open_a_non_web_url", async () => {
    http.on("GET", "/videos/v1/products", {
      items: [makeTag({ product: makeProduct({ external_url: "javascript:alert(1)" }) })],
    });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    fireEvent.press(screen.getByLabelText("Visit shop"));
    expect(openURL).not.toHaveBeenCalled();
    expect(await screen.findByText("This link can't be opened.")).toBeTruthy();
  });

  it("out_of_stock_product_disables_visit_shop", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag({ product: makeProduct({ stock: 0 }) })] });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    expect(screen.getByText("Out of stock")).toBeTruthy();
    fireEvent.press(screen.getByLabelText("Visit shop"));
    expect(openURL).not.toHaveBeenCalled();
  });

  it("view_store_closes_the_sheet_and_opens_the_store_page", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag()] });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    fireEvent.press(screen.getByLabelText("View store"));
    expect(mockNavigate).toHaveBeenCalledWith("Store", { storeId: "s1" });
    expect(screen.queryByText("Holds coffee")).toBeNull();
  });

  it("product_without_images_still_renders", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag({ product: makeProduct({ images: [] }) })] });
    render();
    fireEvent.press(await screen.findByText("Blue mug · ₹499.00"));
    expect(screen.getByText("Holds coffee")).toBeTruthy();
  });

  it("shows_the_timecode_for_timed_tags", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag({ timecode_ms: 65_000 })] });
    render();
    expect(await screen.findByText("1:05")).toBeTruthy();
  });
});
