import type { SuperlikeTier } from "../api/types";

/** Must match the backend tiers (docs/superpowers/specs/2026-12-10-wallet-design.md). */
export const SUPERLIKE_TIERS: { tier: SuperlikeTier; amountMinor: number }[] = [
  { tier: 1, amountMinor: 1000 },
  { tier: 5, amountMinor: 5000 },
  { tier: 10, amountMinor: 10000 },
];

export const PLATFORM_FEE_PERCENT = 10;

export const platformFee = (amountMinor: number) => Math.floor((amountMinor * PLATFORM_FEE_PERCENT) / 100);
export const creatorShare = (amountMinor: number) => amountMinor - platformFee(amountMinor);
