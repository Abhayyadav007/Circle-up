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

export const PRODUCT_TITLE_MAX = 120;
export const PRODUCT_IMAGES_MAX = 10;
export const STORE_NAME_MAX = 80;
export const STORE_DESCRIPTION_MAX = 2000;

export type ProductFormInput = {
  title: string;
  description: string;
  price: string;
  currency: string;
  externalUrl: string;
  stock: string;
  imageCount: number;
};

export type ProductPayload = {
  title: string;
  description: string;
  price_minor: number;
  currency: string;
  external_url: string;
  stock: number | null;
};

export type Validation<T> = { ok: true; value: T } | { ok: false; errors: Record<string, string> };

const len = (s: string) => Array.from(s).length;

/** Mirrors backend stores/policy.rs bounds so most mistakes are caught before a round trip. */
export function validateProductForm(f: ProductFormInput): Validation<ProductPayload> {
  const errors: Record<string, string> = {};
  const title = f.title.trim();
  if (!title || len(title) > PRODUCT_TITLE_MAX) errors.title = title ? `Title can be up to ${PRODUCT_TITLE_MAX} characters.` : "Enter a title.";
  const price = parseMajorToMinor(f.price);
  if (price === null) errors.price = "Enter a price like 499 or 12.50.";
  const currency = f.currency.trim().toUpperCase();
  if (!/^[A-Z]{3}$/.test(currency)) errors.currency = "Use a 3-letter currency code.";
  const url = f.externalUrl.trim();
  if (!isOpenableUrl(url)) errors.externalUrl = "Enter a full web address starting with http:// or https://.";
  let stock: number | null = null;
  if (f.stock.trim() !== "") {
    if (/^\d{1,9}$/.test(f.stock.trim())) stock = Number(f.stock.trim());
    else errors.stock = "Stock must be a whole number, or leave it empty.";
  }
  if (f.imageCount > PRODUCT_IMAGES_MAX) errors.images = `You can add up to ${PRODUCT_IMAGES_MAX} images.`;
  if (Object.keys(errors).length > 0) return { ok: false, errors };
  return {
    ok: true,
    value: { title, description: f.description.trim(), price_minor: price as number, currency, external_url: url, stock },
  };
}

export function validateStoreForm(f: { name: string; description: string }): Validation<{ name: string; description: string }> {
  const errors: Record<string, string> = {};
  const name = f.name.trim();
  if (!name) errors.name = "Enter a store name.";
  else if (len(name) > STORE_NAME_MAX) errors.name = `Name can be up to ${STORE_NAME_MAX} characters.`;
  if (len(f.description.trim()) > STORE_DESCRIPTION_MAX) errors.description = `Description can be up to ${STORE_DESCRIPTION_MAX} characters.`;
  if (Object.keys(errors).length > 0) return { ok: false, errors };
  return { ok: true, value: { name, description: f.description.trim() } };
}

/** 49900 -> "499.00" (for editing; no currency symbol). */
export function minorToMajor(minor: number): string {
  return `${Math.floor(minor / 100)}.${String(minor % 100).padStart(2, "0")}`;
}
