//! # `stores` slice
//!
//! Creator stores and their products. Owner-only writes, public reads of
//! `active` stores and products. See `README.md` for the endpoint table.

pub mod dto;
pub mod handlers;
pub mod policy;
pub mod repository;
pub mod routes;
