# Stores + ads (backend) — design

Date: 2026-12-10. Branch `feat/40-stores-backend`. Migrations 0040–0049.
Consumer: `feat/41-stores-mobile` (Studio Stores/Ads, product chips, sponsored cards).

## Goals

- Creators own stores (several per user) with products (price in integer minor
  units + ISO currency, default INR; image keys; external shop URL; optional
  stock; active flag). Owner-only writes, public reads.
- Product tags: up to 10 products on a video, reel or post; optional timecode
  (videos/reels only). Viewers get chips with product + store summary.
- Ads: campaigns (per store, objective `views` | `clicks`, daily + total
  budget in **test credits**, start/end, status), creatives (promote the
  owner's own video/reel/post, headline, CTA, optional product), targeting
  (placements + optional interest keywords).
- Serving: one sponsored item mixed into `/feed`, `/reels`, `/videos` pages,
  flagged `sponsored`; frequency cap per viewer; budget pacing; nothing served
  when paused/archived/not started/ended/exhausted.
- Tracking: impression + click per serve, deduped, bounded in time; spend in
  test credits at fixed test prices; per-campaign daily stats.
- Test credits from a grant endpoint that is **off by default**
  (`ADS_TEST_GRANTS=true` to enable). Never connected to real money.
- Seed data + shared mock-data module; unit, integration and e2e tests.

## Non-goals

- Real payments, invoices, taxes, payouts; checkout inside the app (the shop
  opens in the browser via `external_url`).
- Auctions/bidding, ML targeting, conversion tracking, attribution windows.
- Ads to signed-out viewers (see calls below), ads in search results.
- Moderation/review queue for ads.

## Data model

| table | key columns | notes |
|---|---|---|
| `stores` (0040) | `owner_id`, `name` 1–80, `description` ≤2000, `logo_key`, `status` active/paused/archived | idx `(owner_id, created_at, id)` |
| `products` (0040) | `store_id`, `title` 1–120, `description` ≤4000, `price_minor` ≥0 bigint, `currency` `^[A-Z]{3}$`, `image_keys text[]` ≤10, `external_url`, `stock` ≥0 NULL, `active` | idx `(store_id, created_at, id)` |
| `product_tags` (0041) | `product_id`, `video_id` XOR `post_id`, `timecode_ms` (video only), `position` | unique per (content, product); idx every FK |
| `ad_credit_accounts` (0042) | `user_id` PK, `balance ≥ 0`, `granted_total` | CHECK makes negative impossible |
| `ad_credit_entries` (0042) | `user_id`, `amount` (+/-), `reason`, `campaign_id` | audit trail of every credit move |
| `campaigns` (0042) | `store_id`, `owner_id`, `objective`, `daily_budget`, `total_budget`, `spent_total ≤ total_budget`, `starts_at`, `ends_at`, `status` active/paused/archived, `placements text[]`, `keywords text[]`, `refunded` | idx owner list + serving |
| `creatives` (0042) | `campaign_id`, `video_id` XOR `post_id`, `headline` 1–90, `cta`, `product_id` NULL, `active` | |
| `ad_serves` (0042) | `creative_id`, `campaign_id`, `viewer_id`, `placement`, `created_at` | frequency cap + event gate |
| `ad_events` (0042) | `serve_id`, `kind` impression/click, `cost`, unique `(serve_id, kind)` | dedupe in the DB |
| `campaign_daily_stats` (0042) | PK `(campaign_id, day)`, `impressions`, `clicks`, `spend` | Studio stats, pacing |

Credits are plain integers ("test credits"), not a currency.

## API (all under `/api/v1`)

| method | path | auth | notes |
|---|---|---|---|
| POST | `/stores/uploads` | yes | presign `stores/{me}/…` for logo/product images |
| POST | `/stores` | yes | max 10 stores per user |
| GET | `/me/stores` | yes | own stores, all statuses, paginated |
| GET | `/profiles/{username}/stores` | opt | active stores, paginated |
| GET/PATCH/DELETE | `/stores/{id}` | opt / owner / owner | non-active → 404 for others; DELETE archives |
| POST | `/stores/{id}/products` | owner | max 500 per store |
| GET | `/stores/{id}/products` | opt | active only for others; owner sees all |
| GET/PATCH/DELETE | `/products/{id}` | opt / owner / owner | |
| GET/PUT | `/videos/{id}/products` | opt / owner | PUT replaces the whole tag set |
| GET/PUT | `/posts/{id}/products` | opt / owner | no timecodes on posts |
| GET | `/ads/credits` | yes | balance |
| POST | `/ads/credits/grant` | yes | only when `ADS_TEST_GRANTS=true`; bounded |
| POST | `/ads/campaigns` | yes | reserves `total_budget` from credits |
| GET | `/ads/campaigns` | yes | own, paginated, with delivery status |
| GET/PATCH/DELETE | `/ads/campaigns/{id}` | owner | PATCH name/status/daily_budget/ends_at; DELETE archives + refunds |
| POST | `/ads/campaigns/{id}/creatives` | owner | max 5 active |
| DELETE | `/ads/creatives/{id}` | owner | deactivates |
| GET | `/ads/campaigns/{id}/stats?range=7d\|28d\|90d` | owner | daily series + totals |
| POST | `/ads/serves/{id}/impression` | yes (the served viewer) | deduped |
| POST | `/ads/serves/{id}/click` | yes (the served viewer) | deduped; returns destination |

Sponsored items keep the normal card shape (post card or `VideoDto`) plus
`"sponsored": { serve_id, campaign_id, creative_id, headline, cta, store,
product }`. Clients that ignore the field still render a valid card.

## Product calls made here (decide, document, continue)

1. **Tagging**: a creator may tag only products from their *own* stores on
   their *own* content (no affiliate tagging yet). Inactive products and
   non-active stores are hidden from viewers' chips but kept.
2. **Store delete = archive** (status `archived`), and its campaigns are
   archived with unspent credits refunded. No hard delete, so money never
   vanishes with a cascade. Products are hard-deleted (tags cascade,
   creatives keep running without a product link).
3. **Budget is escrowed**: creating a campaign debits `total_budget` from the
   owner's credits; archiving refunds `total_budget - spent_total` once.
4. **Fixed test prices**: `views` campaigns pay per impression
   (`ADS_IMPRESSION_COST`, default 1 credit = CPM 1000), `clicks` campaigns pay
   per click (`ADS_CLICK_COST`, default 10). The other event is free.
5. **Ads only for signed-in viewers**: anonymous traffic cannot be frequency
   capped or deduped, so it gets no ads. Owners never see their own ads.
6. **Frequency cap**: at most `ADS_FREQUENCY_CAP` (default 3) serves per viewer
   per campaign per rolling 24 h; one ad per page.
7. **Pacing**: today's spend may not exceed `daily_budget × min(1, elapsed
   fraction of the UTC day + 25%)`; the first unit of the day is always
   allowed. Among eligible campaigns the one with the lowest share of its
   daily budget spent today is served (even delivery, deterministic).
8. **Events**: impression/click only by the viewer the ad was served to,
   within 1 h of the serve, once per kind per serve (unique index). A click
   records the impression too if it was missing. If charging would exceed the
   daily or total budget the event is recorded with cost 0 (no overspend).
9. **Placements**: `feed` (any creative), `reels` (reel creatives),
   `videos` (long-video creatives). Promoted content must still be listed
   (ready + public video, or an existing post) at serve time.
10. **Keywords**: empty = everyone; otherwise served when a keyword appears in
    the title/caption of something the viewer liked or viewed in 30 days.
11. Ad slot: index 3 of a page (or the end of a shorter non-empty page);
    never in search (`/videos?q=`). Cursors are untouched by the ad.

## Edge cases under test

Empty/oversized/unicode names and titles; bad currency; negative price;
non-http URL; 11 images; 11 tags; duplicate product in a tag set; timecode on
a post; timecode past the video's end; someone else's store/product/content
(404, nothing leaks); archived store hidden; deleted product drops from tags;
private video tags hidden from others; insufficient credits; daily > total;
end before start; grant disabled by default; grant over the cap; paused /
archived / not started / ended / exhausted campaigns not served; frequency
cap; pacing; concurrent impressions on one serve count once; concurrent
spend never exceeds the budget; events by another user or after expiry
rejected; refund happens once; expired token → 401.

## Implementation notes (added while building)

* Sponsored cards use a generic `WithSponsor<T>` wrapper (`#[serde(flatten)]`
  item + optional `sponsored`), so organic JSON is byte-for-byte unchanged and
  the feed/video_feeds edits are a few lines each.
* An ad is never a repeat of content already on the page (the promoted item
  is excluded from candidates when it is in the organic page).
* Serving is best effort: a failure is logged and the page goes out without
  an ad.
* The frequency cap is checked without a lock: two simultaneous page loads by
  one viewer can reach cap + 1 serves. Spend is unaffected (charging locks
  the campaign row).
* Migration 0044 adds `video_views (viewer_id, created_at)` for keyword
  targeting (additive index on another slice's table).
* Seeded campaigns get stats for the 7 days before today, so today's budget
  is free and seeded ads serve in the app right away.
