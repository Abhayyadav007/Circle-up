import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { podsApi } from "../api/podsApi";
import type { CreatePodInput } from "../api/types";

export const podKeys = {
  all: ["pods"] as const,
  mine: () => ["pods", "mine"] as const,
  discover: (q: string) => ["pods", "discover", q] as const,
  pod: (id: string) => ["pods", "pod", id] as const,
  channels: (id: string) => ["pods", "channels", id] as const,
  members: (id: string) => ["pods", "members", id] as const,
  bans: (id: string) => ["pods", "bans", id] as const,
};

export function useMyPods() {
  const q = useInfiniteQuery({
    queryKey: podKeys.mine(),
    queryFn: ({ pageParam }) => podsApi.mine(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...q, pods: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useDiscoverPods(search: string, enabled = true) {
  const q = useInfiniteQuery({
    queryKey: podKeys.discover(search),
    queryFn: ({ pageParam }) => podsApi.discover({ q: search || undefined, cursor: pageParam }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    placeholderData: keepPreviousData,
    enabled,
  });
  return { ...q, pods: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function usePod(id: string) {
  return useQuery({ queryKey: podKeys.pod(id), queryFn: () => podsApi.get(id) });
}

export function useChannels(podId: string) {
  return useQuery({ queryKey: podKeys.channels(podId), queryFn: () => podsApi.channels(podId) });
}

/** Join a public pod by id, then refresh the lists. */
export function useJoinPod() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (podId: string) => podsApi.join(podId),
    onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }),
  });
}

export function useJoinByCode() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (code: string) => podsApi.joinByCode(code),
    onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }),
  });
}

export function useCreatePod() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (input: CreatePodInput) => podsApi.create(input),
    onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }),
  });
}

export function useLeavePod(podId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: () => podsApi.leave(podId),
    onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }),
  });
}
