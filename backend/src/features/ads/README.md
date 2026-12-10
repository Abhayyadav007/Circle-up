# ads

Creator ad campaigns paid with **test credits** (plain integers, never real
money), served as sponsored items inside `/feed`, `/reels` and `/videos`.
Design: `docs/superpowers/specs/2026-12-10-stores-ads-design.md`.

| file | what |
|---|---|
| `policy.rs` | pure rules: prices, budget charge, pacing, delivery status, ad slot, placements, input validation (unit-tested) |
| `config.rs` | `ADS_*` settings (`AdsConfig`) |
| `repository.rs` | credits, campaigns (escrow and refund), creatives, stats |
| `serving.rs` | picking an ad, `mix` into a page, impression/click charging |
| `handlers.rs`, `routes.rs`, `dto.rs` | HTTP |

## Endpoints (all need a signed-in user; only your own rows)

| method | path | notes |
|---|---|---|
| GET | `/ads/credits` | balance, lifetime granted, `test_mode: true`, prices |
| POST | `/ads/credits/grant` | `{amount}` 1..=100 000, lifetime cap 1 000 000; **403 unless `ADS_TEST_GRANTS=true`** |
| POST | `/ads/campaigns` | `{store_id, name, objective: views\|clicks, daily_budget, total_budget, starts_at?, ends_at?, placements?, keywords?, creatives: [1..5]}`; escrows `total_budget` (409 if short) |
| GET | `/ads/campaigns` | keyset-paginated, newest first |
| GET | `/ads/campaigns/{id}` | with `spent_today`, `delivery`, creatives |
| PATCH | `/ads/campaigns/{id}` | `name`, `status` (active/paused), `daily_budget` (≤ total), `ends_at`; archived → 409 |
| DELETE | `/ads/campaigns/{id}` | archive and refund `total − spent` once (idempotent) |
| POST | `/ads/campaigns/{id}/creatives` | max 5 active (409) |
| DELETE | `/ads/creatives/{id}` | deactivates |
| GET | `/ads/campaigns/{id}/stats?range=7d\|28d\|90d` | one row per UTC day (zeros included), totals and CTR |
| POST | `/ads/serves/{id}/impression` | `{recorded, charged, destination}` |
| POST | `/ads/serves/{id}/click` | also records a missing impression; `destination.url` = product link |

Archiving a store (`DELETE /stores/{id}`) archives and refunds its campaigns
in the same transaction.

## Sponsored items

The list endpoints return organic items unchanged. At most one item per page
also has a `sponsored` block (`label: "Sponsored"`, `serve_id`, campaign and
creative ids, headline, cta, store, optional product), at index 3, or at the
end of a shorter page. The page cursor only covers organic items.

An ad is served only when all of these hold:
* the viewer is signed in and is not the advertiser;
* the request is not a search (`/videos?q=`);
* the campaign is active and running (`starts_at ≤ now < ends_at`) and its store is active;
* the placement matches: feed takes any content, reels takes reels, videos takes long videos;
* the promoted content is still publicly listed and not already on the page;
* one more billable unit fits both the total and today's budget;
* the viewer has had fewer than `ADS_FREQUENCY_CAP` serves of this campaign in 24 h;
* if the campaign has keywords, one of them appears in a title or caption the viewer liked or viewed in the last 30 days.

If pacing is on, today's spend may reach `daily × min(1, day_fraction + 25%)`, and the first unit of the day is always allowed. Among eligible campaigns, the one with the lowest share of its daily budget spent wins.
Serving is best effort: errors are logged and the page goes out without an ad.

## Money rules

* Views campaigns pay `ADS_IMPRESSION_COST` (default 1) per impression. Clicks campaigns pay `ADS_CLICK_COST` (default 10) per click. The other event is free.
* Events count only from the viewer who was served, within 1 h of the serve, and once per kind per serve. The `UNIQUE (serve_id, kind)` constraint enforces that.
* Charging locks the campaign row. An event that would exceed today's or the total budget, or that hits an archived (refunded) campaign, is recorded with cost 0. Spend can never exceed the escrow.
* Every credit movement is in `ad_credit_entries` (grant / escrow / refund).

## Config

| env | default |
|---|---|
| `ADS_TEST_GRANTS` | `false` |
| `ADS_IMPRESSION_COST` | `1` |
| `ADS_CLICK_COST` | `10` |
| `ADS_FREQUENCY_CAP` | `3` |
| `ADS_PACING` | `true` |

## Tests

* `cargo test --lib ads`: pure rules, config, `mix`/`choose`
* `cargo test --test ads`: credits, campaigns, escrow, refunds, creatives, overdraw race
* `cargo test --test ads_serving`: serving, cap, pacing, targeting, events, stats, overspend race
* `cargo test --test e2e_stores_ads`: full creator → viewer flow
