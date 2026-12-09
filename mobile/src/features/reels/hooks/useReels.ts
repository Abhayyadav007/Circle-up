import { useInfiniteQuery } from "@tanstack/react-query";

import { queryKeys } from "@/api/queryClient";
import { videosApi } from "@/features/videos/api/videosApi";

/** Cursor-paginated reels for the full-screen pager. */
export function useReels() {
  const query = useInfiniteQuery({
    queryKey: [...queryKeys.reels(), "pager"],
    queryFn: ({ pageParam }) => videosApi.reels(pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });

  const seen = new Set<string>();
  const reels = (query.data?.pages.flatMap((p) => p.items) ?? []).filter((r) => {
    if (seen.has(r.id)) return false;
    seen.add(r.id);
    return true;
  });

  return { ...query, reels };
}
