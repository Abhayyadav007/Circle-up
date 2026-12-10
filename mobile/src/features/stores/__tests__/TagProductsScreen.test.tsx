import { NavigationContext } from "@react-navigation/native";
import { act, fireEvent, screen } from "@testing-library/react-native";

import type { RootStackScreenProps } from "@/navigation/types";
import { makeProduct, makeStore, makeTag } from "@/test/fixtures";
import { http } from "@/test/mockHttp";
import { renderWithProviders } from "@/test/render";

import { TagProductsScreen } from "../screens/TagProductsScreen";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));
const goBack = jest.fn();

const render = (target: "videos" | "posts" = "videos") =>
  renderWithProviders(
    <NavigationContext.Provider value={{ goBack } as never}>
      <TagProductsScreen {...({ route: { key: "k", name: "StudioTagProducts", params: { target, id: "c1", title: "My video" } } } as unknown as RootStackScreenProps<"StudioTagProducts">)} />
    </NavigationContext.Provider>,
  );

const mug = makeProduct({ id: "p1", title: "Blue mug" });
const hat = makeProduct({ id: "p2", title: "Red hat" });

beforeEach(() => {
  http.reset();
  jest.clearAllMocks();
  http.on("GET", "/me/stores", { items: [makeStore()], next_cursor: null });
  http.on("GET", "/stores/s1/products", { items: [mug, hat], next_cursor: null });
  http.on("GET", "/videos/c1/products", { items: [makeTag({ product: mug, timecode_ms: 65_000 })] });
  http.on("GET", "/posts/c1/products", { items: [] });
});
const save = () => act(async () => fireEvent.press(screen.getByLabelText("Save tags")));

describe("<TagProductsScreen />", () => {
  it("shows_current_tags_and_untagged_products_from_my_stores", async () => {
    render();
    expect(await screen.findByLabelText("Remove Blue mug")).toBeTruthy();
    expect(screen.getByDisplayValue("1:05")).toBeTruthy();
    expect(await screen.findByLabelText("Tag Red hat")).toBeTruthy();
    expect(screen.queryByLabelText("Tag Blue mug")).toBeNull();
  });

  it("tagging_and_saving_puts_the_full_ordered_set_with_timecodes", async () => {
    http.on("PUT", "/videos/c1/products", { items: [] });
    render();
    fireEvent.press(await screen.findByLabelText("Tag Red hat"));
    fireEvent.changeText(screen.getByLabelText("Timecode for Red hat"), "0:30");
    await save();
    expect(http.callsTo("PUT", "/videos/c1/products")[0]?.body).toEqual({
      tags: [
        { product_id: "p1", timecode_ms: 65_000 },
        { product_id: "p2", timecode_ms: 30_000 },
      ],
    });
    expect(goBack).toHaveBeenCalled();
  });

  it("removing_the_last_tag_saves_an_empty_set", async () => {
    http.on("PUT", "/videos/c1/products", { items: [] });
    render();
    fireEvent.press(await screen.findByLabelText("Remove Blue mug"));
    await save();
    expect(http.callsTo("PUT", "/videos/c1/products")[0]?.body).toEqual({ tags: [] });
  });

  it("invalid_timecode_blocks_saving", async () => {
    render();
    fireEvent.changeText(await screen.findByLabelText("Timecode for Blue mug"), "1:75");
    await save();
    expect(screen.getByText("Use a timecode like 1:05.")).toBeTruthy();
    expect(http.callsTo("PUT", "/videos/c1/products")).toHaveLength(0);
  });

  it("the_eleventh_product_is_refused_with_a_message", async () => {
    const many = Array.from({ length: 11 }, (_, i) => makeProduct({ id: `m${i}`, title: `Item ${i}` }));
    http.on("GET", "/stores/s1/products", { items: many, next_cursor: null });
    http.on("GET", "/videos/c1/products", { items: [] });
    render();
    for (let i = 0; i < 10; i++) fireEvent.press(await screen.findByLabelText(`Tag Item ${i}`));
    fireEvent.press(await screen.findByLabelText("Tag Item 10"));
    expect(screen.getByText("You can tag up to 10 products.")).toBeTruthy();
    expect(screen.queryByLabelText("Remove Item 10")).toBeNull();
  });

  it("posts_have_no_timecode_field_and_use_the_posts_endpoint", async () => {
    http.on("PUT", "/posts/c1/products", { items: [] });
    render("posts");
    fireEvent.press(await screen.findByLabelText("Tag Blue mug"));
    expect(screen.queryByLabelText("Timecode for Blue mug")).toBeNull();
    await save();
    expect(http.callsTo("PUT", "/posts/c1/products")[0]?.body).toEqual({ tags: [{ product_id: "p1" }] });
  });

  it("server_rejection_is_shown_and_screen_stays", async () => {
    http.fail("PUT", "/videos/c1/products", 400, "timecode_ms is past the end of the video");
    render();
    await screen.findByLabelText("Remove Blue mug");
    await save();
    expect(await screen.findByText("timecode_ms is past the end of the video")).toBeTruthy();
    expect(goBack).not.toHaveBeenCalled();
  });

  it("no_store_products_explains_how_to_get_some", async () => {
    http.on("GET", "/me/stores", { items: [], next_cursor: null });
    http.on("GET", "/videos/c1/products", { items: [] });
    render();
    expect(await screen.findByText("Create a store and add products first.")).toBeTruthy();
  });
});
