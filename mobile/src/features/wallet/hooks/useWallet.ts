import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import type { ContentType } from "../api/types";
import { walletApi } from "../api/walletApi";

export const walletKeys = {
  wallet: () => ["wallet", "summary"] as const,
  transactions: () => ["wallet", "transactions"] as const,
  links: () => ["wallet", "links"] as const,
  superlike: (t: ContentType, id: string) => ["wallet", "superlike", t, id] as const,
  earnings: () => ["wallet", "earnings"] as const,
};

function paged<T>(key: readonly unknown[], fn: (cursor?: string) => Promise<{ items: T[]; next_cursor: string | null }>) {
  return {
    queryKey: key,
    queryFn: ({ pageParam }: { pageParam: string | undefined }) => fn(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last: { next_cursor: string | null }) => last.next_cursor ?? undefined,
  };
}

export function useWallet() {
  return useQuery({ queryKey: walletKeys.wallet(), queryFn: walletApi.wallet });
}

export function useTransactions() {
  const q = useInfiniteQuery(paged(walletKeys.transactions(), walletApi.transactions));
  return { ...q, items: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useLinks() {
  return useQuery({ queryKey: walletKeys.links(), queryFn: walletApi.links });
}

export function useSuperlikeSummary(type: ContentType, id: string) {
  return useQuery({
    queryKey: walletKeys.superlike(type, id),
    queryFn: () => walletApi.superlikeSummary(type, id),
    retry: false,
  });
}

export function useEarnings() {
  return useQuery({ queryKey: [...walletKeys.earnings(), "summary"], queryFn: walletApi.earnings });
}

export function useEarningsContent() {
  const q = useInfiniteQuery(paged([...walletKeys.earnings(), "content"], walletApi.earningsContent));
  return { ...q, items: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useEarningsHistory() {
  const q = useInfiniteQuery(paged([...walletKeys.earnings(), "history"], walletApi.earningsHistory));
  return { ...q, items: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function usePayouts() {
  const q = useInfiniteQuery(paged([...walletKeys.earnings(), "payouts"], walletApi.payouts));
  return { ...q, items: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

/** Anything that moves money invalidates every wallet/earnings view. */
export function useInvalidateWallet() {
  const qc = useQueryClient();
  return () => qc.invalidateQueries({ queryKey: ["wallet"] });
}

export function useUnlink() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => walletApi.unlink(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: walletKeys.links() }),
  });
}
