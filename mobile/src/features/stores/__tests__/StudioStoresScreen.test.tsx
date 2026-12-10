import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";

import { makeStore } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { StudioStoresScreen } from "../screens/StudioStoresScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const navigate = jest.fn();
const render = () =>
  renderWithProviders(
    <NavigationContext.Provider value={{ navigate } as never}>
      <StudioStoresScreen />
    </NavigationContext.Provider>,
  );

beforeEach(() => {
  http.reset();
  navigate.mockReset();
});

describe("<StudioStoresScreen />", () => {
  it("lists_my_stores_with_status_and_product_count", async () => {
    http.on("GET", "/me/stores", {
      items: [makeStore(), makeStore({ id: "s2", name: "Paused one", status: "paused", product_count: 0 })],
      next_cursor: null,
    });
    render();
    expect(await screen.findByText("Ada's Shop")).toBeTruthy();
    expect(screen.getByText("active · 2 products")).toBeTruthy();
    expect(screen.getByText("paused · 0 products")).toBeTruthy();
  });

  it("empty_state_invites_creating_a_store", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    render();
    expect(await screen.findByText("You don't have a store yet.")).toBeTruthy();
  });

  it("tapping_a_store_opens_its_manager", async () => {
    http.on("GET", "/me/stores", { items: [makeStore()], next_cursor: null });
    render();
    fireEvent.press(await screen.findByText("Ada's Shop"));
    expect(navigate).toHaveBeenCalledWith("StudioStore", { storeId: "s1" });
  });

  it("blank_name_is_rejected_without_a_request", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    render();
    await screen.findByText("You don't have a store yet.");
    fireEvent.press(screen.getByLabelText("Create store"));
    expect(screen.getByText("Enter a store name.")).toBeTruthy();
    expect(http.callsTo("POST", "/stores")).toHaveLength(0);
  });

  it("creates_a_store_then_opens_it", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    http.on("POST", "/stores", makeStore({ id: "new" }));
    render();
    await screen.findByText("You don't have a store yet.");
    fireEvent.changeText(screen.getByLabelText("Store name"), "  My Shop ");
    fireEvent.changeText(screen.getByLabelText("Store description"), "Stuff");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Create store"));
    });
    expect(http.callsTo("POST", "/stores")[0]?.body).toEqual({ name: "My Shop", description: "Stuff" });
    expect(navigate).toHaveBeenCalledWith("StudioStore", { storeId: "new" });
  });

  it("server_rejection_is_shown", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    http.fail("POST", "/stores", 400, "you can have at most 10 stores");
    render();
    await screen.findByText("You don't have a store yet.");
    fireEvent.changeText(screen.getByLabelText("Store name"), "S");
    await act(async () => {
      fireEvent.press(screen.getByLabelText("Create store"));
    });
    expect(await screen.findByText("you can have at most 10 stores")).toBeTruthy();
  });

  it("list_failure_offers_retry", async () => {
    http.fail("GET", "/me/stores", 500);
    render();
    expect(await screen.findByText("Couldn't load your stores.")).toBeTruthy();
  });
});
