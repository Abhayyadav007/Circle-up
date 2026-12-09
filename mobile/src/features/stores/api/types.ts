/** Mirrors backend/src/features/{stores,product_tags}/dto.rs. Money = `price_minor` + `currency`. */
import type { ImageVariants } from "@/api/types";

export type StoreStatus = "active" | "paused" | "archived";

export type StoreOwner = { id: string; username: string; display_name: string | null };

export type Store = {
  id: string;
  owner: StoreOwner;
  name: string;
  description: string;
  logo_key: string | null;
  logo_url: string | null;
  status: StoreStatus;
  product_count: number;
  is_owner: boolean;
  created_at: string;
};

export type ProductImage = { key: string; image_url: string; image_variants: ImageVariants | null };

export type ProductStore = { id: string; name: string; logo_url: string | null };

export type Product = {
  id: string;
  store: ProductStore;
  title: string;
  description: string;
  price_minor: number;
  currency: string;
  images: ProductImage[];
  external_url: string;
  stock: number | null;
  active: boolean;
  created_at: string;
};

export type CreateStoreInput = { name: string; description?: string; logo_key?: string };
/** Absent = keep; `logo_key: null` clears the logo. */
export type UpdateStoreInput = {
  name?: string;
  description?: string;
  logo_key?: string | null;
  status?: "active" | "paused";
};

export type CreateProductInput = {
  title: string;
  description?: string;
  price_minor: number;
  currency?: string;
  image_keys?: string[];
  external_url: string;
  stock?: number;
  active?: boolean;
};
/** Absent = keep; `stock: null` clears it (untracked). */
export type UpdateProductInput = Partial<Omit<CreateProductInput, "stock">> & { stock?: number | null };

export type ProductTag = { product: Product; timecode_ms: number | null; position: number };
export type TagInput = { product_id: string; timecode_ms?: number | null };
export type TagTarget = "videos" | "posts";
