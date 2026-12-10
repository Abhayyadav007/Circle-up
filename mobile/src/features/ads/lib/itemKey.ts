import type { Sponsored } from "../api/types";

/** List key: an ad may repeat an organic item from another page, so it is keyed by its serve. */
export function itemKey(item: { id: string; sponsored?: Sponsored | null }): string {
  return item.sponsored ? `ad:${item.sponsored.serve_id}` : item.id;
}
