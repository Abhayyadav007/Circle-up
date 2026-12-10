# feature: wallet (TEST MODE ONLY)

**Responsibility:** test-credit wallets, top-ups (UPI deep link / EVM / Solana),
wallet linking, superlikes with a 10% platform fee, creator earnings and payout
requests. **No real money moves:** UPI is a mock confirm or a signed test
webhook, chain checks use a mock verifier by default, and the real verifier only
talks to Sepolia / Solana devnet. Payouts are recorded as `pending`; nothing
pays them out.

Design: `docs/superpowers/specs/2026-12-10-wallet-design.md`.

| file            | holds                                                                 |
|-----------------|-----------------------------------------------------------------------|
| `model.rs`      | currency, bounds, `Chain`, `PaymentMethod`, `ContentType`, `Tier`, `split_fee` |
| `repository.rs` | ledger (`post_transfer`), idempotency keys, top-ups, links, superlikes, earnings, payouts |
| `handlers.rs`   | the endpoints; one DB transaction per money move                       |
| `routes.rs`     | `/wallet/*`, `/superlikes*`, `/studio/earnings*`                       |
| `dto.rs`        | request/response shapes                                               |
| `payments.rs`   | `PaymentProvider` trait: `UpiProvider` (deep link), `CryptoProvider`   |
| `chain.rs`      | `ChainVerifier` trait: `MockChainVerifier`, `JsonRpcChainVerifier` (testnet only) |
| `signature.rs`  | link message, EIP-191 `personal_sign` recovery, Solana ed25519        |
| `idempotency.rs`| `Idempotency-Key` header parsing, request hashing                     |
| `webhook.rs`    | HMAC-SHA256 webhook signature                                         |
| `config.rs`     | `WALLET_*` env settings (see `.env.example`)                          |
| `services.rs`   | providers + verifier held in `AppState`                               |
| `mock.rs`       | deterministic EVM / Solana test keys (tests, seed)                     |
| `seed.rs`       | seed data for the `seed` bin, and `purge` for `--reset`               |

## Money rules

* **Double-entry ledger** (migration 0050). Accounts: `user_wallet`,
  `creator_earnings` (per user), `platform_fee`, `external_clearing`,
  `payout_clearing` (system). Every move is one `ledger_transactions` row plus
  entries that sum to zero, checked at COMMIT by a deferred trigger. Entries are
  append-only (trigger).
* **No negative balances:** `CHECK (balance_minor >= 0)` on every account except
  external clearing, with accounts locked `FOR UPDATE` in id order. Overdraw
  returns `409 insufficient_funds`.
* **Idempotency:** every money-moving `POST` needs an `Idempotency-Key` header
  (1–128 printable ASCII). The key is claimed in the same DB transaction as the
  move. A retry replays the first response with `idempotent-replayed: true`. The
  same key with a different body returns 409.
* Amounts are integer paise (`amount_minor`) with currency `INR`. A superlike is
  tier × ₹10 (1x/5x/10x). The fee is 10%, rounded down; the creator gets the
  rest.
* Inside a money transaction, use only the transaction's connection, never
  `state.db()`. Otherwise concurrent requests deadlock on the pool.

## Endpoints (all under `/api/v1`, all need a bearer token unless noted)

| method & path | what |
|---|---|
| `GET /wallet` | balance, earnings balance, pending payouts |
| `GET /wallet/transactions?cursor=&limit=` | the caller's wallet entries, newest first |
| `POST /wallet/topups` 🔑 | create an intent: `{method: upi\|evm\|solana, amount_minor}` → UPI deep link or crypto instructions |
| `GET /wallet/topups/{id}` | own intent |
| `POST /wallet/topups/{id}/verify` 🔑 | crypto: `{tx_hash}`, checked by the `ChainVerifier` |
| `POST /wallet/topups/{id}/mock-confirm` 🔑 | dev confirm (404 when `WALLET_MOCK_PAYMENTS=false`) |
| `POST /wallet/webhooks/upi` | **no bearer:** HMAC `x-webhook-signature` instead (404 without a secret) |
| `POST /wallet/links/nonce` | `{chain, address}` → nonce + message to sign |
| `GET/POST /wallet/links`, `DELETE /wallet/links/{id}` | linked wallets (max 5 per user, one owner per address) |
| `POST /superlikes` 🔑 | `{content_type: post\|video, content_id, tier}` |
| `GET /superlikes/{content_type}/{content_id}/summary` | count, units, the viewer's own count (auth optional) |
| `GET /studio/earnings` | creator balance, lifetime, pending, count |
| `GET /studio/earnings/content` | per-content earnings (keyset) |
| `GET /studio/earnings/history` | earnings ledger entries (keyset) |
| `GET/POST /studio/earnings/payouts` 🔑 | payout requests: `{amount_minor ≥ 10000, method: upi\|evm\|solana, destination}` → `pending` |

🔑 = requires `Idempotency-Key`.

## Tests

```sh
export CARGO_TARGET_DIR=~/.cache/circleup-target CARGO_INCREMENTAL=0
cargo test --lib wallet                 # unit: model, signatures, chain, payments, config
cargo test --test wallet                # top-ups, linking, webhook, idempotency, concurrency
cargo test --test superlikes            # fee split, overdraw races, earnings, payouts
cargo test --test wallet_seed           # seed data and purge
cargo test --test migrations            # 0050–0053 schema guarantees
```

**Frontend mirror:** `mobile/src/features/wallet` (not built yet).
