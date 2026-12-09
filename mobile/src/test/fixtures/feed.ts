import type { Page, PostView, VideoDto } from "@/api/types";

import { makePost } from "./posts";
import { makeVideo } from "./videos";

/** Wire shape of one `/feed` card: a post with `kind: "post"`, or a VideoDto (own kind). */
export type FeedItemWire = (PostView & { kind: "post" }) | VideoDto;

export const postCard = (o: Partial<PostView> = {}): FeedItemWire => ({ ...makePost(o), kind: "post" });
export const reelCard = (o: Partial<VideoDto> = {}): FeedItemWire =>
  makeVideo({ id: "r1", kind: "reel", title: "Quick tip", width: 1080, height: 1920, duration_ms: 30_000, ...o });
export const videoCard = (o: Partial<VideoDto> = {}): FeedItemWire => makeVideo({ id: "v1", kind: "video", ...o });

/** A mixed home feed, newest first: video, post, reel. */
export function mixedFeedPage(next_cursor: string | null = null): Page<FeedItemWire> {
  return { items: [videoCard(), postCard(), reelCard()], next_cursor };
}
