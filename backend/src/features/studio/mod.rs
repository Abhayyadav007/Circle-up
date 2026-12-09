//! # `studio` slice
//!
//! Read-mostly aggregates for the signed-in creator's Studio. Every endpoint is
//! scoped to the caller; there is no way to read another creator's Studio.
//! Editing/deleting content goes through the `videos` and `posts` slices.
//!
//! | method | path                 | auth | returns                  |
//! |--------|----------------------|------|--------------------------|
//! | GET    | `/studio/dashboard`  | yes  | `DashboardResponse`      |
//! | GET    | `/studio/content`    | yes  | `Page<ContentItem>`      |
//! | GET    | `/studio/analytics`  | yes  | `AnalyticsResponse`      |
//! | GET    | `/studio/comments`   | yes  | `Page<StudioComment>`    |
//! | GET    | `/studio/settings`   | yes  | `SettingsResponse`       |
//! | PATCH  | `/studio/settings`   | yes  | `SettingsResponse`       |

pub mod dto;
pub mod handlers;
pub mod policy;
pub mod repository;
pub mod routes;
