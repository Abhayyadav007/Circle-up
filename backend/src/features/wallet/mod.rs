//! # `wallet` slice (TEST MODE ONLY — no real money)
//!
//! See `README.md` in this folder and
//! `docs/superpowers/specs/2026-12-10-wallet-design.md`.

pub mod model;
pub mod mock;
pub mod signature;
pub mod chain;
pub mod idempotency;
pub mod payments;
pub mod webhook;
pub mod config;
pub mod routes;
pub mod services;
pub mod dto;
pub mod repository;
pub mod handlers;
pub mod seed;
