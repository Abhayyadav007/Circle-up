# feature: videos (mobile)

Mirrors backend `features/{videos,video_feeds,views}` plus video likes/comments.

| file                                   | holds                                                    |
|----------------------------------------|----------------------------------------------------------|
| `api/videosApi.ts`                     | every video endpoint (grid, reels, get, views, like, comments, replies) |
| `hooks/useVideos.ts`                   | grid (infinite, search), reels shelf, single video, up next |
| `hooks/useVideoLike.ts`                | optimistic like with rollback (reused by reels)          |
| `hooks/useViewTracker.ts`              | `onProgress` handler: one `POST /views` after 3 s watched |
| `hooks/useVideoComments.ts`            | comments, replies (flattened to top-level thread), delete |
| `components/VideoPlayer.tsx`           | the one player (expo-av); reels reuse it                  |
| `components/{VideoCard,ReelsShelf,CommentsSection}.tsx` | UI pieces                         |
| `screens/{VideosScreen,WatchScreen}.tsx` | Videos tab, watch page                                  |

**Playback:** `expo-av` plays the HLS master playlist; iOS AVPlayer and Android
ExoPlayer (`HlsMediaSource`) switch renditions automatically. expo-video needs SDK 52.

**Tests:** `src/test/mockHttp.ts` fakes the HTTP layer, `src/test/expoAvMock.tsx` fakes expo-av.
