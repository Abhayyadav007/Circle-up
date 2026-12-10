/** Client-generated keys for money-moving calls. Uniqueness matters here, not secrecy. */
const ALPHABET = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";

export function newIdempotencyKey(): string {
  let out = Date.now().toString(36);
  while (out.length < 32) out += ALPHABET[Math.floor(Math.random() * ALPHABET.length)];
  return out;
}

/** One key per user intent: reuse on retry, reset after success or when the intent changes. */
export class IntentKey {
  private key: string | null = null;
  current(): string {
    this.key ??= newIdempotencyKey();
    return this.key;
  }
  reset() {
    this.key = null;
  }
}
