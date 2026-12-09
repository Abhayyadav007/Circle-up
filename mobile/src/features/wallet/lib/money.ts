/** Money is always integer minor units + currency; this is the only formatter/parser. */

const SYMBOLS: Record<string, string> = { INR: "₹", USD: "$" };
/** Largest amount a user can type, in major units (guards overflow and fat fingers). */
const MAX_MAJOR = 1_000_000_000;

export function formatMoney(minor: number, currency: string): string {
  const safe = Number.isFinite(minor) ? Math.trunc(minor) : 0;
  const negative = safe < 0;
  const abs = Math.abs(safe);
  const major = Math.floor(abs / 100)
    .toString()
    .replace(/\B(?=(\d{3})+(?!\d))/g, ",");
  const cents = String(abs % 100).padStart(2, "0");
  const symbol = SYMBOLS[currency];
  const body = symbol ? `${symbol}${major}.${cents}` : `${currency} ${major}.${cents}`;
  return negative ? `-${body}` : body;
}

/** "1,234.50" -> 123450. Returns null for anything that isn't a positive amount with <= 2 decimals. */
export function parseAmountToMinor(input: string): number | null {
  const cleaned = input.replace(/[\s,]/g, "");
  const m = /^(\d+)(?:\.(\d{1,2}))?$/.exec(cleaned);
  if (!m) return null;
  const major = Number(m[1]);
  if (major > MAX_MAJOR) return null;
  const minor = major * 100 + Number((m[2] ?? "").padEnd(2, "0") || 0);
  return minor > 0 ? minor : null;
}

/** Ledger amounts: "+₹100.00" for credits, "-₹10.00" for debits. */
export function formatSigned(minor: number, currency: string): string {
  return minor > 0 ? `+${formatMoney(minor, currency)}` : formatMoney(minor, currency);
}
