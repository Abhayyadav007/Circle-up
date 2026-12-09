# feature: posts

**Responsibility:** the post lifecycle — create (from a storage object key), read
one, delete (owner only, also removes the stored object), and list one user's
grid. Likes and comments are their own slices; the home feed is `feed`.

| file            | holds                                                            |
|-----------------|-----------------------------------------------------------------|
| `routes.rs`     | `/posts/*` and `/profiles/{username}/posts`                      |
| `handlers.rs`   | upload-type validation, ownership checks, row→`PostView` mapping  |
| `dto.rs`        | `CreatePostRequest`, `CreateUploadRequest`, **`PostView`** (shared with `feed`) |
| `repository.rs` | `SELECT_POST` (shared with `feed`), insert/delete, user grid     |
| `variants.rs`   | thumb/medium JPEG variants: render, generate, record, backfill  |

**Uploads use a presigned PUT URL.** `POST /posts/uploads` returns one
(`core::storage`); the client PUTs the bytes there, then calls `POST /posts` with
the key. With R2 configured the bytes go straight to Cloudflare; in local-dev
mode the URL points at this server's `/media` route (see `core::storage::local`).

**Image variants.** On create, the original is downloaded through
`StorageService::download`, decoded off the runtime (`spawn_blocking`) and
stored as two JPEGs next to it: `<id>_thumb.jpg` (320 px wide) and
`<id>_medium.jpg` (1080 px), aspect kept, never upscaled, EXIF rotation applied,
CMYK → RGB, alpha flattened onto white. Keys live in `posts.image_thumb_key` /
`image_medium_key` (migration 0010). Every post DTO keeps `image_url` (the
original) and adds `image_variants: null | { thumb_url, medium_url }`; `null`
means an old post or a failed generation (corrupt/missing original), which is
logged and **never fails the post**. Clients fall back to `image_url`. Deleting
a post deletes its variants too. Existing posts: `cargo run --bin
backfill_variants -- --database-url <url> --yes`.

**Frontend mirror:** `mobile/src/features/post`.
