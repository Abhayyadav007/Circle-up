# Media privacy + ops — design

Date: 2026-12-10. Branch `feat/60-media-privacy`. Owner: media/privacy engineer.
Migration block 0060-0069: **none needed** (privacy is derived from existing
`videos.visibility` / `videos.status`).

## Goals

1. `/media/*` (local-disk serving) supports HTTP Range: single range, suffix
   range, open-ended range, `416` for unsatisfiable/malformed byte ranges,
   `HEAD`, `ETag`, `If-Range`, `If-None-Match`; content types and caching kept.
2. Private and unlisted video/reel media (HLS playlists, segments, thumbnail)
   can only be fetched with a short-lived signed media token that the API
   puts in DTO URLs, and only for viewers allowed to see the content (the
   owner; anyone with the id for unlisted). Public content keeps plain URLs.
3. Close the unauthenticated `PUT /media/{key}` hole: local "presigned" upload
   URLs carry a signed upload token bound to the exact key.
4. README + docker-compose for `cargo run --bin circleup-backend` and the dev
   workflow (seed, hybrid storage, test DBs, shared `CARGO_TARGET_DIR`).
5. `.github/workflows/ci.yml` (backend fmt/clippy/test with a Postgres service,
   mobile tsc/jest). Written, not run.
6. Remove the unused `aws-config` dependency; make avatar reads key-first
   everywhere.

## Non-goals

- The iOS HLS black-picture fix (another engineer).
- Live playlists' `no-cache` (live engineer); this work keeps segments
  immutable and does not special-case `/media/live/*` (unknown prefixes stay
  public, see "Access rule").
- Signed URLs for objects served straight from R2's public bucket (see gaps).
- Post privacy: posts have no visibility field, so post images stay public.

## Token format and crypto

- Key: `HMAC-SHA256(JWT_SECRET, "circleup/media-token/v1")` — derived, with a
  distinct context string, so a media token can never be confused with a JWT
  and rotating the derivation context invalidates all media tokens.
- Token (URL-safe, no padding):
  `v1.<op>.<exp_unix>.<b64url(scope)>.<b64url(mac)>` where
  `mac = HMAC(key, "v1|<op>|<exp>|<scope>")`, `op ∈ {get, put}`.
- `scope` is either an exact key, or a prefix ending in `/`. A `get` token for
  a video is scoped to `videos/<video_id>/`, so the HLS master playlist's
  *relative* rendition/segment URLs inherit the token automatically.
- The token lives in the **path**: `<PUBLIC_URL>/media/s/<token>/<key>`. A
  query string would be dropped when the player resolves relative URLs in a
  playlist; a path segment is not. No manifest rewriting needed.
- Verification: constant-time MAC compare (`hmac::verify_slice`), not expired,
  op matches the HTTP method, and `key == scope` or (`scope` ends with `/` and
  `key` starts with `scope`). Keys with `..`, `\`, leading `/` are rejected
  (existing `LocalStorage::path_for`).
- TTL: `MEDIA_TOKEN_TTL_SECS` (default 3600; long videos are ≤ 15 min, and
  clients refetch DTOs). Upload tokens use the existing presign TTL.

## Access rule on `GET/HEAD /media/<key>` (`core::media_access`)

| key shape | rule |
|---|---|
| `videos/<uuid>/…` where `<uuid>` is a video, `status='ready'`, `visibility='public'` | public, plain URL works |
| `videos/<uuid>/…` where the video is unlisted/private/not ready | token required |
| `videos/<uuid>/…` where `<uuid>` is not a video (the `videos/<user>/<video>/source.*` upload area, deleted videos) | token required (none is ever issued for sources) |
| anything else (`posts/…`, `avatars/…`, `banners/…`, `live/…`, …) | public |
| `s/<token>/<key>` | verify token for `<key>` (op `get`), then serve `<key>` |

Denials are `403` (missing/invalid/expired/wrong-scope token). A missing
object is `404` on plain reads whatever its prefix (checked first, so existing
tests that probe deletion keep their meaning; this only reveals whether an
unguessable uuid key exists). Restricted responses use `Cache-Control: private,
max-age=<remaining token lifetime>` so shared caches never keep them; public
ones keep `public, max-age=31536000, immutable`.

`PUT /media/<key>` now requires `/media/s/<put-token>/<key>` with an exact-key
`put` token (issued only by `POST /videos/uploads` / `POST /posts/uploads`,
which already check auth and ownership).

## Where URLs are signed

`AppState::media_url(key, access)` — the only place DTO media URLs are built
for video media. `access` is `Public` or `Restricted { scope }`. Restricted
URLs are signed when the storage serves that key itself (local, or hybrid with
a local copy); otherwise the storage's normal URL is returned (R2).

Call sites: `videos::handlers::view` (used by videos, feeds, search), Studio
content and top content. These DTOs are only ever built for viewers who pass
`visible_to` (or the owner in Studio), so "issued only to allowed viewers"
follows from the existing visibility rule. Listings never include
private/unlisted rows (already tested in `e2e_privacy`); new tests also assert
no `/media/s/` URL or raw `videos/<id>/` key of a hidden video ever appears in
any listing body.

**Added during implementation:** the transcoding worker downloads upload
sources over HTTP when storage is a remote `/media` server; sources are never
public, so it signs those download URLs with a 15-minute get token
(`Worker::with_media_signer`, wired in `video_pipeline::spawn`). R2 is
unaffected (it uses its own presigned URLs).

## API changes

| endpoint | change |
|---|---|
| `GET/HEAD /media/{*key}` | Range/206/416, ETag, If-Range, If-None-Match, Accept-Ranges; access rule above |
| `GET/HEAD /media/s/{token}/{*key}` | signed read |
| `PUT /media/s/{token}/{*key}` | signed upload (unsigned `PUT /media/{key}` → 403) |
| `VideoDto.hls_url/thumbnail_url`, Studio `thumbnail_url` | signed for unlisted/private |
| `avatar_url` in posts/comments/profiles/follows/search DTOs | key-first (`avatar_key` → URL), legacy URL fallback |

## Range decisions

- Only the `bytes` unit; another unit → ignored (200 full), per RFC 9110.
- `bytes=a-b`, `bytes=a-`, `bytes=-n` → 206 with `Content-Range`.
- `b` past the end is clamped. `bytes=-0`, `a ≥ len`, `a > b`, garbage after
  `bytes=` → 416 with `Content-Range: bytes */len`.
- Multiple ranges (`bytes=0-1,5-6`) → served as 200 full body (allowed by
  RFC; avoids multipart/byteranges). Documented.
- `If-Range` with a non-matching ETag (or a date) → 200 full body.
- `ETag` = `"<len hex>-<mtime nanos hex>"` (strong; files are immutable).
- Reads only the requested slice from disk (seek), never the whole file.

## Edge cases tested

Expired token; tampered mac/exp/scope/op; token for another video; token for
`videos/<id>` reused on `videos/<id>x/…`; scope trick `videos/<id>` without
trailing slash; `..` in key; put-token used for get and vice versa; get-token
on another key for PUT; unsigned PUT; public video turned private (plain URL
stops working); unlisted reachable with the DTO URL by a signed-out viewer;
private DTO URL never issued to non-owners (404 on the DTO); listings and
search never contain hidden media; Range: first/last/suffix/open/clamped,
zero-length file, 416 forms, multi-range, HEAD (no body, right length),
If-Range match/mismatch, If-None-Match 304; unicode/huge Range header.

## Known gaps (documented, not built)

- Objects served directly from R2's public bucket are only protected by their
  unguessable keys (as before). Fix later with R2 presigned GETs + playlist
  rewriting or a Worker that checks the same token.
- A token stays valid until expiry even if visibility changes in the
  restrictive direction mid-window (≤ TTL). Public→private immediately breaks
  plain URLs.
- Posts have no visibility, so their images are always public.
- Studio's `avatar_key`/`banner_key` are validated as object keys but not as
  belonging to the user. Pointing one at someone's private video media does
  not leak it (plain `/media` reads of that key are still 403), it only shows
  a broken image.
- `PATCH /profiles/me` still accepts a raw `avatar_url` (legacy / Google
  pictures); `avatar_key` wins when both are set.
- Dev environment: with one shared `CARGO_TARGET_DIR`, a concurrent build of
  the same crate from another worktree can replace `target/debug/seed` while
  `e2e_seed` runs, so that test can run another branch's seeder (seen once
  overnight; passed on re-run). Use a per-branch target dir when this matters.
