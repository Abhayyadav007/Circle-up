import { apiClient } from "@/api/client";
import type { Page, PresignedUpload } from "@/api/types";

import type {
  CreateProductInput,
  CreateStoreInput,
  Product,
  ProductTag,
  Store,
  TagInput,
  TagTarget,
  UpdateProductInput,
  UpdateStoreInput,
} from "./types";

const PAGE = 20;

export const storesApi = {
  myStores: (cursor?: string) =>
    apiClient.get<Page<Store>>("/me/stores", { params: { cursor, limit: PAGE } }).then((r) => r.data),

  userStores: (username: string, cursor?: string) =>
    apiClient
      .get<Page<Store>>(`/profiles/${username}/stores`, { params: { cursor, limit: PAGE } })
      .then((r) => r.data),

  getStore: (id: string) => apiClient.get<Store>(`/stores/${id}`).then((r) => r.data),
  createStore: (input: CreateStoreInput) => apiClient.post<Store>("/stores", input).then((r) => r.data),
  updateStore: (id: string, input: UpdateStoreInput) =>
    apiClient.patch<Store>(`/stores/${id}`, input).then((r) => r.data),
  /** DELETE archives (the server keeps the row and refunds campaigns). */
  archiveStore: (id: string) => apiClient.delete(`/stores/${id}`).then(() => undefined),

  listProducts: (storeId: string, cursor?: string) =>
    apiClient
      .get<Page<Product>>(`/stores/${storeId}/products`, { params: { cursor, limit: PAGE } })
      .then((r) => r.data),
  getProduct: (id: string) => apiClient.get<Product>(`/products/${id}`).then((r) => r.data),
  createProduct: (storeId: string, input: CreateProductInput) =>
    apiClient.post<Product>(`/stores/${storeId}/products`, input).then((r) => r.data),
  updateProduct: (id: string, input: UpdateProductInput) =>
    apiClient.patch<Product>(`/products/${id}`, input).then((r) => r.data),
  deleteProduct: (id: string) => apiClient.delete(`/products/${id}`).then(() => undefined),

  /** Chips for a video/reel (`videos`) or post (`posts`); bounded to 10, no cursor. */
  getTags: (target: TagTarget, id: string) =>
    apiClient.get<{ items: ProductTag[] }>(`/${target}/${id}/products`).then((r) => r.data.items),
  /** Replaces the whole tag set, in display order; `[]` clears. */
  putTags: (target: TagTarget, id: string, tags: TagInput[]) =>
    apiClient.put<{ items: ProductTag[] }>(`/${target}/${id}/products`, { tags }).then((r) => r.data.items),

  createImageUpload: (contentType: string) =>
    apiClient.post<PresignedUpload>("/stores/uploads", { content_type: contentType }).then((r) => r.data),
};
