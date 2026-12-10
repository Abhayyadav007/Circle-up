//! # `wallet` slice (TEST MODE ONLY — no real money)
//!
//! See `README.md` in this folder and
//! `docs/superpowers/specs/2026-12-10-wallet-design.md`.

pub mod chain;
pub mod config;
pub mod dto;
pub mod handlers;
pub mod idempotency;
pub mod mock;
pub mod model;
pub mod payments;
pub mod repository;
pub mod routes;
pub mod seed;
pub mod services;
pub mod signature;
pub mod webhook;
