//! Request/response shapes for `ads`. Amounts are TEST credits.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::policy::{CampaignInput, CreativeInput, Delivery};

#[derive(Debug, Serialize)]
pub struct PricesDto {
    pub impression: i64,
    pub click: i64,
}

#[derive(Debug, Serialize)]
pub struct CreditsDto {
    pub balance: i64,
    pub granted_total: i64,
    /// Always true: credits are test credits, never real money.
    pub test_mode: bool,
    pub grants_enabled: bool,
    pub prices: PricesDto,
}

#[derive(Debug, Deserialize)]
pub struct GrantRequest {
    pub amount: i64,
}

#[derive(Debug, Deserialize)]
pub struct CreateCampaignRequest {
    pub store_id: Uuid,
    #[serde(flatten)]
    pub campaign: CampaignInput,
    pub creatives: Vec<CreativeInput>,
}

#[derive(Debug, Deserialize)]
pub struct UpdateCampaignRequest {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub daily_budget: Option<i64>,
    #[serde(default)]
    pub ends_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Serialize)]
pub struct CampaignStore {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Serialize)]
pub struct CreativeDto {
    pub id: Uuid,
    /// `video` | `reel` | `post`.
    pub kind: String,
    pub content_id: Uuid,
    pub headline: String,
    pub cta: String,
    pub product_id: Option<Uuid>,
    pub active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Serialize)]
pub struct CampaignDto {
    pub id: Uuid,
    pub store: CampaignStore,
    pub name: String,
    pub objective: String,
    pub daily_budget: i64,
    pub total_budget: i64,
    pub spent_total: i64,
    pub spent_today: i64,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub status: String,
    pub delivery: Delivery,
    pub placements: Vec<String>,
    pub keywords: Vec<String>,
    pub creatives: Vec<CreativeDto>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct StatsParams {
    #[serde(default)]
    pub range: Option<String>,
}

#[derive(Debug, Serialize, sqlx::FromRow)]
pub struct DayStats {
    pub day: chrono::NaiveDate,
    pub impressions: i64,
    pub clicks: i64,
    pub spend: i64,
}

#[derive(Debug, Serialize)]
pub struct StatsTotals {
    pub impressions: i64,
    pub clicks: i64,
    pub spend: i64,
    /// Clicks per impression, 0 when there were no impressions.
    pub ctr: f64,
}

#[derive(Debug, Serialize)]
pub struct CampaignStatsDto {
    pub campaign_id: Uuid,
    pub range: String,
    pub totals: StatsTotals,
    pub days: Vec<DayStats>,
}

// ------------------------------------------------------------- serving --

#[derive(Debug, Serialize)]
pub struct SponsorStore {
    pub id: Uuid,
    pub name: String,
    pub logo_url: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SponsorProduct {
    pub id: Uuid,
    pub title: String,
    pub price_minor: i64,
    pub currency: String,
    pub external_url: String,
}

/// The `sponsored` block on a sponsored card. Post the impression/click to
/// `/ads/serves/{serve_id}/impression|click`.
#[derive(Debug, Serialize)]
pub struct SponsoredInfo {
    /// Always `"Sponsored"`: clients must show it.
    pub label: &'static str,
    pub serve_id: Uuid,
    pub campaign_id: Uuid,
    pub creative_id: Uuid,
    pub headline: String,
    pub cta: String,
    pub store: SponsorStore,
    pub product: Option<SponsorProduct>,
}

/// A list item that may be sponsored. Organic items serialize exactly like
/// `T` (no `sponsored` key), so existing clients are unaffected.
#[derive(Debug, Serialize)]
pub struct WithSponsor<T> {
    #[serde(flatten)]
    pub item: T,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sponsored: Option<SponsoredInfo>,
}

impl<T> WithSponsor<T> {
    pub fn organic(item: T) -> Self {
        Self {
            item,
            sponsored: None,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Destination {
    pub product_id: Uuid,
    pub url: String,
}

#[derive(Debug, Serialize)]
pub struct EventDto {
    /// False when this kind was already recorded for the serve.
    pub recorded: bool,
    /// Test credits charged by this call (0 if free, duplicate or over budget).
    pub charged: i64,
    /// Where a click should go (the creative's product), if any.
    pub destination: Option<Destination>,
}
