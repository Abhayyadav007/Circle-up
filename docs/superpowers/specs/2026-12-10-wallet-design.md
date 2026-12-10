# Wallet, superlikes, earnings — backend design (TEST MODE ONLY)

Branch `feat/50-wallet-backend`, migrations `0050`–`0059`, slice `backend/src/features/wallet`.

**No real money moves.** All amounts are test credits. Real payment/chain adapters
are off by default and testnet-only.

## Goals

- Double-entry internal ledger with an audit trail, integer minor units, no negative balances.
- Top-up via payment intents: UPI (intent deep link + mock confirm / signed webhook) and
  crypto (EVM / Solana tx hash verified through `ChainVerifier`). Credits the wallet exactly once.
- Wallet linking (per chain) with a server nonce and signature verification.
- Superlikes on posts, videos and reels (tiers 1x/5x/10x), 10% platform fee, creator earnings.
- Studio earnings: balance, per-content earnings, history, payout requests (recorded `pending` only).
- Seed + mock data, unit + e2e tests including concurrency, idempotency and negative-balance attempts.

## Non-goals

- Real settlement, KYC, tax, refunds/chargebacks, FX, payout execution (payouts stay `pending`).
- Mainnet chains (real adapter refuses anything but Sepolia / Solana devnet).
- Embedding superlike counts into feed/post/video DTOs (separate summary endpoint, see gaps).

## Product decisions (made here, not re-opened)

| Topic | Decision |
|---|---|
| Currency | Single currency `INR`, minor units (paise), `BIGINT`. Every amount field is `*_minor` plus `currency`. |
| Top-up bounds | 100 (₹1) ≤ amount ≤ 1_000_000 (₹10,000) per intent. Intent expires after 30 min. |
| Superlike tiers | `1` = ₹10 (1000), `5` = ₹50 (5000), `10` = ₹100 (10000). |
| Platform fee | `fee = amount * 10 / 100` (integer, rounded down); creator gets `amount - fee`. |
| Superlike targets | `post`, `video` (reels are videos with `kind = reel`). Must be visible to the viewer (private → 404). Own content → 400. Repeated superlikes allowed (each costs). |
| Crypto pricing | Fixed **fake** test rates: 1 paisa = 10^10 wei (EVM), 1 paisa = 1000 lamports (Solana). Quoted in the intent. |
| Crypto top-up | Requires a linked wallet on that chain; tx `from` must be one of the caller's linked addresses, `to` the platform test address, amount ≥ quoted, a tx hash can credit only once (unique index). |
| Signatures | Real local crypto (no network): EVM `personal_sign` (secp256k1 recover, keccak) and Solana ed25519. Tests generate keys. Nonce single-use, 10 min TTL. |
| Address uniqueness | One address per chain can be linked to only one user at a time. Max 5 linked wallets per user. |
| Mock confirm | `POST /wallet/topups/{id}/mock-confirm` exists only when `WALLET_MOCK_PAYMENTS=true` (default **true**: this is a test-credits system). Owner only. |
| UPI webhook | `POST /wallet/webhooks/upi`, HMAC-SHA256 of the raw body in `X-Webhook-Signature` with `WALLET_WEBHOOK_SECRET`; route answers 404 when the secret is unset. |
| Chain verifier | `WALLET_CHAIN_VERIFIER=mock` (default) or `testnet`. Real adapter = JSON-RPC (`eth_getTransactionByHash`/receipt, Solana `getTransaction`), checks `eth_chainId == 11155111` / devnet genesis hash first and refuses otherwise. |
| Idempotency | `Idempotency-Key` header (1–128 printable ASCII) **required** on every money-moving POST (top-up create, verify, mock-confirm, superlike, payout). Same key + same payload → same response (replayed); same key + different payload → 409. Scope = (user, operation). |
| Payouts | From earnings into a `payout_clearing` hold account, status `pending`. Min ₹100 (10000). Destination: UPI VPA, or the address of one of the caller's linked wallets (same chain). |

## Data model (migrations 0050–0053)

- `ledger_accounts(id uuid pk, owner_id uuid null fk users on delete restrict, kind text, currency char(3), balance_minor bigint, created_at)`
  - `kind ∈ {user_wallet, creator_earnings, platform_fee, external_clearing, payout_clearing}`
  - `CHECK (balance_minor >= 0 OR kind = 'external_clearing')` — the hard no-negative guarantee.
  - unique `(owner_id, kind, currency)`; unique `(kind, currency) WHERE owner_id IS NULL` (system accounts).
- `ledger_transactions(id, kind text {topup, superlike, payout_request}, initiator_id uuid fk users, reference_id uuid, created_at, memo text)` — one row per money movement.
- `ledger_entries(id, transaction_id fk, account_id fk, amount_minor bigint <> 0, balance_after bigint, created_at)` — entries of a transaction sum to 0 (enforced in code + test + deferred constraint trigger). Indexes: `(account_id, created_at desc, id desc)`, `(transaction_id)`.
- `idempotency_keys(user_id, scope, key, request_hash, response jsonb, status_code int, created_at, pk(user_id, scope, key))`.
- `wallet_link_nonces(id, user_id, chain, address, nonce, expires_at, used_at)`; `linked_wallets(id, user_id, chain, address, created_at, unique(chain, address))`.
- `topup_intents(id, user_id, method {upi, evm, solana}, amount_minor, currency, status {pending, confirmed, expired, failed}, upi_ref text unique, crypto_amount text, crypto_to text, chain_tx_hash text, confirmed_at, expires_at, ledger_tx_id, created_at)`; unique `(method, chain_tx_hash)`.
- `superlikes(id, sender_id, creator_id, content_type {post, video}, content_id, tier, amount_minor, fee_minor, ledger_tx_id, created_at)`; indexes on `(content_type, content_id)`, `(creator_id, created_at)`, `(sender_id, created_at)`. No FK to content (polymorphic; the ledger must survive content deletion).
- `payout_requests(id, user_id, amount_minor, currency, method {upi, evm, solana}, destination text, status pending, ledger_tx_id, created_at)`.

Money movements lock the involved account rows `SELECT … FOR UPDATE` ordered by id (no deadlocks), update balances, insert entries, all in one DB transaction; the `CHECK` is the backstop.

## API (all under `/api/v1`, JSON, Bearer auth unless noted)

Pagination: `?limit=1..50&cursor=…` → `{ "items": [...], "next_cursor": string|null }`. Errors: `{ "error": { "code", "message" } }`.
`*` = requires `Idempotency-Key` header.

| Method | Path | Body | Response |
|---|---|---|---|
| GET | `/wallet` | – | `{ balance_minor, currency, earnings_balance_minor, pending_payout_minor }` |
| GET | `/wallet/transactions` | – | page of `{ id, kind, amount_minor (signed), balance_after_minor, currency, reference_id, memo, created_at }` |
| POST | `/wallet/topups` * | `{ amount_minor, method: "upi"\|"evm"\|"solana" }` | 201 `TopupIntent` |
| GET | `/wallet/topups/{id}` | – | `TopupIntent` (owner only, else 404) |
| POST | `/wallet/topups/{id}/verify` * | `{ tx_hash }` (crypto) | `TopupIntent` (status `confirmed`) |
| POST | `/wallet/topups/{id}/mock-confirm` * | – | `TopupIntent` (test mode only) |
| POST | `/wallet/webhooks/upi` | `{ upi_ref, status: "SUCCESS"\|"FAILURE", amount_minor }` + HMAC header; public by design | 204 |
| POST | `/wallet/links/nonce` | `{ chain: "evm"\|"solana", address }` | `{ nonce, message, expires_at }` |
| POST | `/wallet/links` | `{ chain, address, signature }` | 201 `{ id, chain, address, created_at }` |
| GET | `/wallet/links` | – | `{ items: [LinkedWallet] }` (max 5) |
| DELETE | `/wallet/links/{id}` | – | 204 |
| POST | `/superlikes` * | `{ content_type: "post"\|"video", content_id, tier: 1\|5\|10 }` | 201 `{ id, amount_minor, fee_minor, creator_amount_minor, wallet_balance_minor, created_at }` |
| GET | `/superlikes/{content_type}/{content_id}/summary` | – (auth optional) | `{ count, total_units, viewer_count }` |
| GET | `/studio/earnings` | – | `{ balance_minor, lifetime_minor, pending_payout_minor, superlike_count, currency }` |
| GET | `/studio/earnings/content` | – | page of `{ content_type, content_id, title, superlike_count, earned_minor }` (sorted by last superlike time desc, keyset) |
| GET | `/studio/earnings/history` | – | page of earnings ledger entries (same shape as wallet transactions) |
| POST | `/studio/earnings/payouts` * | `{ amount_minor, method: "upi"\|"evm"\|"solana", destination }` | 201 `PayoutRequest { id, amount_minor, currency, method, destination, status: "pending", created_at }` |
| GET | `/studio/earnings/payouts` | – | page of `PayoutRequest` |

`TopupIntent = { id, method, amount_minor, currency, status, expires_at, confirmed_at, upi: { uri, payee_vpa, ref } | null, crypto: { chain, chain_id, to, amount_base_units, unit } | null }`.
UPI URI: `upi://pay?pa=<test VPA>&pn=Circleup%20Test&am=<rupees.paise>&cu=INR&tr=<ref>&tn=Circleup%20top-up` — the same URI opens Paytm/PhonePe/GPay via the OS chooser (`Linking.openURL`).
Link message: `Circleup wallet link\naddress: <addr>\nchain: <chain>\nnonce: <nonce>`; EVM signature = 0x 65-byte hex, Solana = base58 64-byte.

## Edge cases under test

- Superlike with insufficient balance → 409 `insufficient_funds`, no rows written; 20 concurrent superlikes against a balance for 3 → exactly 3 succeed, balance 0, never negative.
- Same `Idempotency-Key` replayed (sequential and concurrent) → one ledger transaction, identical response; reused key with a different body → 409; missing/oversized key → 400.
- Double confirmation of a top-up (mock, webhook replay, verify twice, concurrent) credits once; confirming an expired / someone else's intent → 409 / 404.
- Tx hash reuse across intents, tx from an unlinked address, wrong recipient, too-small amount, verifier "not found" → rejected.
- Nonce: expired, reused, wrong address, bad/foreign signature, malformed hex/base58, address already linked to another user.
- Superlike own content, private video of someone else, unknown/deleted content, invalid tier/type.
- Payout over balance, below minimum, unicode/huge destination, unlinked wallet address.
- Unauthenticated access to every endpoint → 401; webhook with bad/missing HMAC → 401.
- Ledger invariant: after every test, the sum of all entries per transaction is 0 and each balance equals the sum of its entries.

## Known gaps (planned)

- Superlike counts are a separate summary call, not embedded in feed items.
- Real JSON-RPC adapter is unit-tested against recorded JSON only (no network in tests).
- Payout execution, refunds and admin tooling are out of scope.

## Deviations found while building (2026-12-10)

- Crypto payout destination is a linked wallet's **address** (not its id), so clients can show it as-is.
- `/studio/earnings/content` is ordered by last superlike time (a stable keyset) rather than earned amount; each item has `last_superlike_at`.
- New error variant `AppError::InsufficientFunds` → 409 `insufficient_funds`.
- At most 20 active (unused, unexpired) link nonces per user; linking tries the caller's 5 newest matching nonces.
- `mock-confirm` works for every payment method (the dev path for crypto too), still only when `WALLET_MOCK_PAYMENTS=true`.
- The UPI webhook has no bearer token; it is authenticated by the HMAC header instead (404 when no secret is configured).
- Seed: `wallet::seed` gives every mock user a confirmed ₹500 UPI top-up, one linked mock wallet and superlikes on other creators' content, plus one pending ₹100 payout. Ledger accounts are `ON DELETE RESTRICT`, so `seed --reset` first calls `wallet::seed::purge`, which removes whole ledger transactions that touched mock accounts. To do that it disables the append-only trigger inside its own DB transaction and re-enables it before commit; this is dev only. It then recomputes the affected balances.
- `seed::purge` caveat: a non-mock user who superliked mock content gets that money back. A non-mock creator's earnings from mock fans are removed; if that would go negative (already paid out), the purge fails and rolls back.
