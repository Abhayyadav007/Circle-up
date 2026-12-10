import { fireEvent, screen } from "@testing-library/react-native";
import { Linking } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeProduct, makeStore } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { StoreScreen } from "../screens/StoreScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const props = { route: { key: "s", name: "Store", params: { storeId: "s1" } } } as unknown as RootStackScreenProps<"Store">;
const render = () => renderWithProviders(<StoreScreen {...props} />);

beforeEach(() => {
  http.reset();
  jest.spyOn(Linking, "openURL").mockResolvedValue(true);
});

describe("<StoreScreen />", () => {
  it("shows_store_details_and_its_products", async () => {
    http.on("GET", "/stores/s1", makeStore({ name: "Ünï Shop 🛍", description: "Handmade" }));
    http.on("GET", "/stores/s1/products", {
      items: [makeProduct(), makeProduct({ id: "p2", title: "Red mug", price_minor: 120050 })],
      next_cursor: null,
    });
    render();
    expect(await screen.findByText("Ünï Shop 🛍")).toBeTruthy();
    expect(screen.getByText("Handmade")).toBeTruthy();
    expect(await screen.findByText("Blue mug")).toBeTruthy();
    expect(screen.getByText("₹1,200.50")).toBeTruthy();
  });

  it("empty_store_says_no_products_yet", async () => {
    http.on("GET", "/stores/s1", makeStore({ product_count: 0 }));
    http.on("GET", "/stores/s1/products", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("No products yet")).toBeTruthy();
  });

  it("tapping_a_product_opens_its_sheet_and_visit_shop_opens_the_url", async () => {
    http.on("GET", "/stores/s1", makeStore());
    http.on("GET", "/stores/s1/products", { items: [makeProduct()], next_cursor: null });
    render();
    fireEvent.press(await screen.findByText("Blue mug"));
    fireEvent.press(screen.getByLabelText("Visit shop"));
    expect(Linking.openURL).toHaveBeenCalledWith("https://shop.example/mug");
  });

  it("missing_store_shows_not_found", async () => {
    http.fail("GET", "/stores/s1", 404, "not found");
    http.on("GET", "/stores/s1/products", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("Store not found")).toBeTruthy();
  });

  it("other_failures_offer_retry", async () => {
    http.fail("GET", "/stores/s1", 500);
    http.on("GET", "/stores/s1/products", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("Couldn't load this store.")).toBeTruthy();
    http.on("GET", "/stores/s1", makeStore());
    fireEvent.press(screen.getByText("Retry"));
    expect(await screen.findByText("Ada's Shop")).toBeTruthy();
  });
});
