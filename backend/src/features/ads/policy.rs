//! Pure rules for ads: prices, budget charging, pacing, delivery status, ad
//! slot, placements and input validation. No I/O; unit-tested directly.
//!
//! Credits are TEST credits (plain integers), never real money.

use chrono::{DateTime, Duration, Timelike, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::core::error::AppError;

pub const NAME_MAX: usize = 80;
pub const HEADLINE_MAX: usize = 90;
pub const KEYWORDS_MAX: usize = 20;
pub const KEYWORD_MAX_CHARS: usize = 40;
/// Largest daily or total budget of one campaign.
pub const MAX_BUDGET: i64 = 10_000_000;
/// Campaigns may be scheduled at most this far ahead.
pub const MAX_START_AHEAD_DAYS: i64 = 365;
/// Active creatives per campaign.
pub const CREATIVES_MAX: usize = 5;
/// Pacing allows this much of the daily budget ahead of the clock.
pub const PACING_SLACK: f64 = 0.25;
pub const PLACEMENTS: [&str; 3] = ["feed", "reels", "videos"];
pub const CTAS: [&str; 4] = ["shop_now", "learn_more", "watch_more", "visit_store"];

fn bad(msg: impl Into<String>) -> AppError {
    AppError::bad_request(msg)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Objective {
    Views,
    Clicks,
}

impl Objective {
    pub fn parse(raw: &str) -> Result<Self, AppError> {
        match raw {
            "views" => Ok(Self::Views),
            "clicks" => Ok(Self::Clicks),
            _ => Err(bad("objective must be views or clicks")),
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Views => "views",
            Self::Clicks => "clicks",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventKind {
    Impression,
    Click,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Impression => "impression",
            Self::Click => "click",
        }
    }
}

/// Fixed test prices (credits): CPM via `impression`, CPC via `click`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prices {
    pub impression: i64,
    pub click: i64,
}

impl Prices {
    /// What `kind` costs a campaign with `objective` (the other event is free).
    pub fn cost(&self, objective: Objective, kind: EventKind) -> i64 {
        match (objective, kind) {
            (Objective::Views, EventKind::Impression) => self.impression,
            (Objective::Clicks, EventKind::Click) => self.click,
            _ => 0,
        }
    }
    /// Price of the event a campaign is billed for.
    pub fn unit(&self, objective: Objective) -> i64 {
        match objective {
            Objective::Views => self.impression,
            Objective::Clicks => self.click,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    pub daily: i64,
    pub total: i64,
    pub spent_total: i64,
    pub spent_today: i64,
}

impl Budget {
    /// Credits to charge for an event costing `cost`: all of it, or 0 when it
    /// would push today's or the total spend past its budget (never overspend).
    pub fn charge(&self, cost: i64) -> i64 {
        let fits = self.spent_today + cost <= self.daily && self.spent_total + cost <= self.total;
        if fits {
            cost
        } else {
            0
        }
    }
    pub fn can_afford(&self, unit: i64) -> bool {
        self.charge(unit) == unit && unit > 0
    }
}

/// Even pacing: today's spend may reach `daily × min(1, fraction + slack)`
/// before the next unit; the first unit of the day is always allowed.
pub fn pace_allows(daily: i64, spent_today: i64, unit: i64, fraction: f64) -> bool {
    if spent_today == 0 {
        return true;
    }
    let allowance = daily as f64 * (fraction + PACING_SLACK).min(1.0);
    (spent_today + unit) as f64 <= allowance
}

/// Elapsed share of the UTC day at `now`, in `[0, 1)`.
pub fn day_fraction(now: DateTime<Utc>) -> f64 {
    f64::from(now.num_seconds_from_midnight()) / 86_400.0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Delivery {
    Serving,
    Paused,
    Archived,
    Scheduled,
    Ended,
    Exhausted,
    DailyCapReached,
    NoCreatives,
}

#[derive(Debug, Clone)]
pub struct DeliveryFacts {
    pub status: String,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub budget: Budget,
    pub unit_cost: i64,
    pub active_creatives: i64,
    pub now: DateTime<Utc>,
}

/// Why a campaign is or is not delivering, first reason wins.
pub fn delivery_status(f: &DeliveryFacts) -> Delivery {
    let b = &f.budget;
    match f.status.as_str() {
        "archived" => Delivery::Archived,
        "paused" => Delivery::Paused,
        _ if f.ends_at.is_some_and(|e| e <= f.now) => Delivery::Ended,
        _ if f.starts_at > f.now => Delivery::Scheduled,
        _ if b.spent_total + f.unit_cost > b.total => Delivery::Exhausted,
        _ if b.spent_today + f.unit_cost > b.daily => Delivery::DailyCapReached,
        _ if f.active_creatives == 0 => Delivery::NoCreatives,
        _ => Delivery::Serving,
    }
}

/// Index of the sponsored item in a page of `len` organic items.
pub fn ad_slot(len: usize) -> Option<usize> {
    (len > 0).then(|| len.min(3))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Post,
    Reel,
    Video,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    Feed,
    Reels,
    Videos,
}

impl Placement {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Feed => "feed",
            Self::Reels => "reels",
            Self::Videos => "videos",
        }
    }
    pub fn accepts(self, kind: ContentKind) -> bool {
        match self {
            Self::Feed => true,
            Self::Reels => kind == ContentKind::Reel,
            Self::Videos => kind == ContentKind::Video,
        }
    }
}

/// Raw campaign fields from a create request.
#[derive(Debug, Clone, Deserialize)]
pub struct CampaignInput {
    pub name: String,
    pub objective: String,
    pub daily_budget: i64,
    pub total_budget: i64,
    #[serde(default)]
    pub starts_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub ends_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub placements: Option<Vec<String>>,
    #[serde(default)]
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CleanCampaign {
    pub name: String,
    pub objective: Objective,
    pub daily_budget: i64,
    pub total_budget: i64,
    pub starts_at: DateTime<Utc>,
    pub ends_at: Option<DateTime<Utc>>,
    pub placements: Vec<String>,
    pub keywords: Vec<String>,
}

pub fn clean_name(raw: &str) -> Result<String, AppError> {
    let v = raw.trim();
    if v.is_empty() || v.chars().count() > NAME_MAX {
        return Err(bad("name must be 1–80 characters"));
    }
    Ok(v.to_string())
}

pub fn check_daily_budget(daily: i64) -> Result<(), AppError> {
    if !(1..=MAX_BUDGET).contains(&daily) {
        return Err(bad("daily_budget must be between 1 and 10000000 credits"));
    }
    Ok(())
}

impl CampaignInput {
    pub fn validate(self, now: DateTime<Utc>) -> Result<CleanCampaign, AppError> {
        let name = clean_name(&self.name)?;
        let objective = Objective::parse(&self.objective)?;
        check_daily_budget(self.daily_budget)?;
        if !(self.daily_budget..=MAX_BUDGET).contains(&self.total_budget) {
            return Err(bad(
                "total_budget must be at least daily_budget and at most 10000000",
            ));
        }
        let starts_at = self.starts_at.unwrap_or(now);
        if starts_at > now + Duration::days(MAX_START_AHEAD_DAYS) {
            return Err(bad("starts_at is too far ahead"));
        }
        if let Some(end) = self.ends_at {
            if end <= starts_at.max(now) {
                return Err(bad("ends_at must be after starts_at and in the future"));
            }
        }
        let placements = match self.placements {
            None => PLACEMENTS.iter().map(|p| p.to_string()).collect(),
            Some(list) => {
                if list.is_empty() || list.iter().any(|p| !PLACEMENTS.contains(&p.as_str())) {
                    return Err(bad(
                        "placements must be a non-empty subset of feed, reels, videos",
                    ));
                }
                let mut out: Vec<String> = Vec::new();
                for p in list {
                    if !out.contains(&p) {
                        out.push(p);
                    }
                }
                out
            }
        };
        if self.keywords.len() > KEYWORDS_MAX {
            return Err(bad("at most 20 keywords"));
        }
        let mut keywords: Vec<String> = Vec::new();
        for k in &self.keywords {
            let k = k.trim().to_lowercase();
            if k.is_empty() || k.chars().count() > KEYWORD_MAX_CHARS {
                return Err(bad("keywords must be 1–40 characters"));
            }
            if !keywords.contains(&k) {
                keywords.push(k);
            }
        }
        Ok(CleanCampaign {
            name,
            objective,
            daily_budget: self.daily_budget,
            total_budget: self.total_budget,
            starts_at,
            ends_at: self.ends_at,
            placements,
            keywords,
        })
    }
}

/// Raw creative fields: promote exactly one of the owner's videos/reels/posts.
#[derive(Debug, Clone, Deserialize)]
pub struct CreativeInput {
    #[serde(default)]
    pub video_id: Option<Uuid>,
    #[serde(default)]
    pub post_id: Option<Uuid>,
    pub headline: String,
    pub cta: String,
    #[serde(default)]
    pub product_id: Option<Uuid>,
}

impl CreativeInput {
    pub fn validate(mut self) -> Result<Self, AppError> {
        if self.video_id.is_some() == self.post_id.is_some() {
            return Err(bad("a creative promotes exactly one video_id or post_id"));
        }
        let headline = self.headline.trim();
        if headline.is_empty() || headline.chars().count() > HEADLINE_MAX {
            return Err(bad("headline must be 1–90 characters"));
        }
        if !CTAS.contains(&self.cta.as_str()) {
            return Err(bad(
                "cta must be one of shop_now, learn_more, watch_more, visit_store",
            ));
        }
        self.headline = headline.to_string();
        Ok(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone, Utc};

    const PRICES: Prices = Prices {
        impression: 1,
        click: 10,
    };

    #[test]
    fn views_campaigns_pay_per_impression_and_clicks_campaigns_per_click() {
        assert_eq!(PRICES.cost(Objective::Views, EventKind::Impression), 1);
        assert_eq!(PRICES.cost(Objective::Views, EventKind::Click), 0);
        assert_eq!(PRICES.cost(Objective::Clicks, EventKind::Impression), 0);
        assert_eq!(PRICES.cost(Objective::Clicks, EventKind::Click), 10);
    }

    #[test]
    fn unit_cost_is_the_price_of_the_billed_event() {
        assert_eq!(PRICES.unit(Objective::Views), 1);
        assert_eq!(PRICES.unit(Objective::Clicks), 10);
    }

    #[test]
    fn charge_is_zero_when_it_would_exceed_a_budget() {
        let b = Budget {
            daily: 10,
            total: 100,
            spent_total: 50,
            spent_today: 5,
        };
        assert_eq!(b.charge(5), 5);
        assert_eq!(b.charge(6), 0, "today would reach 11 > 10");
        let nearly_spent = Budget {
            daily: 10,
            total: 100,
            spent_total: 99,
            spent_today: 0,
        };
        assert_eq!(nearly_spent.charge(2), 0, "total would reach 101 > 100");
        assert_eq!(nearly_spent.charge(1), 1);
    }

    #[test]
    fn pacing_spreads_the_daily_budget_over_the_day() {
        // At 06:00 UTC (25% of the day) + 25% slack, up to half may be spent.
        assert!(pace_allows(1_000, 499, 1, 0.25));
        assert!(!pace_allows(1_000, 500, 1, 0.25));
        // Late in the day the full budget is available.
        assert!(pace_allows(1_000, 998, 1, 0.99));
        assert!(!pace_allows(1_000, 1_000, 1, 0.99));
    }

    #[test]
    fn pacing_always_allows_the_first_unit_of_the_day() {
        assert!(pace_allows(10, 0, 10, 0.0));
        assert!(!pace_allows(10, 1, 10, 0.0));
    }

    #[test]
    fn day_fraction_is_measured_in_utc() {
        let noon = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        assert!((day_fraction(noon) - 0.5).abs() < 1e-9);
        assert_eq!(day_fraction(noon - Duration::hours(12)), 0.0);
    }

    fn facts() -> DeliveryFacts {
        let now = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
        DeliveryFacts {
            status: "active".into(),
            starts_at: now - Duration::days(1),
            ends_at: Some(now + Duration::days(1)),
            budget: Budget {
                daily: 10,
                total: 100,
                spent_total: 0,
                spent_today: 0,
            },
            unit_cost: 1,
            active_creatives: 1,
            now,
        }
    }

    #[test]
    fn delivery_status_explains_why_a_campaign_is_or_is_not_serving() {
        assert_eq!(delivery_status(&facts()), Delivery::Serving);
        let mut f = facts();
        f.status = "paused".into();
        assert_eq!(delivery_status(&f), Delivery::Paused);
        let mut f = facts();
        f.status = "archived".into();
        assert_eq!(delivery_status(&f), Delivery::Archived);
        let mut f = facts();
        f.starts_at = f.now + Duration::hours(1);
        assert_eq!(delivery_status(&f), Delivery::Scheduled);
        let mut f = facts();
        f.ends_at = Some(f.now);
        assert_eq!(delivery_status(&f), Delivery::Ended);
        let mut f = facts();
        f.budget.spent_total = 100;
        assert_eq!(delivery_status(&f), Delivery::Exhausted);
        let mut f = facts();
        f.budget.spent_today = 10;
        assert_eq!(delivery_status(&f), Delivery::DailyCapReached);
        let mut f = facts();
        f.active_creatives = 0;
        assert_eq!(delivery_status(&f), Delivery::NoCreatives);
    }

    #[test]
    fn delivery_status_serializes_as_snake_case() {
        assert_eq!(
            serde_json::to_value(Delivery::DailyCapReached).unwrap(),
            "daily_cap_reached"
        );
    }

    #[test]
    fn ad_goes_in_slot_three_or_at_the_end_of_a_short_page() {
        assert_eq!(ad_slot(0), None);
        assert_eq!(ad_slot(1), Some(1));
        assert_eq!(ad_slot(3), Some(3));
        assert_eq!(ad_slot(20), Some(3));
    }

    #[test]
    fn placements_accept_matching_content() {
        use ContentKind::*;
        assert!(
            Placement::Feed.accepts(Post)
                && Placement::Feed.accepts(Reel)
                && Placement::Feed.accepts(Video)
        );
        assert!(
            Placement::Reels.accepts(Reel)
                && !Placement::Reels.accepts(Video)
                && !Placement::Reels.accepts(Post)
        );
        assert!(Placement::Videos.accepts(Video) && !Placement::Videos.accepts(Reel));
    }

    #[test]
    fn campaign_input_is_validated() {
        let now = Utc::now();
        let ok = CampaignInput {
            name: " Diwali sale ".into(),
            objective: "clicks".into(),
            daily_budget: 100,
            total_budget: 1_000,
            starts_at: None,
            ends_at: Some(now + Duration::days(7)),
            placements: None,
            keywords: vec![" Chai ".into(), "chai".into(), "TEA".into()],
        };
        let clean = ok.clone().validate(now).unwrap();
        assert_eq!(clean.name, "Diwali sale");
        assert_eq!(clean.objective, Objective::Clicks);
        assert_eq!(clean.starts_at, now);
        assert_eq!(clean.placements, vec!["feed", "reels", "videos"]);
        assert_eq!(
            clean.keywords,
            vec!["chai", "tea"],
            "trimmed, lowercased, deduped"
        );

        type Mutate<'a> = Box<dyn Fn(&mut CampaignInput) + 'a>;
        let bad: Vec<Mutate> = vec![
            Box::new(|c| c.name = "  ".into()),
            Box::new(|c| c.name = "n".repeat(81)),
            Box::new(|c| c.objective = "installs".into()),
            Box::new(|c| c.daily_budget = 0),
            Box::new(|c| c.total_budget = 50),
            Box::new(|c| c.total_budget = MAX_BUDGET + 1),
            Box::new(|c| c.ends_at = Some(now - Duration::days(1))),
            Box::new(|c| c.starts_at = Some(now + Duration::days(400))),
            Box::new(|c| c.placements = Some(vec![])),
            Box::new(|c| c.placements = Some(vec!["stories".into()])),
            Box::new(|c| c.keywords = (0..21).map(|i| format!("k{i}")).collect()),
            Box::new(|c| c.keywords = vec!["k".repeat(41)]),
        ];
        for (i, mutate) in bad.iter().enumerate() {
            let mut c = ok.clone();
            mutate(&mut c);
            assert!(c.validate(now).is_err(), "case {i}");
        }
    }

    #[test]
    fn creative_input_is_validated() {
        let id = uuid::Uuid::from_u128(1);
        let ok = CreativeInput {
            video_id: Some(id),
            post_id: None,
            headline: " Shop now ".into(),
            cta: "shop_now".into(),
            product_id: None,
        };
        assert_eq!(ok.clone().validate().unwrap().headline, "Shop now");
        let mut both = ok.clone();
        both.post_id = Some(id);
        assert!(both.validate().is_err());
        let mut neither = ok.clone();
        neither.video_id = None;
        assert!(neither.validate().is_err());
        let mut cta = ok.clone();
        cta.cta = "buy_crypto".into();
        assert!(cta.validate().is_err());
        let mut long = ok;
        long.headline = "h".repeat(91);
        assert!(long.validate().is_err());
    }
}
