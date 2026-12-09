import { CHANNEL_NAME_MAX } from "./api/types";

/** Same normalisation as the server: lower-case, spaces → "-", only a-z 0-9 "-", ≤ 32 chars. */
export function normalizeChannelName(input: string): string {
  return input
    .trim()
    .toLowerCase()
    .replace(/\s+/g, "-")
    .replace(/[^a-z0-9-]/g, "")
    .replace(/-+/g, "-")
    .replace(/^-|-$/g, "")
    .slice(0, CHANNEL_NAME_MAX)
    .replace(/-$/g, "");
}
