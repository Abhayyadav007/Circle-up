import { useMutation } from "@tanstack/react-query";
import { useState } from "react";

import { videosApi } from "../api/videosApi";

/**
 * Optimistic like toggle for one video: flips immediately, reconciles with the
 * server response, and rolls back to the last confirmed state on error.
 * Shared by the watch page and the reels pager.
 */
export function useVideoLike(videoId: string, initial: { liked: boolean; count: number }) {
  const [state, setState] = useState({ liked: initial.liked, count: initial.count });
  const [confirmed, setConfirmed] = useState(state);

  const mutation = useMutation({
    mutationFn: (currentlyLiked: boolean) =>
      currentlyLiked ? videosApi.unlike(videoId) : videosApi.like(videoId),
    onSuccess: (res) => {
      const next = { liked: res.liked, count: res.like_count };
      setState(next);
      setConfirmed(next);
    },
    onError: () => setState(confirmed),
  });

  const toggle = () => {
    const wasLiked = state.liked;
    setState((s) => ({ liked: !s.liked, count: s.count + (s.liked ? -1 : 1) }));
    mutation.mutate(wasLiked);
  };

  return { liked: state.liked, count: state.count, toggle };
}
