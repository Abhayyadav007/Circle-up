/**
 * Wire types for the wallet slice (TEST MODE). Mirror of the backend design doc
 * docs/superpowers/specs/2026-12-10-wallet-design.md. All money is `*_minor` (paise).
 */
export type Currency = "INR";
export type PayMethod = "upi" | "evm" | "solana";
export type Chain = "evm" | "solana";
export type ContentType = "post" | "video"; // reels are videos
export type SuperlikeTier = 1 | 5 | 10;

export type WalletSummary = {
  balance_minor: number;
  currency: Currency;
  earnings_balance_minor: number;
  pending_payout_minor: number;
};

export type WalletTransaction = {
  id: string;
  kind: "topup" | "superlike" | "payout_request" | string;
  /** Signed: negative = money out. */
  amount_minor: number;
  balance_after_minor: number;
  currency: Currency;
  reference_id: string | null;
  memo: string | null;
  created_at: string;
};

export type TopupIntent = {
  id: string;
  method: PayMethod;
  amount_minor: number;
  currency: Currency;
  status: "pending" | "confirmed" | "expired" | "failed";
  expires_at: string;
  confirmed_at: string | null;
  upi: { uri: string; payee_vpa: string; ref: string } | null;
  crypto: {
    chain: Chain;
    chain_id: number | string;
    to: string;
    amount_base_units: string;
    unit: string;
  } | null;
};

export type LinkNonce = { nonce: string; message: string; expires_at: string };
export type LinkedWallet = { id: string; chain: Chain; address: string; created_at: string };

export type SuperlikeResult = {
  id: string;
  amount_minor: number;
  fee_minor: number;
  creator_amount_minor: number;
  wallet_balance_minor: number;
  created_at: string;
};

export type SuperlikeSummary = { count: number; total_units: number; viewer_count: number };

export type EarningsSummary = {
  balance_minor: number;
  lifetime_minor: number;
  pending_payout_minor: number;
  superlike_count: number;
  currency: Currency;
};

export type EarningsContent = {
  content_type: ContentType;
  content_id: string;
  /** null once the content is deleted */
  title: string | null;
  superlike_count: number;
  earned_minor: number;
  last_superlike_at: string;
};

export type PayoutRequest = {
  id: string;
  amount_minor: number;
  currency: Currency;
  method: PayMethod;
  destination: string;
  status: "pending";
  created_at: string;
};
