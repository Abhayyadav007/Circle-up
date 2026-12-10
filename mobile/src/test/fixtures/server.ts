/**
 * Default mock backend built on mockHttp. `installMockBackend()` registers every
 * endpoint the app calls with stateful, realistic answers (likes toggle, comments
 * and replies accumulate, uploads become `processing`, settings persist). Tests
 * override single routes with `http.on` / `http.fail` after installing.
 */
import { http } from "../mockHttp";

import { mixedFeedPage } from "./feed";
import {
  emptyDashboard,
  makeAnalytics,
  makeContentItem,
  makeSettings,
  makeStudioComment,
  populatedAnalytics,
  populatedDashboard,
} from "./studio";
import { makeChatMessage, makeEndedStream, makeLiveStream } from "./live";
import { page } from "./posts";
import { makeUploadResponse } from "./uploads";
import { makeProfile, tokenPairWire } from "./users";
import { commentThread, makeComment, makeProcessingVideo, makeReel, makeVideo } from "./videos";
import { installWalletBackend } from "./wallet";

export type BackendOptions = {
  /** Studio answers with zeros/empty lists when false. */
  populated?: boolean;
};

export function installMockBackend({ populated = true }: BackendOptions = {}) {
  http.reset();

  http.on("POST", "/auth/login", tokenPairWire);
  http.on("POST", "/auth/signup", tokenPairWire);

  http.on("GET", "/feed", mixedFeedPage());
  http.on("GET", "/videos", page([makeVideo(), makeVideo({ id: "v2", title: "Up next one" })]));
  http.on("GET", "/reels", page([makeReel(), makeReel({ id: "r2", title: "Second reel" })]));
  http.on("GET", "/profiles/ada", makeProfile({ is_me: true }));

  // --- video detail + engagement (stateful) ---
  const video = makeVideo();
  let liked = video.viewer_has_liked;
  let likes = video.like_count;
  http.on("GET", "/videos/v1", () => ({ ...video, viewer_has_liked: liked, like_count: likes }));
  http.on("POST", "/videos/v1/like", () => {
    if (!liked) likes += 1;
    liked = true;
    return { liked, like_count: likes };
  });
  http.on("DELETE", "/videos/v1/like", () => {
    if (liked) likes -= 1;
    liked = false;
    return { liked, like_count: likes };
  });
  http.on("POST", "/videos/v1/views", { counted: true });

  const { parent, reply } = commentThread();
  const comments = [parent];
  const replies: Record<string, ReturnType<typeof makeComment>[]> = { c1: [reply] };
  http.on("GET", "/videos/v1/comments", () => page(comments));
  http.on("POST", "/videos/v1/comments", (req) => {
    const c = makeComment({ id: `c${comments.length + 10}`, body: (req.body as { body: string }).body, can_delete: true });
    comments.unshift(c);
    return c;
  });
  http.on("GET", "/comments/c1/replies", () => page(replies.c1 ?? []));
  http.on("POST", "/comments/c1/replies", (req) => {
    const r = makeComment({ id: `r${(replies.c1?.length ?? 0) + 10}`, body: (req.body as { body: string }).body, parent_id: "c1" });
    (replies.c1 ??= []).push(r);
    return r;
  });

  // --- live ---
  http.on("GET", "/live/streams", page([makeLiveStream()]));
  http.on("GET", "/live/streams/l1", makeLiveStream());
  http.on("GET", "/live/streams/l1/chat", { items: [makeChatMessage()], next_cursor: "1" });
  http.on("POST", "/live/streams/l1/chat", (req) => makeChatMessage({ id: 2, body: (req.body as { body: string }).body }));
  http.on("POST", "/live/streams/l1/heartbeat", { viewer_count: 12 });
  http.on("POST", "/live/streams", makeLiveStream());
  http.on("POST", "/live/streams/l1/end", makeEndedStream());

  // --- create ---
  http.on("POST", "/videos/uploads", makeUploadResponse());
  http.on("POST", "/videos/new1/finalize", makeProcessingVideo({ id: "new1", title: "My upload" }));
  http.on("GET", "/videos/new1", makeProcessingVideo({ id: "new1", title: "My upload" }));

  // --- studio ---
  let settings = makeSettings();
  http.on("GET", "/studio/dashboard", populated ? populatedDashboard() : emptyDashboard);
  http.on(
    "GET",
    "/studio/content",
    populated ? page([makeContentItem(), makeContentItem({ id: "r1", kind: "reel", title: "Quick tip" })]) : page([]),
  );
  http.on("GET", "/studio/analytics", (req) =>
    populated ? populatedAnalytics((req.params?.range as "7d") ?? "28d") : makeAnalytics(),
  );
  http.on("GET", "/studio/comments", page(populated ? [makeStudioComment()] : []));
  http.on("GET", "/studio/settings", () => settings);
  http.on("PATCH", "/studio/settings", (req) => {
    settings = { ...settings, ...(req.body as object) };
    return settings;
  });

  installWalletBackend();
}
