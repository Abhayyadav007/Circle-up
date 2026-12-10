# media

Serves and accepts stored objects at `/media/*` for the local-disk (and
hybrid, dev) storage backends. With R2 alone, objects are served by
Cloudflare and these routes 404 / are unused.

## Endpoints

| method | path | auth | notes |
|---|---|---|---|
| GET, HEAD | `/media/{*key}` | none | public objects; `403` for restricted keys, `404` if missing |
| GET, HEAD | `/media/s/{token}/{*key}` | signed `get` token | private/unlisted video media |
| PUT | `/media/s/{token}/{*key}` | signed `put` token (exact key) | stands in for a presigned R2 PUT; plain `PUT /media/{key}` is `403` |

All reads support `Range` (single range → `206`, malformed/unsatisfiable →
`416`, multiple ranges → full `200`), `Accept-Ranges`, `ETag`, `If-Range`,
`If-None-Match` (`304`). Only the requested slice is read from disk.

## Access rule (`core::media_access`)

- `videos/<id>/…` of a `ready` + `public` video: public
  (`Cache-Control: public, max-age=31536000, immutable`).
- `videos/<id>/…` of an unlisted/private/not-ready video, and anything under
  `videos/` that is not a video's folder (upload sources): token required.
  Signed responses are `Cache-Control: private, max-age=<token lifetime left>`.
- Everything else (`posts/`, `avatars/`, `live/`, …): public.

Tokens (`core::media_token`): `v1.<op>.<exp>.<b64 scope>.<b64 mac>`, HMAC-SHA256
with a key derived from `JWT_SECRET` and the context `circleup/media-token/v1`.
A `get` token's scope is `videos/<id>/`, carried in the path so HLS playlists'
relative segment URLs inherit it. The API puts signed URLs only in DTOs built
for viewers allowed to see the video (`AppState::media_url`).

## Tests

```bash
cargo test --lib http_range media_token media_access media::
cargo test --test e2e_media_range --test e2e_media_privacy
```
