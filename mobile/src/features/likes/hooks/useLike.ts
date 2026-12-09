import { useMutation } from "@tanstack/react-query";
import { useState } from "react";

import { likeApi } from "../api/likeApi";

/**
 * Optimistic like toggle for a single post. The caller passes the current state;
 * this hook flips it immediately and reconciles with the server response.
 */
export function useLike(postId: string, initial: { liked: boolean; count: number }) {
  const [liked, setLiked] = useState(initial.liked);
  const [count, setCount] = useState(initial.count);

  // The target state is passed in: reading `liked` inside mutationFn would see the
  // value after onMutate's optimistic flip and send the opposite request.
  const mutation = useMutation({
    mutationFn: (nextLiked: boolean) => (nextLiked ? likeApi.like(postId) : likeApi.unlike(postId)),
    onMutate: (nextLiked: boolean) => {
      setLiked(nextLiked);
      setCount((c) => c + (nextLiked ? 1 : -1));
    },
    onSuccess: (res) => {
      setLiked(res.liked);
      setCount(res.like_count);
    },
    onError: () => {
      setLiked(initial.liked);
      setCount(initial.count);
    },
  });

  return { liked, count, toggle: () => mutation.mutate(!liked) };
}
