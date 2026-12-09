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

/**
 * Stateful wallet backend for journeys/demos (shapes from the backend design doc).
 * Top-ups credit once on confirm; superlikes debit and split 90/10; balances never go negative.
 */
export function installWalletBackend({ startBalance = 0 }: { startBalance?: number } = {}) {
  // Imported lazily so fixtures stay usable without the HTTP mock.
  // eslint-disable-next-line @typescript-eslint/no-var-requires
  const { http } = require("../mockHttp") as typeof import("../mockHttp");
  let balance = startBalance;
  let earned = 0;
  let superlikes = 0;
  let seq = 0;
  const txs: WalletTransaction[] = [];
  const intents = new Map<string, TopupIntent>();
  const record = (kind: string, amount: number, memo: string) =>
    txs.unshift(walletTx({ id: `t${++seq}`, kind, amount_minor: amount, balance_after_minor: balance, memo }));

  http.on("GET", "/wallet", () =>
    wallet({ balance_minor: balance, earnings_balance_minor: earned }),
  );
  http.on("GET", "/wallet/transactions", () => walletPage([...txs]));
  http.on("POST", "/wallet/topups", (req) => {
    const body = req.body as { amount_minor: number; method: "upi" | "evm" | "solana" };
    const base = body.method === "upi" ? upiIntent() : evmIntent();
    const intent = { ...base, id: `i${++seq}`, amount_minor: body.amount_minor, method: body.method };
    intents.set(intent.id, intent);
    return intent;
  });
  const confirm = (req: { }, id: string) => {
    const intent = intents.get(id)!;
    if (intent.status !== "confirmed") {
      balance += intent.amount_minor;
      record("topup", intent.amount_minor, "Top-up");
    }
    const done = { ...intent, status: "confirmed" as const, confirmed_at: "2026-12-10T10:01:00Z" };
    intents.set(id, done);
    return done;
  };
  // Routes keyed by id are registered on demand through the create handler's ids.
  for (let n = 1; n <= 20; n++) {
    http.on("POST", `/wallet/topups/i${n}/mock-confirm`, (req) => confirm(req, `i${n}`));
    http.on("POST", `/wallet/topups/i${n}/verify`, (req) => confirm(req, `i${n}`));
  }
  http.on("GET", "/wallet/links", { items: [] });

  http.on("POST", "/superlikes", (req) => {
    const { tier } = req.body as { tier: 1 | 5 | 10 };
    const amount = tier * 1000;
    if (balance < amount) {
      throw { status: 409, code: "insufficient_funds", message: "insufficient funds" };
    }
    balance -= amount;
    earned += amount - Math.floor(amount / 10);
    superlikes += 1;
    record("superlike", -amount, "Superlike");
    return {
      id: `s${++seq}`,
      amount_minor: amount,
      fee_minor: Math.floor(amount / 10),
      creator_amount_minor: amount - Math.floor(amount / 10),
      wallet_balance_minor: balance,
      created_at: "2026-12-10T12:00:00Z",
    };
  });
  for (const [type, id] of [["video", "v1"], ["video", "r1"], ["post", "p1"]] as const) {
    http.on("GET", `/superlikes/${type}/${id}/summary`, () => ({ count: superlikes, total_units: superlikes, viewer_count: 0 }));
  }

  http.on("GET", "/studio/earnings", () =>
    earningsSummary({ balance_minor: earned, lifetime_minor: earned, superlike_count: superlikes }),
  );
  http.on("GET", "/studio/earnings/content", walletPage([]));
  http.on("GET", "/studio/earnings/history", walletPage([]));
  http.on("GET", "/studio/earnings/payouts", walletPage([]));
}
