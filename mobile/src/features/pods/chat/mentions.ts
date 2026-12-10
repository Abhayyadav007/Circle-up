export type MentionToken =
  | { type: "text"; text: string }
  | { type: "mention"; text: string; username: string };

// Same rule as the server: "@" at the start or after a non-word char, then 3-30 ASCII word
// characters not followed by more of them (so emails and 31-char runs are not mentions).
const MENTION = /(^|[^A-Za-z0-9_])@([A-Za-z0-9_]{3,30})(?![A-Za-z0-9_])/g;

/** Split message text into plain and @mention tokens (for highlighting). */
export function tokenizeMentions(text: string): MentionToken[] {
  const tokens: MentionToken[] = [];
  let last = 0;
  for (const m of text.matchAll(MENTION)) {
    const lead = m[1] ?? "";
    const name = m[2] ?? "";
    const start = (m.index ?? 0) + lead.length;
    if (start > last) tokens.push({ type: "text", text: text.slice(last, start) });
    tokens.push({ type: "mention", text: `@${name}`, username: name });
    last = start + 1 + name.length;
  }
  if (last < text.length) tokens.push({ type: "text", text: text.slice(last) });
  return tokens;
}
