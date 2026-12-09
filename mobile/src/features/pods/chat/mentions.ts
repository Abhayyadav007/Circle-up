export type MentionToken =
  | { type: "text"; text: string }
  | { type: "mention"; text: string; username: string };

// An @ not preceded by a word character, followed by 1+ username chars.
const MENTION = /(^|[^\w@])@(\w+)/gu;

/** Split message text into plain and @mention tokens (for highlighting). */
export function tokenizeMentions(text: string): MentionToken[] {
  const tokens: MentionToken[] = [];
  let last = 0;
  for (const m of text.matchAll(MENTION)) {
    const start = (m.index ?? 0) + m[1].length;
    if (start > last) tokens.push({ type: "text", text: text.slice(last, start) });
    tokens.push({ type: "mention", text: `@${m[2]}`, username: m[2] });
    last = start + 1 + m[2].length;
  }
  if (last < text.length) tokens.push({ type: "text", text: text.slice(last) });
  return tokens;
}
