//! # `pods` slice
//!
//! Discord-like communities: pods, roles, channels, messages, reactions,
//! mentions, unread counts, moderation, and the realtime WebSocket. See
//! `README.md` in this folder and
//! `docs/superpowers/specs/2026-12-10-pods-design.md`.

pub mod dto;
pub mod events;
pub mod handlers;
pub mod mentions;
pub mod policy;
pub mod repository;
pub mod routes;
pub mod validate;
pub mod ws;
