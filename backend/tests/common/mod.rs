//! Shared mock data and harness for the end-to-end tests (`tests/e2e_*.rs`).
//!
//! * [`media`]: real tiny clips/images generated with ffmpeg (cached).
//! * [`catalog`]: deterministic personas, titles, comments and view schedules.
//! * [`harness`]: [`harness::E2e`], the real router + Postgres (private schema)
//!   + local storage + real transcoding worker, with client-flow helpers.
//! * [`pods_catalog`] / [`pods`]: mock pods content, API helpers, [`pods::PodWorld`].
//! * [`shop_catalog`]: mock stores, products and ad campaigns (seeded too).
//! * [`world`]: [`world::MockWorld`], a populated world built through the API.
//!
//! `media.rs` and `catalog.rs` are `std`-only and are also compiled into the
//! dev seeder (`src/bin/seed.rs`), so tests and seed data share one source.

#![allow(dead_code)]

pub mod catalog;
pub mod commerce;
pub mod harness;
pub mod media;
pub mod pods;
pub mod pods_catalog;
pub mod shop_catalog;
pub mod wallet;
pub mod world;
