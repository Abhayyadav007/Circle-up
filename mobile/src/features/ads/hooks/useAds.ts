import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { adsApi } from "../api/adsApi";
import type { CreateCampaignInput, StatsRange, UpdateCampaignInput } from "../api/types";

export const adsKeys = {
  all: ["ads"] as const,
  credits: () => ["ads", "credits"] as const,
  campaigns: () => ["ads", "campaigns"] as const,
  stats: (id: string, range: StatsRange) => ["ads", "stats", id, range] as const,
};

export function useCredits() {
  return useQuery({ queryKey: adsKeys.credits(), queryFn: adsApi.credits });
}

export function useCampaigns() {
  const q = useInfiniteQuery({
    queryKey: adsKeys.campaigns(),
    queryFn: ({ pageParam }) => adsApi.campaigns(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...q, campaigns: q.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useCampaign(id: string) {
  return useQuery({ queryKey: ["ads", "campaign", id], queryFn: () => adsApi.campaign(id) });
}

export function useCampaignStats(id: string, range: StatsRange) {
  return useQuery({ queryKey: adsKeys.stats(id, range), queryFn: () => adsApi.stats(id, range) });
}

export function useAdsMutations() {
  const qc = useQueryClient();
  // Budget moves credits (escrow/refund), so campaigns and credits refresh together.
  const refresh = () => qc.invalidateQueries({ queryKey: adsKeys.all });
  return {
    grant: useMutation({ mutationFn: (amount: number) => adsApi.grant(amount), onSuccess: refresh }),
    create: useMutation({ mutationFn: (i: CreateCampaignInput) => adsApi.createCampaign(i), onSuccess: refresh }),
    update: useMutation({
      mutationFn: (v: { id: string; input: UpdateCampaignInput }) => adsApi.updateCampaign(v.id, v.input),
      onSuccess: refresh,
    }),
    archive: useMutation({ mutationFn: (id: string) => adsApi.archiveCampaign(id), onSuccess: refresh }),
  };
}
