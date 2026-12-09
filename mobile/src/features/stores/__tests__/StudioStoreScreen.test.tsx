import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";
import { Alert } from "react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeProduct, makeStore } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { StudioStoreScreen } from "../screens/StudioStoreScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

const navigate = jest.fn();
const goBack = jest.fn();
const props = { route: { key: "k", name: "StudioStore", params: { storeId: "s1" } } } as unknown as RootStackScreenProps<"StudioStore">;
const render = () =>
  renderWithProviders(
    <NavigationContext.Provider value={{ navigate, goBack } as never}>
      <StudioStoreScreen {...props} />
    </NavigationContext.Provider>,
  );

/** Press the button with `text` in the most recent Alert.alert. */
const confirm = (text: string) => {
  const buttons = (Alert.alert as jest.Mock).mock.calls.at(-1)?.[2] as { text: string; onPress?: () => void }[];
  buttons.find((b) => b.text === text)?.onPress?.();
};

beforeEach(() => {
  http.reset();
  jest.clearAllMocks();
  jest.spyOn(Alert, "alert").mockImplementation(() => undefined);
  http.on("GET", "/stores/s1", makeStore());
  http.on("GET", "/stores/s1/products", {
    items: [makeProduct(), makeProduct({ id: "p2", title: "Hidden mug", active: false })],
    next_cursor: null,
  });
});

describe("<StudioStoreScreen />", () => {
  it("shows_store_and_all_products_including_hidden", async () => {
    render();
    expect(await screen.findByText("Ada's Shop")).toBeTruthy();
    expect(await screen.findByText("Blue mug")).toBeTruthy();
    expect(screen.getByText("Hidden mug")).toBeTruthy();
    expect(screen.getByText("Hidden")).toBeTruthy();
  });

  it("add_product_and_edit_product_navigate_to_the_editor", async () => {
    render();
    fireEvent.press(await screen.findByLabelText("Add product"));
    expect(navigate).toHaveBeenCalledWith("StudioProduct", { storeId: "s1" });
    fireEvent.press(await screen.findByText("Blue mug"));
    expect(navigate).toHaveBeenCalledWith("StudioProduct", { storeId: "s1", productId: "p1" });
  });

  it("pause_store_sends_status_paused", async () => {
    http.on("PATCH", "/stores/s1", makeStore({ status: "paused" }));
    render();
    await act(async () => {
      fireEvent.press(await screen.findByLabelText("Pause store"));
    });
    expect(http.callsTo("PATCH", "/stores/s1")[0]?.body).toEqual({ status: "paused" });
  });

  it("paused_store_offers_resume", async () => {
    http.on("GET", "/stores/s1", makeStore({ status: "paused" }));
    http.on("PATCH", "/stores/s1", makeStore());
    render();
    await act(async () => {
      fireEvent.press(await screen.findByLabelText("Resume store"));
    });
    expect(http.callsTo("PATCH", "/stores/s1")[0]?.body).toEqual({ status: "active" });
  });

  it("archive_asks_for_confirmation_then_deletes_and_goes_back", async () => {
    http.on("DELETE", "/stores/s1", null);
    render();
    fireEvent.press(await screen.findByLabelText("Archive store"));
    expect(http.callsTo("DELETE", "/stores/s1")).toHaveLength(0);
    await act(async () => confirm("Archive"));
    expect(http.callsTo("DELETE", "/stores/s1")).toHaveLength(1);
    expect(goBack).toHaveBeenCalled();
  });

  it("delete_product_confirms_first", async () => {
    http.on("DELETE", "/products/p1", null);
    render();
    fireEvent.press(await screen.findByLabelText("Delete Blue mug"));
    expect(http.callsTo("DELETE", "/products/p1")).toHaveLength(0);
    await act(async () => confirm("Delete"));
    expect(http.callsTo("DELETE", "/products/p1")).toHaveLength(1);
  });

  it("someone_elses_store_shows_not_found", async () => {
    http.fail("GET", "/stores/s1", 404, "not found");
    render();
    expect(await screen.findByText("Store not found")).toBeTruthy();
  });
});
