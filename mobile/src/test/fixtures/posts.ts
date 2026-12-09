import type { Page, PostView } from "@/api/types";

import { makeAuthor } from "./users";

export function makePost(overrides: Partial<PostView> = {}): PostView {
  return {
    id: "p1",
    caption: "Sunset over the bay",
    image_url: "https://cdn.test/p1.jpg",
    image_variants: null,
    created_at: "2026-12-03T10:00:00Z",
    author: makeAuthor({ id: "u3", username: "cleo", display_name: "Cleo" }),
    like_count: 7,
    comment_count: 1,
    liked_by_me: false,
    ...overrides,
  };
}

export function page<T>(items: T[], next_cursor: string | null = null): Page<T> {
  return { items, next_cursor };
}

export const makeImageVariants = (id = "p1") => ({
  thumb_url: `https://cdn.test/${id}_thumb.jpg`,
  medium_url: `https://cdn.test/${id}_medium.jpg`,
});
