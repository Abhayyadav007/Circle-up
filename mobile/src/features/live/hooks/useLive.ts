import { useQuery } from "@tanstack/react-query";

import { queryKeys } from "@/api/queryClient";

import { liveApi } from "../api/liveApi";

/** Streams live right now (Videos-tab shelf). Refreshes every 15 s. */
export function useLiveNow() {
  const query = useQuery({
    queryKey: queryKeys.liveNow(),
    queryFn: () => liveApi.liveNow(undefined, 10),
    refetchInterval: 15_000,
  });
  return { ...query, streams: query.data?.items ?? [] };
}

/** One stream; re-polled every 5 s while it is live (viewer count, ended state). */
export function useLiveStream(id: string) {
  return useQuery({
    queryKey: queryKeys.liveStream(id),
    queryFn: () => liveApi.get(id),
    refetchInterval: (q) => (q.state.data?.status === "ended" ? false : 5_000),
  });
}
