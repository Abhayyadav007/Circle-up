# stores (mobile)

Viewer: `ProductChips` (self-contained, renders nothing on empty/error) on the watch page, active reel and
post detail -> `ProductSheet` -> public `StoreScreen` -> external shop URL (`openExternal`, http/https only).
Studio: `StudioStoresScreen` (create), `StudioStoreScreen` (pause/resume/archive, products), `StudioProductScreen`
(create/edit, image upload via presigned PUT), `TagProductsScreen` (<= 10 tags, timecodes for videos; opened from the
Studio Content row "Tag").

Wire contract: `backend/src/features/{stores,product_tags}/dto.rs`; types in `api/types.ts`.
Pure rules (money in minor units, URL guard, timecodes, form validation) are in `lib/rules.ts`.

Tests: `npx jest src/features/stores src/test/journeys/storesAds --forceExit`
