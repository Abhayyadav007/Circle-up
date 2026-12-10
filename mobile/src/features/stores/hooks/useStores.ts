import { useInfiniteQuery, useMutation, useQueries, useQuery, useQueryClient } from "@tanstack/react-query";

import { storesApi } from "../api/storesApi";
import type {
  CreateProductInput,
  CreateStoreInput,
  TagInput,
  TagTarget,
  UpdateProductInput,
  UpdateStoreInput,
} from "../api/types";

export const storeKeys = {
  all: ["stores"] as const,
  mine: () => ["stores", "mine"] as const,
  store: (id: string) => ["stores", "store", id] as const,
  products: (storeId: string) => ["stores", "products", storeId] as const,
  tags: (target: TagTarget, id: string) => ["stores", "tags", target, id] as const,
};

/** Product chips for a piece of content. A failed fetch yields no chips, never an error UI. */
export function useTags(target: TagTarget, id: string) {
  const q = useQuery({
    queryKey: storeKeys.tags(target, id),
    queryFn: () => storesApi.getTags(target, id),
    retry: false,
  });
  return { ...q, tags: q.data ?? [] };
}

export function useMyStores() {
  const q = useInfiniteQuery({
    queryKey: storeKeys.mine(),
    queryFn: ({ pageParam }) => storesApi.myStores(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...q, stores: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useStore(id: string) {
  return useQuery({ queryKey: storeKeys.store(id), queryFn: () => storesApi.getStore(id) });
}

export function useStoreProducts(storeId: string) {
  const q = useInfiniteQuery({
    queryKey: storeKeys.products(storeId),
    queryFn: ({ pageParam }) => storesApi.listProducts(storeId, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...q, products: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useStoreMutations() {
  const qc = useQueryClient();
  const refresh = () => qc.invalidateQueries({ queryKey: storeKeys.all });
  return {
    create: useMutation({ mutationFn: (i: CreateStoreInput) => storesApi.createStore(i), onSuccess: refresh }),
    update: useMutation({
      mutationFn: (v: { id: string; input: UpdateStoreInput }) => storesApi.updateStore(v.id, v.input),
      onSuccess: refresh,
    }),
    archive: useMutation({ mutationFn: (id: string) => storesApi.archiveStore(id), onSuccess: refresh }),
    createProduct: useMutation({
      mutationFn: (v: { storeId: string; input: CreateProductInput }) => storesApi.createProduct(v.storeId, v.input),
      onSuccess: refresh,
    }),
    updateProduct: useMutation({
      mutationFn: (v: { id: string; input: UpdateProductInput }) => storesApi.updateProduct(v.id, v.input),
      onSuccess: refresh,
    }),
    deleteProduct: useMutation({ mutationFn: (id: string) => storesApi.deleteProduct(id), onSuccess: refresh }),
  };
}

export function usePutTags(target: TagTarget, id: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (tags: TagInput[]) => storesApi.putTags(target, id, tags),
    onSuccess: (items) => qc.setQueryData(storeKeys.tags(target, id), items),
  });
}

/** Products from all of my stores (first page of each; stores are capped at 10 per user). */
export function useMyProducts() {
  const stores = useMyStores();
  const queries = useQueries({
    queries: stores.stores.map((s) => ({
      queryKey: storeKeys.products(s.id),
      queryFn: () => storesApi.listProducts(s.id),
    })),
  });
  return {
    isLoading: stores.isLoading || queries.some((q) => q.isLoading),
    hasStores: stores.stores.length > 0,
    products: queries.flatMap((q) => q.data?.items ?? []),
  };
}
