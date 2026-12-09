# `product_tags` slice

Products tagged on a video, reel or post: up to 10 per item, in display
order, with an optional `timecode_ms` on videos/reels (0..=duration). Viewers
get product chips (`TagDto { product: ProductDto, timecode_ms, position }`);
tapping opens the product, then its store, then `external_url` in the browser.

| method | path | auth | notes |
|---|---|---|---|
| GET | `/videos/{id}/products` | opt | video must be openable by the viewer (direct-link rule) |
| PUT | `/videos/{id}/products` | owner | `{tags:[{product_id, timecode_ms?}]}` replaces the set; `[]` clears |
| GET | `/posts/{id}/products` | opt | |
| PUT | `/posts/{id}/products` | owner | no timecodes |

Rules:
- Only the content's author may tag, and only products from their own
  non-archived stores (no affiliate tagging yet). Else 404, nothing changes.
- Viewers see a tag only while the product is `active` and its store is
  `active`; the owner sees all of them. Deleted products drop out (cascade).
- Private videos: tags 404 for everyone but the owner.
- A PUT locks the content row, so concurrent PUTs never merge sets.

Tests: unit `policy.rs`; integration `cargo test --test product_tags`.
