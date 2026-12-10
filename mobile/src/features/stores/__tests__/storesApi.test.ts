import { http } from "@/test/mockHttp";
import { makeProduct, makeStore, makeTag } from "@/test/fixtures";

import { storesApi } from "../api/storesApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("storesApi", () => {
  it("lists_my_stores_with_cursor", async () => {
    http.on("GET", "/me/stores", { items: [makeStore()], next_cursor: "c2" });
    const page = await storesApi.myStores("c1");
    expect(page.items[0]?.name).toBe("Ada's Shop");
    expect(http.callsTo("GET", "/me/stores")[0]?.params).toEqual({ cursor: "c1", limit: 20 });
  });

  it("creates_and_patches_and_archives_a_store", async () => {
    http.on("POST", "/stores", makeStore());
    http.on("PATCH", "/stores/s1", makeStore({ status: "paused" }));
    http.on("DELETE", "/stores/s1", null);
    await storesApi.createStore({ name: "Ada's Shop" });
    await storesApi.updateStore("s1", { status: "paused", logo_key: null });
    await storesApi.archiveStore("s1");
    expect(http.callsTo("POST", "/stores")[0]?.body).toEqual({ name: "Ada's Shop" });
    expect(http.callsTo("PATCH", "/stores/s1")[0]?.body).toEqual({ status: "paused", logo_key: null });
    expect(http.callsTo("DELETE", "/stores/s1")).toHaveLength(1);
  });

  it("product_crud_uses_store_and_product_paths", async () => {
    http.on("GET", "/stores/s1/products", { items: [makeProduct()], next_cursor: null });
    http.on("POST", "/stores/s1/products", makeProduct());
    http.on("PATCH", "/products/p1", makeProduct({ stock: null }));
    http.on("DELETE", "/products/p1", null);
    await storesApi.listProducts("s1");
    await storesApi.createProduct("s1", { title: "Mug", price_minor: 100, external_url: "https://x.test" });
    await storesApi.updateProduct("p1", { stock: null });
    await storesApi.deleteProduct("p1");
    expect(http.callsTo("PATCH", "/products/p1")[0]?.body).toEqual({ stock: null });
    expect(http.callsTo("DELETE", "/products/p1")).toHaveLength(1);
  });

  it("reads_and_replaces_tags_for_videos_and_posts", async () => {
    http.on("GET", "/videos/v1/products", { items: [makeTag({ timecode_ms: 5000 })] });
    http.on("PUT", "/videos/v1/products", { items: [] });
    http.on("PUT", "/posts/po1/products", { items: [] });
    const tags = await storesApi.getTags("videos", "v1");
    expect(tags[0]?.timecode_ms).toBe(5000);
    await storesApi.putTags("videos", "v1", [{ product_id: "p1", timecode_ms: 1000 }]);
    await storesApi.putTags("posts", "po1", []);
    expect(http.callsTo("PUT", "/videos/v1/products")[0]?.body).toEqual({
      tags: [{ product_id: "p1", timecode_ms: 1000 }],
    });
    expect(http.callsTo("PUT", "/posts/po1/products")[0]?.body).toEqual({ tags: [] });
  });

  it("requests_a_presigned_image_upload_for_stores", async () => {
    http.on("POST", "/stores/uploads", { url: "u", method: "PUT", headers: [], key: "stores/u1/a.jpg", expires_in: 60 });
    const p = await storesApi.createImageUpload("image/jpeg");
    expect(p.key).toBe("stores/u1/a.jpg");
    expect(http.callsTo("POST", "/stores/uploads")[0]?.body).toEqual({ content_type: "image/jpeg" });
  });
});
