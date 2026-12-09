/** Merge a polled chat page into the visible list: dedupe by id, apply deletions, keep the newest `cap`. */
export function mergeChat<T extends { id: string }>(
  current: T[],
  incoming: T[],
  cap = 200,
  removedIds: string[] = [],
): T[] {
  const have = new Set(current.map((m) => m.id));
  const fresh = incoming.filter((m) => !have.has(m.id));
  if (fresh.length === 0 && removedIds.length === 0) return current;
  const removed = new Set(removedIds);
  const merged = [...current, ...fresh].filter((m) => !removed.has(m.id));
  return merged.length > cap ? merged.slice(merged.length - cap) : merged;
}
