import type { TopupIntent } from "./../api/types";

type Crypto = NonNullable<TopupIntent["crypto"]>;

/** "1500000000", 9 -> "1.5". String math only: base units can exceed 2^53. */
export function baseUnitsToDecimal(units: string, decimals: number): string | null {
  if (!/^\d+$/.test(units)) return null;
  const padded = units.padStart(decimals + 1, "0");
  const whole = padded.slice(0, padded.length - decimals);
  const frac = padded.slice(padded.length - decimals).replace(/0+$/, "");
  return frac ? `${whole}.${frac}` : whole;
}

const ADDRESS = /^[A-Za-z0-9]{20,64}$/;

/**
 * Deep link that opens the user's wallet app with the payment pre-filled.
 * EVM: MetaMask universal link (EIP-681 payload). Solana: Solana Pay URI (Phantom handles it).
 * Returns null when the intent data looks malformed, so we never build a bad link.
 */
export function cryptoPayLink(c: Crypto): string | null {
  if (!ADDRESS.test(c.to) || !/^\d+$/.test(c.amount_base_units)) return null;
  if (c.chain === "evm") {
    return `https://metamask.app.link/send/${c.to}@${encodeURIComponent(String(c.chain_id))}?value=${c.amount_base_units}`;
  }
  const sol = baseUnitsToDecimal(c.amount_base_units, 9);
  return sol ? `solana:${c.to}?amount=${sol}` : null;
}
