/** Invite codes are typed by hand: ignore case, spaces and dashes. */
export function normalizeInviteCode(input: string): string {
  return input.replace(/[\s-]+/g, "").toUpperCase();
}
