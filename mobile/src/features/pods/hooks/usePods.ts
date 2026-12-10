import { keepPreviousData, useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { podsApi } from "../api/podsApi";
import type { ChannelKind, CreatePodInput, UpdatePodInput } from "../api/types";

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

export function useMembers(podId: string) {
  const q = useInfiniteQuery({
    queryKey: podKeys.members(podId),
    queryFn: ({ pageParam }) => podsApi.members(podId, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...q, members: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

/** Role change, mute/unmute, kick and ban: all refresh the member list (and bans). */
export function useModeration(podId: string) {
  const qc = useQueryClient();
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: podKeys.members(podId) });
    void qc.invalidateQueries({ queryKey: podKeys.bans(podId) });
    void qc.invalidateQueries({ queryKey: podKeys.pod(podId) });
  };
  const opts = { onSuccess: refresh };
  return {
    setRole: useMutation({ mutationFn: (v: { userId: string; role: "admin" | "member" }) => podsApi.setRole(podId, v.userId, v.role), ...opts }),
    mute: useMutation({ mutationFn: (v: { userId: string; minutes: number }) => podsApi.mute(podId, v.userId, v.minutes), ...opts }),
    unmute: useMutation({ mutationFn: (userId: string) => podsApi.unmute(podId, userId), ...opts }),
    kick: useMutation({ mutationFn: (userId: string) => podsApi.kick(podId, userId), ...opts }),
    ban: useMutation({ mutationFn: (v: { userId: string; reason?: string }) => podsApi.ban(podId, v.userId, v.reason), ...opts }),
    unban: useMutation({ mutationFn: (userId: string) => podsApi.unban(podId, userId), ...opts }),
  };
}

export function useBans(podId: string, enabled: boolean) {
  return useQuery({ queryKey: podKeys.bans(podId), queryFn: () => podsApi.bans(podId), enabled });
}

/** Admin mutations: pod details, invite rotation, channels, deletion. */
export function usePodAdmin(podId: string) {
  const qc = useQueryClient();
  const refreshPod = () => qc.invalidateQueries({ queryKey: podKeys.pod(podId) });
  const refreshChannels = () => qc.invalidateQueries({ queryKey: podKeys.channels(podId) });
  return {
    update: useMutation({ mutationFn: (input: UpdatePodInput) => podsApi.update(podId, input), onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }) }),
    rotateInvite: useMutation({ mutationFn: () => podsApi.rotateInvite(podId), onSuccess: refreshPod }),
    addChannel: useMutation({ mutationFn: (v: { name: string; kind: ChannelKind }) => podsApi.createChannel(podId, v), onSuccess: refreshChannels }),
    renameChannel: useMutation({ mutationFn: (v: { channelId: string; name: string }) => podsApi.renameChannel(v.channelId, v.name), onSuccess: refreshChannels }),
    deleteChannel: useMutation({ mutationFn: (channelId: string) => podsApi.deleteChannel(channelId), onSuccess: refreshChannels }),
    deletePod: useMutation({ mutationFn: () => podsApi.remove(podId), onSuccess: () => qc.invalidateQueries({ queryKey: podKeys.all }) }),
  };
}
