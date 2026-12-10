# Stores + ads — mobile design (2026-12-10)

Backend contract: `docs/superpowers/specs/2026-12-10-stores-design.md` (stores-be worktree). This doc
only covers what the mobile client does; wire shapes are copied from the backend doc, never invented.

## Goals
- Viewer: product chips on watch page / reel / post detail; chip -> product sheet -> store page ->
  open external URL in the browser (`Linking.openURL`, http/https only); "Sponsored" label on ad items.
- Studio: Stores (create/manage store, products CRUD with images, tag products from the content
  editor) and Ads (create campaign, pause/resume, stats with chart). New rows in `AccountScreen`.

## Non-goals
- In-app checkout/payments (the shop opens in the browser). Real money (ads use TEST credits).
- Native modules / new dependencies.

## Structure
- `src/features/stores/{api,hooks,components,screens,lib}` and `src/features/ads/{...}`; tests beside in `__tests__`.
- `ProductChips({ targetType, targetId })` is self-contained (fetches its own tags) so the three viewer
  surfaces take a one-line addition and an empty/failed tag fetch renders nothing (never breaks playback).
- `SponsoredLabel` shown whenever a feed/reel/video item carries the backend's sponsored marker; tapping
  an ad item records a click (fire-and-forget) before opening its target.
- Impressions are reported once per item per mount (deduped client side, server dedupes too).

## Client rules (pure, unit-tested)
- Money: integer minor units + currency -> `formatMoney` (INR -> ₹, 2 decimals; unknown currency -> code).
- Product form validation mirrors server bounds (title, price >= 0 integer, URL http/https, <= images cap).
- Tag editor caps at 10 products per content item; duplicates ignored; timecode `m:ss` <-> ms.
- External URL guard: only `http:`/`https:` open; anything else shows an error, never `Linking`.

## Edge cases tested
Empty store list, store with zero products, inactive/out-of-stock product (shown, buy disabled),
product with no image, very long titles, unicode names, price 0, invalid URL, 11th tag rejected,
duplicate tag, tag fetch failure hides chips, 403/404 on someone else's store, pause/resume while
request in flight, campaign with zero impressions (no NaN CTR), budget exhausted status.

## Decisions (no manager available)
- Chips load from a dedicated tags endpoint (per backend doc) rather than being embedded in video DTOs,
  so existing DTO shapes stay untouched.
- Open questions are resolved in favour of the backend doc whenever the two differ.
