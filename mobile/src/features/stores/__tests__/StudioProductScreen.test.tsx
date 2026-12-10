import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";
import * as ImagePicker from "expo-image-picker";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeProduct } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { uploadStoreImage } from "../api/imageUpload";
import { StudioProductScreen } from "../screens/StudioProductScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
jest.mock("../api/imageUpload", () => ({ uploadStoreImage: jest.fn() }));
jest.mock("expo-image-picker", () => ({ launchImageLibraryAsync: jest.fn(), MediaTypeOptions: { Images: "Images" } }));

const goBack = jest.fn();
const upload = uploadStoreImage as jest.Mock;
const pick = ImagePicker.launchImageLibraryAsync as jest.Mock;

const render = (params: { storeId: string; productId?: string } = { storeId: "s1" }) =>
  renderWithProviders(
    <NavigationContext.Provider value={{ goBack } as never}>
      <StudioProductScreen {...({ route: { key: "k", name: "StudioProduct", params } } as unknown as RootStackScreenProps<"StudioProduct">)} />
    </NavigationContext.Provider>,
  );

const fill = (label: string, v: string) => fireEvent.changeText(screen.getByLabelText(label), v);
const save = () => act(async () => fireEvent.press(screen.getByLabelText("Save product")));

beforeEach(() => {
  http.reset();
  jest.clearAllMocks();
});

describe("<StudioProductScreen /> create", () => {
  it("invalid_form_shows_field_errors_and_sends_nothing", async () => {
    render();
    await save();
    expect(screen.getByText("Enter a title.")).toBeTruthy();
    expect(screen.getByText("Enter a price like 499 or 12.50.")).toBeTruthy();
    expect(screen.getByText(/Enter a full web address/)).toBeTruthy();
    expect(http.callsTo("POST", "/stores/s1/products")).toHaveLength(0);
  });

  it("creates_a_product_with_minor_unit_price_and_goes_back", async () => {
    http.on("POST", "/stores/s1/products", makeProduct());
    render();
    fill("Title", " Blue mug ");
    fill("Price", "499.5");
    fill("Product URL", "https://shop.example/mug");
    fill("Stock", "7");
    await save();
    expect(http.callsTo("POST", "/stores/s1/products")[0]?.body).toEqual({
      title: "Blue mug",
      description: "",
      price_minor: 49950,
      currency: "INR",
      external_url: "https://shop.example/mug",
      stock: 7,
      image_keys: [],
      active: true,
    });
    expect(goBack).toHaveBeenCalled();
  });

  it("uploads_picked_images_and_sends_their_keys", async () => {
    pick.mockResolvedValue({ canceled: false, assets: [{ uri: "file:///a.jpg", mimeType: "image/jpeg" }] });
    upload.mockResolvedValue("stores/u1/a.jpg");
    http.on("POST", "/stores/s1/products", makeProduct());
    render();
    await act(async () => fireEvent.press(screen.getByLabelText("Add image")));
    expect(upload).toHaveBeenCalledWith("file:///a.jpg", "image/jpeg");
    fill("Title", "Mug");
    fill("Price", "1");
    fill("Product URL", "https://x.test");
    await save();
    expect((http.callsTo("POST", "/stores/s1/products")[0]?.body as { image_keys: string[] }).image_keys).toEqual(["stores/u1/a.jpg"]);
  });

  it("failed_image_upload_shows_an_error_and_adds_nothing", async () => {
    pick.mockResolvedValue({ canceled: false, assets: [{ uri: "file:///a.jpg", mimeType: "image/jpeg" }] });
    upload.mockRejectedValue(new Error("Upload failed (500)"));
    render();
    await act(async () => fireEvent.press(screen.getByLabelText("Add image")));
    expect(await screen.findByText(/Couldn't upload the image/)).toBeTruthy();
    expect(screen.queryByLabelText("Remove image 1")).toBeNull();
  });

  it("server_error_is_shown_and_the_screen_stays_open", async () => {
    http.fail("POST", "/stores/s1/products", 400, "price_minor must not be negative");
    render();
    fill("Title", "Mug");
    fill("Price", "1");
    fill("Product URL", "https://x.test");
    await save();
    expect(await screen.findByText("price_minor must not be negative")).toBeTruthy();
    expect(goBack).not.toHaveBeenCalled();
  });
});

describe("<StudioProductScreen /> edit", () => {
  it("prefills_and_patches_only_through_the_product_endpoint", async () => {
    http.on("GET", "/products/p1", makeProduct());
    http.on("PATCH", "/products/p1", makeProduct({ title: "New" }));
    render({ storeId: "s1", productId: "p1" });
    expect(await screen.findByDisplayValue("Blue mug")).toBeTruthy();
    expect(screen.getByDisplayValue("499.00")).toBeTruthy();
    fill("Title", "New");
    fill("Stock", "");
    await save();
    const body = http.callsTo("PATCH", "/products/p1")[0]?.body as Record<string, unknown>;
    expect(body.title).toBe("New");
    expect(body.stock).toBeNull();
    expect(body.image_keys).toEqual(["stores/u1/a.jpg"]);
    expect(goBack).toHaveBeenCalled();
  });
});
