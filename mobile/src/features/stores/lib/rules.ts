/** Server caps tags per content item at 10. */
export const MAX_TAGS = 10;

const SYMBOLS: Record<string, string> = { INR: "₹", USD: "$", EUR: "€", GBP: "£" };

/** Integer minor units (paise/cents) -> display string. No floating point math. */
export function formatMoney(minor: number, currency: string): string {
  const abs = Math.abs(Math.trunc(minor));
  const whole = Math.floor(abs / 100)
    .toString()
    .replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const frac = String(abs % 100).padStart(2, "0");
  const sign = minor < 0 ? "-" : "";
  const symbol = SYMBOLS[currency];
  return symbol ? `${sign}${symbol}${whole}.${frac}` : `${sign}${currency} ${whole}.${frac}`;
}

/** "12.5" -> 1250. Returns null for anything that is not a plain non-negative amount with <= 2 decimals. */
export function parseMajorToMinor(input: string): number | null {
  const m = /^(\d+)(?:\.(\d{1,2}))?$/.exec(input.trim());
  if (!m) return null;
  const minor = Number(m[1]) * 100 + Number((m[2] ?? "").padEnd(2, "0") || 0);
  return Number.isSafeInteger(minor) ? minor : null;
}

/** Only web URLs may be handed to `Linking.openURL`. */
export function isOpenableUrl(url: string): boolean {
  try {
    const u = new URL(url);
    return (u.protocol === "http:" || u.protocol === "https:") && u.hostname.length > 0;
  } catch {
    return false;
  }
}

export function formatTimecode(ms: number): string {
  const total = Math.floor(ms / 1000);
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
}

/** "1:05" | "45" -> ms; "" -> null (no timecode); invalid -> undefined. */
export function parseTimecode(input: string): number | null | undefined {
  const s = input.trim();
  if (s === "") return null;
  const m = /^(?:(\d+):([0-5]\d)|(\d+))$/.exec(s);
  if (!m) return undefined;
  return m[3] !== undefined ? Number(m[3]) * 1000 : (Number(m[1]) * 60 + Number(m[2])) * 1000;
}

export type AddTagResult = { ok: true; ids: string[] } | { ok: false; reason: string };

export function addTag(ids: string[], productId: string): AddTagResult {
  if (ids.includes(productId)) return { ok: false, reason: "Already tagged." };
  if (ids.length >= MAX_TAGS) return { ok: false, reason: `You can tag up to ${MAX_TAGS} products.` };
  return { ok: true, ids: [...ids, productId] };
}
