# `stores` slice

Creator stores and their products. A user may own up to 10 stores; a store
holds up to 500 products. Owner-only writes; public reads of `active` stores
and `active` products. Money is `price_minor` (integer minor units) +
`currency` (ISO code, default `INR`). Images are object keys under
`stores/{owner_id}/` (upload with `POST /stores/uploads`), returned as
`images: [{ key, image_url, image_variants }]` (same shape as post images).

| method | path | auth | notes |
|---|---|---|---|
| POST | `/stores/uploads` | yes | `{content_type}` jpeg/png/webp → presigned PUT |
| POST | `/stores` | yes | `{name, description?, logo_key?}`; 409 past 10 stores |
| GET | `/me/stores` | yes | own stores, every status, `Page<StoreDto>` |
| GET | `/profiles/{username}/stores` | opt | active stores |
| GET | `/stores/{id}` | opt | non-active → 404 unless owner |
| PATCH | `/stores/{id}` | owner | name/description/logo_key/status (`active`\|`paused`); archived → 409 |
| DELETE | `/stores/{id}` | owner | **archives** (idempotent) and archives its campaigns with refunds |
| POST | `/stores/{id}/products` | owner | 409 past 500 products or on archived store |
| GET | `/stores/{id}/products` | opt | owner sees inactive too |
| GET | `/products/{id}` | opt | inactive / non-active store → 404 unless owner |
| PATCH | `/products/{id}` | owner | `stock: null` = untracked |
| DELETE | `/products/{id}` | owner | hard delete; tags cascade |

Visibility lives in `repository::STORE_VISIBLE` / `PRODUCT_VISIBLE`, reused by
`product_tags` and `ads`. Someone else's store/product is always 404 (no leak).
Caps are race-free (advisory lock per owner; store row lock for products).

Tests: unit `policy.rs`; integration `cargo test --test stores`;
schema `cargo test --test commerce_schema`.
