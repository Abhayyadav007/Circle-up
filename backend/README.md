# Circleup backend

Axum + SQLx + PostgreSQL. **Vertical-slice architecture** — see
`src/lib.rs` for the full layout doc.

```
src/
├── main.rs            process entrypoint (wiring lives in the lib crate)
├── lib.rs             crate doc: the slice pattern
├── app.rs             router assembly — the one file that knows every slice
├── core/              shared infra (not feature-specific)
│   ├── config.rs      typed Config, loaded from env
│   ├── error.rs       AppError enum + IntoResponse
│   ├── state.rs       Arc<AppState>: db pool, config, storage, auth providers
│   ├── pagination.rs  cursor/keyset pagination helpers
│   ├── http_range.rs  HTTP Range resolution for /media
│   ├── media_token.rs signed media tokens (HMAC, key derived from JWT_SECRET)
│   ├── media_access.rs which /media keys need a token
│   ├── auth/          jwt, CurrentUser extractor, password hashing, AuthProvider trait
│   └── storage/       StorageService trait: local disk, R2, hybrid (dev)
└── features/          one folder per feature (routes / handlers / dto / repository)
    ├── auth/  profiles/  posts/  feed/  likes/  comments/  follows/  search/
    ├── videos/  video_pipeline/  video_feeds/  views/  studio/
    └── media/         /media serving: Range, signed URLs, signed uploads
```

## Common commands

```bash
cargo run --bin circleup-backend            # start the API (reads backend/.env); plain `cargo run` does the same
cargo test                                  # needs Postgres; ffmpeg for the video/e2e suites
cargo fmt && cargo clippy --all-targets -- -D warnings

sqlx migrate run                            # apply migrations/
sqlx migrate add <name>                     # new migration file
```

### Dev workflow tips

- **One shared build cache.** With several worktrees, point them all at one
  target dir instead of a `target/` per checkout, and skip incremental
  artifacts when disk is tight:
  `export CARGO_TARGET_DIR=$HOME/.cache/circleup-target CARGO_INCREMENTAL=0`.
  Caveat: two worktrees building at the same time overwrite each other's
  binaries there (`target/debug/seed`), which can make `e2e_seed` flaky.
- **Test databases.** Integration tests need `DATABASE_URL` (in
  `backend/.env`) pointing at a database you can wipe, e.g.
  `createdb circleup_test_<you>`. Never point tests at your dev database.
  The e2e tests (`tests/e2e_*.rs`) isolate themselves in a private schema per
  test, so they can run in parallel; older suites use the database directly.
- **ffmpeg.** `FFMPEG_PATH`/`FFPROBE_PATH` (default `ffmpeg`/`ffprobe` on
  `PATH`). Without them the worker does not start and video tests skip.
- **Storage.** No R2 credentials → files on local disk, served at `/media`.
  R2 configured → Cloudflare. `STORAGE_LOCAL_FIRST=true` with R2 → *hybrid*
  (dev only): local files first, R2 for older objects, uploads stay local.
- **Media privacy.** Private/unlisted video media at `/media` only opens with
  the signed `/media/s/<token>/…` URLs the API returns (valid
  `MEDIA_TOKEN_TTL_SECS`, default 1 h). Uploads to `/media` need the signed
  URL from `POST /videos/uploads` / `POST /posts/uploads`. See
  `src/features/media/README.md`.
- **Mock data.** `cargo run --bin seed -- --database-url <dev db url> --yes`
  (see below).

Env vars: copy `.env.example` → `.env`. `DATABASE_URL` is the only knob needed
to change databases (local Docker → Neon/Supabase/RDS), no code changes.

## Mock data and end-to-end tests

- `tests/common/` holds the shared mock data: real tiny clips and images
  generated with ffmpeg (`media.rs`), deterministic personas, titles,
  comments and view schedules (`catalog.rs`), the end-to-end harness
  (`harness.rs`: real router, a private Postgres schema per test, local
  storage, the real transcoding worker) and `MockWorld` (`world.rs`).
- `tests/e2e_*.rs` drive whole flows: upload -> transcode -> feeds ->
  engagement -> views -> Studio, privacy, failure paths, and the seeder.
  They skip with a message when ffmpeg is missing.
- Seed a **dev** database so the app looks alive (mock users use
  `@mock.circleup.test` emails and the password `mock-password-123`):

  ```sh
  cargo run --bin seed -- --database-url postgres://localhost/<dev_db> --yes          # seed
  cargo run --bin seed -- --database-url postgres://localhost/<dev_db> --yes --reset  # re-seed
  cargo run --bin seed -- --database-url postgres://localhost/<dev_db> --yes --reset-only
  ```

  The URL is never read from `DATABASE_URL`/`.env`. Media goes to local
  storage (`--media-dir`, else `LOCAL_STORAGE_DIR`, else `./uploads`);
  `--schema <name>` seeds into a separate schema.

## Notes

- SQL uses runtime-checked `sqlx::query_as` (not the `query!` macros), so the
  crate builds without a live DB or `sqlx-data.json`.
- Every handler returns `Result<_, AppError>`; failures render as
  `{ "error": { "code", "message" } }`.
- Image uploads use presigned R2 PUT URLs — bytes never transit this process.
