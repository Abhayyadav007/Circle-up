import type { PodRole } from "./api/types";

export type ModAction = "promote" | "demote" | "mute" | "unmute" | "kick" | "ban";

/**
 * Which moderation actions the caller may offer for a target, mirroring the server's
 * hierarchy (the server remains the authority): the owner moderates anyone but themself
 * and alone changes roles; admins moderate plain members only; nobody acts on the owner.
 */
export function allowedActions(
  myRole: PodRole | null,
  target: { role: PodRole; muted: boolean },
  isSelf: boolean,
): ModAction[] {
  if (isSelf || target.role === "owner") return [];
  const mute: ModAction = target.muted ? "unmute" : "mute";
  if (myRole === "owner") return [target.role === "admin" ? "demote" : "promote", mute, "kick", "ban"];
  if (myRole === "admin" && target.role === "member") return [mute, "kick", "ban"];
  return [];
}

export const MUTE_OPTIONS = [
  { minutes: 10, label: "10 minutes" },
  { minutes: 60, label: "1 hour" },
  { minutes: 24 * 60, label: "1 day" },
  { minutes: 7 * 24 * 60, label: "7 days" },
] as const;
