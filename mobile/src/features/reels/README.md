# feature: reels (mobile)

Full-screen vertical pager over `GET /reels`. Route `Reels` takes `{ startId? }`
(the Videos-tab shelf passes the tapped reel).

| file                         | holds                                                        |
|------------------------------|--------------------------------------------------------------|
| `pager.ts`                   | pure maths: active page from scroll offset, load-more window, start index |
| `hooks/useReels.ts`          | infinite, de-duplicated reels query                          |
| `components/ReelItem.tsx`    | one page: player (only when active), like/comments/share rail |
| `screens/ReelsScreen.tsx`    | `FlatList` with `pagingEnabled`, comment sheet, empty/error states |

One `VideoPlayer` (from `features/videos`) is mounted at a time; other pages show
thumbnails and are hidden from screen readers. Likes reuse `useVideoLike`, views
reuse `useViewTracker`, comments reuse `CommentsSection`.
