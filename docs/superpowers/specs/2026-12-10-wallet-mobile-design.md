# Wallet, superlikes, earnings — mobile (TEST MODE ONLY)

Date: 2026-12-10. Branch `feat/51-wallet-mobile`. Backend partner design:
`docs/superpowers/specs/2026-12-10-wallet-design.md` (branch `wallet-be`). The API
table there is authoritative; this doc records the mobile decisions only.

## Goals
- Header wallet icon (`WalletButton`) opens a real Wallet screen (replaces `ComingSoonSheet`).
- Wallet: balance, top-up (UPI + crypto), linked wallets, transaction history (paged).
- Superlike: button + tier picker (1x/5x/10x) on watch page, reel and post; count/badge shown.
- Studio Earnings screen (balance, per-content earnings, history, pending payout request),
  replacing the "Earn: Soon" row in Account.
- Every money screen carries an always-visible **TEST MODE — no real money** banner.

## Non-goals
- Real money, real chains, real UPI settlement. No native dependencies (deep links via `Linking`).
- Signing with a wallet inside the app: signatures come back via the wallet app / pasted by the
  user in test mode (see calls below).

## Product calls (mobile)
1. **Money is integer minor units + currency** end to end; `formatMoney(minor, currency)` is the
   only formatter (INR → `₹1,234.50`). No floats are ever sent: the amount typed by the user is
   parsed to minor units with a pure, tested parser (rejects empty, negative, >2 decimals, NaN,
   huge values).
2. **Idempotency keys**: every money-moving call (top-up intent, confirm, superlike, payout
   request) carries a client-generated `Idempotency-Key`/body key, generated once per user
   intent and reused on retry. Double taps are blocked in the UI and are safe on the wire.
3. **Deep links** through `Linking.canOpenURL/openURL`; when no app can handle the link we show
   a fallback ("No UPI app found — copy the payment details") instead of failing silently.
   UPI link: `upi://pay?pa=&pn=&am=&cu=INR&tn=&tr=` built from the server intent (never from
   user-entered strings without encoding). Crypto: EVM → `ethereum:` EIP-681 style link /
   MetaMask universal link; Solana → Phantom universal link.
4. **Test mode confirm**: when the server says `test_mode`, the intent screen shows a
   "Simulate payment" button that calls the mock confirm endpoint, so the whole flow can be
   shown without any wallet app.
5. **Superlike optimistic UI**: none for money. The count updates only after the server
   confirms; insufficient balance (HTTP 402/409 per partner doc) opens a "Top up" prompt.
6. **Payout request** is recorded as `pending` only; UI says so.

## Screens / files (mobile/src/features/wallet)
`api/walletApi.ts`, `hooks/*`, `lib/{money,deeplinks,idempotency,superlike}.ts`,
`screens/{WalletScreen,TopUpScreen,LinkedWalletsScreen,TransactionsScreen,EarningsScreen}.tsx`,
`components/{TestModeBanner,SuperlikeButton,TierPicker,BalanceCard}.tsx`.
Studio: `features/studio/screens/EarningsScreen` re-exports/wraps wallet earnings.

## Edge cases to test
Empty/zero balance, huge balance, unicode memo, negative/NaN/too-many-decimal amount, double
tap on confirm, retry after network failure reuses the same idempotency key, insufficient
funds, superlike own content (server rejects → message), deleted content (404), no UPI app
installed, expired intent, unlinking, paging with no duplicates, zero earnings state (no NaN).

## API conformance (read from the backend design doc at commit time)
Implemented exactly per its table: `GET /wallet`, `GET /wallet/transactions`, `POST /wallet/topups`
(+`/{id}/verify`, `/{id}/mock-confirm`) with an `Idempotency-Key` **header**, `POST /wallet/links/nonce`,
`POST|GET /wallet/links`, `DELETE /wallet/links/{id}`, `POST /superlikes` (`content_type` post|video, tier 1|5|10),
`GET /superlikes/{type}/{id}/summary`, `GET /studio/earnings[/content|/history|/payouts]`,
`POST /studio/earnings/payouts`. Errors: `{error:{code,message}}` (the shared client normalizes to
`{status, code, message}`); `409 insufficient_funds` triggers the Top-up prompt.

Mobile-side decisions that follow from it:
- UPI URI comes from the server (`upi.uri`); the app never builds UPI links itself.
- Crypto links are derived from `crypto.{to, chain_id, amount_base_units}` (MetaMask universal link;
  Solana Pay with lamports→SOL by string math); malformed data yields no link instead of a bad one.
- "Simulate payment" is always offered; a 404 (mock confirm disabled) is shown as a friendly notice.
- Superlike count comes from the separate summary call; if it fails the badge is hidden.
- Payout method is UPI only in the UI (API also allows evm/solana destinations).
- Linking signatures cannot be produced in-app (no native deps): the user signs the shown message in their
  wallet app and pastes the signature.
