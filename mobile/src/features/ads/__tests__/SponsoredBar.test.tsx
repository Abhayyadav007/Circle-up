import { NavigationContext } from "@react-navigation/native";
import { fireEvent, screen, waitFor } from "@testing-library/react-native";

import { makeProduct, makeSponsored } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { SponsoredBar, resetReportedImpressions } from "../components/SponsoredBar";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const navigate = jest.fn();

const ui = (s = makeSponsored()) => (
  <NavigationContext.Provider value={{ navigate } as never}>
    <SponsoredBar sponsored={s} />
  </NavigationContext.Provider>
);

beforeEach(() => {
  resetReportedImpressions();
  http.reset();
  navigate.mockReset();
  http.on("POST", "/ads/serves/sv1/impression", {});
  http.on("POST", "/ads/serves/sv1/click", {});
});

describe("<SponsoredBar />", () => {
  it("labels_the_item_sponsored_with_headline_and_cta", () => {
    renderWithProviders(ui());
    expect(screen.getByText("Sponsored")).toBeTruthy();
    expect(screen.getByText("Our mugs")).toBeTruthy();
    expect(screen.getByLabelText("Shop now")).toBeTruthy();
  });

  it("records_one_impression_even_when_rerendered", async () => {
    const { rerender } = renderWithProviders(ui());
    await waitFor(() => expect(http.callsTo("POST", "/ads/serves/sv1/impression")).toHaveLength(1));
    rerender(ui());
    rerender(ui());
    expect(http.callsTo("POST", "/ads/serves/sv1/impression")).toHaveLength(1);
  });

  it("a_failing_impression_request_is_swallowed", async () => {
    http.fail("POST", "/ads/serves/sv1/impression", 500);
    renderWithProviders(ui());
    await waitFor(() => expect(http.callsTo("POST", "/ads/serves/sv1/impression")).toHaveLength(1));
    expect(screen.getByText("Sponsored")).toBeTruthy();
  });

  it("cta_records_a_click_and_opens_the_store_page", async () => {
    renderWithProviders(ui());
    fireEvent.press(screen.getByLabelText("Shop now"));
    await waitFor(() => expect(http.callsTo("POST", "/ads/serves/sv1/click")).toHaveLength(1));
    expect(navigate).toHaveBeenCalledWith("Store", { storeId: "s1" });
  });

  const slim = { id: "p1", title: "Blue mug", price_minor: 49900, currency: "INR", external_url: "https://shop.example/mug" };

  it("cta_with_a_product_loads_it_and_opens_the_product_sheet", async () => {
    http.on("GET", "/products/p1", makeProduct());
    renderWithProviders(ui(makeSponsored({ product: slim })));
    fireEvent.press(screen.getByLabelText("Shop now"));
    expect(await screen.findByText("Holds coffee")).toBeTruthy();
    expect(navigate).not.toHaveBeenCalled();
  });

  it("if_the_product_cannot_be_loaded_it_falls_back_to_the_store_page", async () => {
    http.fail("GET", "/products/p1", 404);
    renderWithProviders(ui(makeSponsored({ product: slim })));
    fireEvent.press(screen.getByLabelText("Shop now"));
    await waitFor(() => expect(navigate).toHaveBeenCalledWith("Store", { storeId: "s1" }));
  });

  it("shows_the_servers_label", () => {
    renderWithProviders(ui(makeSponsored({ label: "Sponsored" })));
    expect(screen.getByText("Sponsored")).toBeTruthy();
  });

  it("unknown_cta_values_fall_back_to_a_generic_label", () => {
    renderWithProviders(ui(makeSponsored({ cta: "buy_it_now" })));
    expect(screen.getByLabelText("Learn more")).toBeTruthy();
  });

  it("a_failing_click_request_still_opens_the_store", async () => {
    http.fail("POST", "/ads/serves/sv1/click", 500);
    renderWithProviders(ui());
    fireEvent.press(screen.getByLabelText("Shop now"));
    await waitFor(() => expect(navigate).toHaveBeenCalledWith("Store", { storeId: "s1" }));
  });
});
