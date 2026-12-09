/** Pure paging maths for the reels pager. */

/** How many reels before the end we start fetching the next page. */
export const LOOKAHEAD = 2;

export function activeIndexFromOffset(offsetY: number, pageHeight: number, count: number): number {
  if (pageHeight <= 0 || count <= 0) return 0;
  const index = Math.round(offsetY / pageHeight);
  return Math.min(Math.max(index, 0), count - 1);
}

export function shouldLoadMore(activeIndex: number, count: number, hasNextPage: boolean): boolean {
  return hasNextPage && activeIndex >= count - LOOKAHEAD;
}

export function startIndexFor(reels: { id: string }[], startId?: string): number {
  const i = startId ? reels.findIndex((r) => r.id === startId) : -1;
  return i >= 0 ? i : 0;
}
