//! # `views` slice
//!
//! Records a view of a reel or long video. Studio analytics aggregate over the
//! raw `video_views` rows this writes.
//!
//! | method | path                 | auth | returns              |
//! |--------|----------------------|------|----------------------|
//! | POST   | `/videos/{id}/views` | opt  | `RecordViewResponse` |

pub mod dto;
pub mod handlers;
pub mod policy;
pub mod repository;
pub mod routes;
