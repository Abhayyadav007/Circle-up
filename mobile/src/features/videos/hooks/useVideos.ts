import { keepPreviousData, useInfiniteQuery, useQuery } from "@tanstack/react-query";

import { queryKeys } from "@/api/queryClient";

import { videosApi } from "../api/videosApi";

/** Long-video grid, optionally filtered by title. */
export function useVideoGrid(q = "") {
  const query = useInfiniteQuery({
    queryKey: queryKeys.videos(q),
    queryFn: ({ pageParam }) => videosApi.list({ cursor: pageParam, q: q || undefined }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    // Keep the old results (and the search box mounted) while a new search loads.
    placeholderData: keepPreviousData,
  });
  return { ...query, videos: query.data?.pages.flatMap((p) => p.items) ?? [] };
}

/** First page of reels for the Videos-tab shelf. The pager has its own infinite query. */
export function useReelsShelf() {
  const query = useQuery({
    queryKey: [...queryKeys.reels(), "shelf"],
    queryFn: () => videosApi.reels(undefined, 10),
  });
  return { ...query, reels: query.data?.items ?? [] };
}

export function useVideo(id: string) {
  return useQuery({ queryKey: queryKeys.video(id), queryFn: () => videosApi.get(id) });
}

/** Other videos to suggest beneath the current one. */
export function useUpNext(currentId: string) {
  const query = useQuery({
    queryKey: [...queryKeys.videos(""), "upNext"],
    queryFn: () => videosApi.list({ limit: 12 }),
  });
  return { ...query, videos: (query.data?.items ?? []).filter((v) => v.id !== currentId) };
}
