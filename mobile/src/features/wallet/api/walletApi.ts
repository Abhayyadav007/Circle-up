import { apiClient } from "@/api/client";
import type { Page } from "@/api/types";

import type {
  Chain,
  ContentType,
  EarningsContent,
  EarningsSummary,
  LinkedWallet,
  LinkNonce,
  PayMethod,
  PayoutRequest,
  SuperlikeResult,
  SuperlikeSummary,
  SuperlikeTier,
  TopupIntent,
  WalletSummary,
  WalletTransaction,
} from "./types";

const PAGE_SIZE = 20;
/** Every money-moving POST needs this header (see backend design doc). */
const idem = (key: string) => ({ headers: { "Idempotency-Key": key } });
const pageParams = (cursor?: string) => ({ params: { cursor, limit: PAGE_SIZE } });

export const walletApi = {
  wallet: () => apiClient.get<WalletSummary>("/wallet").then((r) => r.data),

  transactions: (cursor?: string) =>
    apiClient.get<Page<WalletTransaction>>("/wallet/transactions", pageParams(cursor)).then((r) => r.data),

  createTopup: (body: { amount_minor: number; method: PayMethod }, key: string) =>
    apiClient.post<TopupIntent>("/wallet/topups", body, idem(key)).then((r) => r.data),

  getTopup: (id: string) => apiClient.get<TopupIntent>(`/wallet/topups/${id}`).then((r) => r.data),

  verifyTopup: (id: string, txHash: string, key: string) =>
    apiClient.post<TopupIntent>(`/wallet/topups/${id}/verify`, { tx_hash: txHash }, idem(key)).then((r) => r.data),

  mockConfirm: (id: string, key: string) =>
    apiClient.post<TopupIntent>(`/wallet/topups/${id}/mock-confirm`, undefined, idem(key)).then((r) => r.data),

  linkNonce: (chain: Chain, address: string) =>
    apiClient.post<LinkNonce>("/wallet/links/nonce", { chain, address }).then((r) => r.data),

  link: (body: { chain: Chain; address: string; signature: string }) =>
    apiClient.post<LinkedWallet>("/wallet/links", body).then((r) => r.data),

  links: () => apiClient.get<{ items: LinkedWallet[] }>("/wallet/links").then((r) => r.data.items),

  unlink: (id: string) => apiClient.delete(`/wallet/links/${id}`),

  superlike: (body: { content_type: ContentType; content_id: string; tier: SuperlikeTier }, key: string) =>
    apiClient.post<SuperlikeResult>("/superlikes", body, idem(key)).then((r) => r.data),

  superlikeSummary: (type: ContentType, id: string) =>
    apiClient.get<SuperlikeSummary>(`/superlikes/${type}/${id}/summary`).then((r) => r.data),

  earnings: () => apiClient.get<EarningsSummary>("/studio/earnings").then((r) => r.data),

  earningsContent: (cursor?: string) =>
    apiClient.get<Page<EarningsContent>>("/studio/earnings/content", pageParams(cursor)).then((r) => r.data),

  earningsHistory: (cursor?: string) =>
    apiClient.get<Page<WalletTransaction>>("/studio/earnings/history", pageParams(cursor)).then((r) => r.data),

  payouts: (cursor?: string) =>
    apiClient.get<Page<PayoutRequest>>("/studio/earnings/payouts", pageParams(cursor)).then((r) => r.data),

  requestPayout: (body: { amount_minor: number; method: PayMethod; destination: string }, key: string) =>
    apiClient.post<PayoutRequest>("/studio/earnings/payouts", body, idem(key)).then((r) => r.data),
};
