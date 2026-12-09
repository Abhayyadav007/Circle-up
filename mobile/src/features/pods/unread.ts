/** The server caps unread counts at 100; show "99+" beyond 99. */
export const formatUnread = (n: number): string => (n > 99 ? "99+" : String(Math.max(0, n)));

export function unreadLabel(unread: number, mentions: number): string | null {
  if (unread <= 0 && mentions <= 0) return null;
  const parts = [`${formatUnread(unread)} unread`];
  if (mentions > 0) parts.push(`${formatUnread(mentions)} ${mentions === 1 ? "mention" : "mentions"}`);
  return parts.join(", ");
}
