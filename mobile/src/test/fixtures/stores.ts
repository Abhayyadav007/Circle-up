import type { Product, ProductTag, Store } from "@/features/stores/api/types";

export function makeStore(overrides: Partial<Store> = {}): Store {
  return {
    id: "s1",
    owner: { id: "u1", username: "ada", display_name: "Ada L" },
    name: "Ada's Shop",
    description: "Handmade things",
    logo_key: null,
    logo_url: null,
    status: "active",
    product_count: 2,
    is_owner: true,
    created_at: "2026-12-10T08:00:00Z",
    ...overrides,
  };
}

export function makeProduct(overrides: Partial<Product> = {}): Product {
  return {
    id: "p1",
    store: { id: "s1", name: "Ada's Shop", logo_url: null },
    title: "Blue mug",
    description: "Holds coffee",
    price_minor: 49900,
    currency: "INR",
    images: [
      {
        key: "stores/u1/a.jpg",
        image_url: "https://cdn.test/a.jpg",
        image_variants: { thumb_url: "https://cdn.test/a_t.jpg", medium_url: "https://cdn.test/a_m.jpg" },
      },
    ],
    external_url: "https://shop.example/mug",
    stock: 5,
    active: true,
    created_at: "2026-12-10T08:00:00Z",
    ...overrides,
  };
}

export const makeTag = (overrides: Partial<ProductTag> = {}): ProductTag => ({
  product: makeProduct(),
  timecode_ms: null,
  position: 0,
  ...overrides,
});
