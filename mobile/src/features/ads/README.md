# ads (mobile)

All amounts are TEST credits (never money). Viewer: `SponsoredBar` on any item with a `sponsored` field (label,
headline, CTA; one impression per serve; click on CTA, then product sheet or store page). Studio: `AdsScreen`
(balance, optional test grant, campaigns, pause/resume), `CreateCampaignScreen` (validation in `lib/campaignForm.ts`),
`CampaignStatsScreen` (totals, CTR never NaN, daily chart).

Wire contract: `backend/src/features/ads/{dto,policy}.rs`; `Sponsored` follows the stores+ads design doc.
Tests: `npx jest src/features/ads src/test/journeys/storesAds --forceExit`
