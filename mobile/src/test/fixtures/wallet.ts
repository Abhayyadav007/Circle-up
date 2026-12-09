import type {
  EarningsSummary,
  PayoutRequest,
  TopupIntent,
  WalletSummary,
  WalletTransaction,
} from "@/features/wallet/api/types";

export const wallet = (over: Partial<WalletSummary> = {}): WalletSummary => ({
  balance_minor: 25_000,
  currency: "INR",
  earnings_balance_minor: 0,
  pending_payout_minor: 0,
  ...over,
});

export const walletTx = (over: Partial<WalletTransaction> = {}): WalletTransaction => ({
  id: "t1",
  kind: "topup",
  amount_minor: 10_000,
  balance_after_minor: 10_000,
  currency: "INR",
  reference_id: "r1",
  memo: "Top-up",
  created_at: "2026-12-10T10:00:00Z",
  ...over,
});

export const upiIntent = (over: Partial<TopupIntent> = {}): TopupIntent => ({
  id: "i1",
  method: "upi",
  amount_minor: 10_000,
  currency: "INR",
  status: "pending",
  expires_at: "2026-12-10T10:30:00Z",
  confirmed_at: null,
  upi: {
    uri: "upi://pay?pa=test%40bank&pn=Circleup%20Test&am=100.00&cu=INR&tr=ref1&tn=Circleup%20top-up",
    payee_vpa: "test@bank",
    ref: "ref1",
  },
  crypto: null,
  ...over,
});

export const evmIntent = (over: Partial<TopupIntent> = {}): TopupIntent =>
  upiIntent({
    id: "i2",
    method: "evm",
    upi: null,
    crypto: {
      chain: "evm",
      chain_id: 11155111,
      to: "0x000000000000000000000000000000000000dEaD",
      amount_base_units: "1000000000000",
      unit: "wei",
    },
    ...over,
  });

export const earningsSummary = (over: Partial<EarningsSummary> = {}): EarningsSummary => ({
  balance_minor: 0,
  lifetime_minor: 0,
  pending_payout_minor: 0,
  superlike_count: 0,
  currency: "INR",
  ...over,
});

export const payout = (over: Partial<PayoutRequest> = {}): PayoutRequest => ({
  id: "p1",
  amount_minor: 10_000,
  currency: "INR",
  method: "upi",
  destination: "me@bank",
  status: "pending",
  created_at: "2026-12-10T11:00:00Z",
  ...over,
});

export const walletPage = <T,>(items: T[], next_cursor: string | null = null) => ({ items, next_cursor });
