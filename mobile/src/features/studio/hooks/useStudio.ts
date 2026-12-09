import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";

import { studioApi } from "../api/studioApi";
import type { AnalyticsRange, ContentFilter, ContentItem, UpdateSettings } from "../api/types";

export const studioKeys = {
  all: ["studio"] as const,
  dashboard: () => ["studio", "dashboard"] as const,
  content: (f: ContentFilter) => ["studio", "content", f.kind ?? "all", f.visibility ?? "all"] as const,
  analytics: (range: AnalyticsRange) => ["studio", "analytics", range] as const,
  comments: () => ["studio", "comments"] as const,
  settings: () => ["studio", "settings"] as const,
};

export function useDashboard() {
  return useQuery({ queryKey: studioKeys.dashboard(), queryFn: studioApi.dashboard });
}

export function useContent(filter: ContentFilter) {
  const query = useInfiniteQuery({
    queryKey: studioKeys.content(filter),
    queryFn: ({ pageParam }) => studioApi.content(filter, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...query, items: query.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useAnalytics(range: AnalyticsRange) {
  return useQuery({
    queryKey: studioKeys.analytics(range),
    queryFn: () => studioApi.analytics(range),
  });
}

export function useStudioComments() {
  const query = useInfiniteQuery({
    queryKey: studioKeys.comments(),
    queryFn: ({ pageParam }) => studioApi.comments(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });
  return { ...query, items: query.data?.pages.flatMap((p) => p.items) ?? [] };
}

export function useStudioSettings() {
  return useQuery({ queryKey: studioKeys.settings(), queryFn: studioApi.settings });
}

export function useUpdateSettings() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (patch: UpdateSettings) => studioApi.updateSettings(patch),
    onSuccess: (data) => qc.setQueryData(studioKeys.settings(), data),
  });
}

/** Removing content or a comment changes every Studio list and aggregate. */
export function useDeleteContent() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (item: Pick<ContentItem, "id" | "kind">) => studioApi.deleteContent(item),
    onSuccess: () => qc.invalidateQueries({ queryKey: studioKeys.all }),
  });
}

export function useDeleteComment() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (id: string) => studioApi.deleteComment(id),
    onSuccess: () => qc.invalidateQueries({ queryKey: studioKeys.all }),
  });
}
