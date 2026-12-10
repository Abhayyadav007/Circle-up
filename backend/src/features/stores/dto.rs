//! Wire contract for `stores`. Mirror in `mobile/src/features/stores/api`.
//! Money is `price_minor` (integer minor units) + `currency` (ISO code).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::features::posts::dto::ImageVariants;

#[derive(Debug, Deserialize)]
pub struct UploadRequest {
    pub content_type: String,
}

#[derive(Debug, Deserialize)]
pub struct CreateStoreRequest {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub logo_key: Option<String>,
}

/// Absent = keep; `logo_key: null` clears the logo.
#[derive(Debug, Deserialize)]
pub struct UpdateStoreRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::features::profiles::dto::opt_field"
    )]
    pub logo_key: Option<Option<String>>,
    /// `active` | `paused` (archive with DELETE).
    #[serde(default)]
    pub status: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StoreOwner {
    pub id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct StoreDto {
    pub id: Uuid,
    pub owner: StoreOwner,
    pub name: String,
    pub description: String,
    pub logo_key: Option<String>,
    pub logo_url: Option<String>,
    /// `active` | `paused` | `archived` (others only ever see `active`).
    pub status: String,
    /// Products the caller can see (owner: all; others: active only).
    pub product_count: i64,
    pub is_owner: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct CreateProductRequest {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub price_minor: i64,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub image_keys: Vec<String>,
    pub external_url: String,
    #[serde(default)]
    pub stock: Option<i32>,
    #[serde(default)]
    pub active: Option<bool>,
}

/// Absent = keep; `stock: null` clears it (untracked stock).
#[derive(Debug, Deserialize)]
pub struct UpdateProductRequest {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub price_minor: Option<i64>,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub image_keys: Option<Vec<String>>,
    #[serde(default)]
    pub external_url: Option<String>,
    #[serde(
        default,
        deserialize_with = "crate::features::profiles::dto::opt_field"
    )]
    pub stock: Option<Option<i32>>,
    #[serde(default)]
    pub active: Option<bool>,
}

/// Same shape as post images, so the mobile `pickImageUrl` helper works.
#[derive(Debug, Serialize)]
pub struct ProductImage {
    pub key: String,
    pub image_url: String,
    /// Thumb/medium JPEGs, or `null` (generation failed or pending).
    pub image_variants: Option<ImageVariants>,
}

#[derive(Debug, Serialize)]
pub struct ProductStore {
    pub id: Uuid,
    pub name: String,
    pub logo_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct ProductDto {
    pub id: Uuid,
    pub store: ProductStore,
    pub title: String,
    pub description: String,
    pub price_minor: i64,
    pub currency: String,
    pub images: Vec<ProductImage>,
    pub external_url: String,
    pub stock: Option<i32>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}
