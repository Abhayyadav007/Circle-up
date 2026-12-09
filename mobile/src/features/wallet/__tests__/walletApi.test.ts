import { walletPage, payout, upiIntent, wallet } from "@/test/fixtures";
import { http } from "@/test/mockHttp";

import { walletApi } from "../api/walletApi";

jest.mock("@/api/client", () => ({ apiClient: require("@/test/mockHttp").apiClientMock }));

beforeEach(() => http.reset());

describe("walletApi", () => {
  it("reads the wallet summary", async () => {
    http.on("GET", "/wallet", wallet());
    await expect(walletApi.wallet()).resolves.toEqual(wallet());
  });

  it("pages transactions with cursor and limit", async () => {
    http.on("GET", "/wallet/transactions", walletPage([]));
    await walletApi.transactions("c1");
    expect(http.callsTo("GET", "/wallet/transactions")[0]!.params).toEqual({ cursor: "c1", limit: 20 });
  });

  it("creates a top-up with the Idempotency-Key header and exact body", async () => {
    http.on("POST", "/wallet/topups", upiIntent());
    await walletApi.createTopup({ amount_minor: 10_000, method: "upi" }, "key-1");
    const call = http.callsTo("POST", "/wallet/topups")[0]!;
    expect(call.body).toEqual({ amount_minor: 10_000, method: "upi" });
    expect(call.headers).toEqual({ "Idempotency-Key": "key-1" });
  });

  it("verifies a crypto top-up with the tx hash", async () => {
    http.on("POST", "/wallet/topups/i2/verify", upiIntent());
    await walletApi.verifyTopup("i2", "0xabc", "k2");
    const call = http.callsTo("POST", "/wallet/topups/i2/verify")[0]!;
    expect(call.body).toEqual({ tx_hash: "0xabc" });
    expect(call.headers).toEqual({ "Idempotency-Key": "k2" });
  });

  it("mock-confirms a top-up with a key and no body", async () => {
    http.on("POST", "/wallet/topups/i1/mock-confirm", upiIntent({ status: "confirmed" }));
    await walletApi.mockConfirm("i1", "k3");
    expect(http.callsTo("POST", "/wallet/topups/i1/mock-confirm")[0]!.headers).toEqual({ "Idempotency-Key": "k3" });
  });

  it("links wallets via nonce then signature", async () => {
    http.on("POST", "/wallet/links/nonce", { nonce: "n", message: "m", expires_at: "x" });
    http.on("POST", "/wallet/links", { id: "l1", chain: "evm", address: "0xa", created_at: "x" });
    http.on("GET", "/wallet/links", { items: [] });
    http.on("DELETE", "/wallet/links/l1", null);
    await walletApi.linkNonce("evm", "0xa");
    expect(http.callsTo("POST", "/wallet/links/nonce")[0]!.body).toEqual({ chain: "evm", address: "0xa" });
    await walletApi.link({ chain: "evm", address: "0xa", signature: "0xsig" });
    expect(http.callsTo("POST", "/wallet/links")[0]!.body).toEqual({ chain: "evm", address: "0xa", signature: "0xsig" });
    await expect(walletApi.links()).resolves.toEqual([]);
    await walletApi.unlink("l1");
    expect(http.callsTo("DELETE", "/wallet/links/l1")).toHaveLength(1);
  });

  it("sends a superlike with tier and idempotency key", async () => {
    http.on("POST", "/superlikes", { id: "s1" });
    await walletApi.superlike({ content_type: "video", content_id: "v1", tier: 5 }, "k4");
    const call = http.callsTo("POST", "/superlikes")[0]!;
    expect(call.body).toEqual({ content_type: "video", content_id: "v1", tier: 5 });
    expect(call.headers).toEqual({ "Idempotency-Key": "k4" });
  });

  it("reads the superlike summary for a content item", async () => {
    http.on("GET", "/superlikes/post/p1/summary", { count: 2, total_units: 6, viewer_count: 1 });
    await expect(walletApi.superlikeSummary("post", "p1")).resolves.toEqual({ count: 2, total_units: 6, viewer_count: 1 });
  });

  it("reads earnings endpoints and records payouts with a key", async () => {
    http.on("GET", "/studio/earnings", { balance_minor: 1 });
    http.on("GET", "/studio/earnings/content", walletPage([]));
    http.on("GET", "/studio/earnings/history", walletPage([]));
    http.on("GET", "/studio/earnings/payouts", walletPage([payout()]));
    http.on("POST", "/studio/earnings/payouts", payout());
    await walletApi.earnings();
    await walletApi.earningsContent("c");
    await walletApi.earningsHistory();
    await walletApi.payouts();
    await walletApi.requestPayout({ amount_minor: 10_000, method: "upi", destination: "me@bank" }, "k5");
    const call = http.callsTo("POST", "/studio/earnings/payouts")[0]!;
    expect(call.body).toEqual({ amount_minor: 10_000, method: "upi", destination: "me@bank" });
    expect(call.headers).toEqual({ "Idempotency-Key": "k5" });
    expect(http.callsTo("GET", "/studio/earnings/content")[0]!.params).toEqual({ cursor: "c", limit: 20 });
  });
});
