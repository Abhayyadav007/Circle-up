//! Wire contract for `product_tags`. Mirror in `mobile/src/features/stores/api`.

use serde::{Deserialize, Serialize};

use super::policy::TagInput;
use crate::features::stores::dto::ProductDto;

/// `PUT /videos/{id}/products` / `PUT /posts/{id}/products`: the full set,
/// in display order. An empty list clears the tags.
#[derive(Debug, Deserialize)]
pub struct PutTagsRequest {
    pub tags: Vec<TagInput>,
}

/// One product chip on a video, reel or post.
#[derive(Debug, Serialize)]
pub struct TagDto {
    pub product: ProductDto,
    /// Where in the video the product appears; `null` = whole video / post.
    pub timecode_ms: Option<i32>,
    /// 0-based display order.
    pub position: i16,
}

/// Bounded (≤ 10) list in the standard `{ items }` envelope.
#[derive(Debug, Serialize)]
pub struct TagList {
    pub items: Vec<TagDto>,
}
