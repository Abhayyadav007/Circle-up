# wallet (mobile) — TEST MODE ONLY

No real money. Mobile half of "Wallet, superlikes, earnings"; the API is defined in
`docs/superpowers/specs/2026-12-10-wallet-design.md` (backend) and mirrored in `api/types.ts`.

## What it does
- **WalletScreen** (header wallet icon → `Wallet` route): balance, links to Top up, Linked wallets, Transactions.
- **TopUpScreen**: amount → `POST /wallet/topups` (UPI / EVM / Solana). UPI opens the server-supplied
  `upi://pay?...` URI through `Linking`; crypto opens a MetaMask / Solana Pay link (`lib/deeplinks.ts`);
  falls back to showing payee details when no app handles the link. "Simulate payment (test mode)" calls
  `mock-confirm`; crypto also supports pasting a tx hash → `verify`.
- **LinkedWalletsScreen**: nonce → share message → paste signature → `POST /wallet/links`; unlink; max 5.
- **TransactionsScreen**: paged ledger history (signed amounts).
- **SuperlikeButton** (watch page, reel rail, post card): count badge + tier picker (1x/5x/10x), insufficient
  funds → Top up prompt. Reels are `video` content.
- **EarningsScreen** (Studio → Earn): balance, lifetime, per-content earnings, history, pending payout requests.

## Rules enforced here
- Money is integer minor units (`lib/money.ts` is the only formatter/parser).
- Every money-moving POST sends an `Idempotency-Key` (`lib/idempotency.ts`): one key per intent, reused on
  retry, rotated when the amount/tier/destination changes or after success. Double taps are ignored.
- Every money screen shows the TEST MODE banner.

## Tests
`cd mobile && npx jest src/features/wallet src/test/journeys/walletJourney --forceExit`
Unit: money, idempotency, deeplinks, superlike maths, walletApi. Integration (HTTP mocked via
`@/test/mockHttp`): all screens + SuperlikeButton + journey. Mock data: `src/test/fixtures/wallet.ts`
(`installWalletBackend`, included by `installMockBackend`).
