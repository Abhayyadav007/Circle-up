import { useInfiniteQuery, useMutation, useQueryClient } from "@tanstack/react-query";

import { queryKeys } from "@/api/queryClient";

import { commentApi } from "@/features/comments/api/commentApi";

import { videosApi } from "../api/videosApi";

/** Top-level comments of a video, plus add/reply mutations. */
export function useVideoComments(videoId: string) {
  const qc = useQueryClient();

  const list = useInfiniteQuery({
    queryKey: queryKeys.videoComments(videoId),
    queryFn: ({ pageParam }) => videosApi.comments(videoId, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
  });

  const refreshTopLevel = () => qc.invalidateQueries({ queryKey: queryKeys.videoComments(videoId) });

  const add = useMutation({
    mutationFn: (body: string) => videosApi.addComment(videoId, body),
    onSuccess: refreshTopLevel,
  });

  const reply = useMutation({
    mutationFn: ({ commentId, body }: { commentId: string; body: string }) =>
      videosApi.reply(commentId, body),
    onSuccess: (_data, { commentId }) => {
      qc.invalidateQueries({ queryKey: queryKeys.commentReplies(commentId) });
      return refreshTopLevel();
    },
  });

  const remove = useMutation({
    mutationFn: (commentId: string) => commentApi.remove(commentId),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["videos", "replies"] });
      return refreshTopLevel();
    },
  });

  return { ...list, comments: list.data?.pages.flatMap((p) => p.items) ?? [], add, reply, remove };
}

/** Replies of one comment; only fetched once expanded. */
export function useCommentReplies(commentId: string, enabled: boolean) {
  const list = useInfiniteQuery({
    queryKey: queryKeys.commentReplies(commentId),
    queryFn: ({ pageParam }) => videosApi.replies(commentId, pageParam),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.next_cursor ?? undefined,
    enabled,
  });
  return { ...list, replies: list.data?.pages.flatMap((p) => p.items) ?? [] };
}
