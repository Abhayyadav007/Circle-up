//! Deterministic mock commerce data: stores, products and ad campaigns for
//! the seeded creators.
//!
//! Pure and `std`-only like `catalog.rs`; shared verbatim with the dev
//! seeder (`src/bin/seed.rs` includes it with `#[path]`). Prices are integer
//! minor units (paise); campaign budgets are TEST credits.

#[derive(Debug, Clone, Copy)]
pub struct MockStore {
    pub name: &'static str,
    pub description: &'static str,
    pub products: &'static [MockProduct],
}

#[derive(Debug, Clone, Copy)]
pub struct MockProduct {
    pub title: &'static str,
    pub description: &'static str,
    pub price_minor: i64,
    pub stock: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Promote {
    Reel,
    Post,
}

#[derive(Debug, Clone, Copy)]
pub struct MockCampaign {
    pub name: &'static str,
    pub objective: &'static str,
    pub daily_budget: i64,
    pub total_budget: i64,
    pub headline: &'static str,
    pub cta: &'static str,
    pub keywords: &'static [&'static str],
    pub promote: Promote,
    /// Feature the store's first product on the creative.
    pub with_product: bool,
}

/// Test credits granted to every seeded creator.
pub const CREATOR_CREDITS: i64 = 50_000;

/// Days of campaign stats history to seed (today included).
pub const STATS_DAYS: u32 = 7;

/// Same placeholder target for every product; never a real shop.
pub const PRODUCT_URL_BASE: &str = "https://shop.example.test/p/";

pub const STORES: [MockStore; 3] = [
    MockStore {
        name: "Clay & Kiln",
        description: "Small-batch stoneware thrown in our studio.",
        products: &[
            MockProduct {
                title: "Speckled mug",
                description: "350 ml, dishwasher safe.",
                price_minor: 89_900,
                stock: Some(24),
            },
            MockProduct {
                title: "Pour-over set",
                description: "Dripper and carafe in matte glaze.",
                price_minor: 249_900,
                stock: Some(6),
            },
            MockProduct {
                title: "Bud vase trio",
                description: "Three tiny vases, each one of a kind.",
                price_minor: 129_900,
                stock: None,
            },
        ],
    },
    MockStore {
        name: "Trail Kitchen",
        description: "Camp cooking gear we actually use.",
        products: &[
            MockProduct {
                title: "Titanium spork",
                description: "18 g and nearly indestructible.",
                price_minor: 59_900,
                stock: Some(120),
            },
            MockProduct {
                title: "Spice tin kit",
                description: "Six magnetic tins, refillable.",
                price_minor: 149_900,
                stock: Some(40),
            },
        ],
    },
    MockStore {
        name: "Frame Lab Presets",
        description: "Colour presets and LUTs from our travel films.",
        products: &[
            MockProduct {
                title: "Golden hour LUT pack",
                description: "12 LUTs for warm evening footage.",
                price_minor: 99_900,
                stock: None,
            },
            MockProduct {
                title: "Monsoon preset pack",
                description: "Moody greens and soft contrast.",
                price_minor: 79_900,
                stock: None,
            },
        ],
    },
];

pub const CAMPAIGNS: [MockCampaign; 3] = [
    MockCampaign {
        name: "Mug launch",
        objective: "views",
        daily_budget: 500,
        total_budget: 10_000,
        headline: "Meet the speckled mug",
        cta: "shop_now",
        keywords: &[],
        promote: Promote::Reel,
        with_product: true,
    },
    MockCampaign {
        name: "Camp kitchen clicks",
        objective: "clicks",
        daily_budget: 400,
        total_budget: 8_000,
        headline: "Pack lighter, eat better",
        cta: "learn_more",
        keywords: &["camp", "trail", "cook"],
        promote: Promote::Post,
        with_product: true,
    },
    MockCampaign {
        name: "Preset teaser",
        objective: "views",
        daily_budget: 300,
        total_budget: 3_000,
        headline: "Grade like the pros",
        cta: "watch_more",
        keywords: &[],
        promote: Promote::Reel,
        with_product: false,
    },
];

pub fn product_url(store: usize, product: usize) -> String {
    format!("{PRODUCT_URL_BASE}{store}-{product}")
}

/// Plausible (impressions, clicks) for a campaign on a day, deterministic.
pub fn day_traffic(campaign: usize, days_ago: u32) -> (i64, i64) {
    let seed = (campaign as i64 + 1) * 37 + i64::from(days_ago) * 11;
    let impressions = 40 + seed % 90;
    let clicks = impressions / (8 + (seed % 5));
    (impressions, clicks)
}

/// What a day costs: views campaigns pay per impression, clicks per click,
/// capped by the daily budget.
pub fn day_spend(c: &MockCampaign, traffic: (i64, i64), impression: i64, click: i64) -> i64 {
    let raw = if c.objective == "views" {
        traffic.0 * impression
    } else {
        traffic.1 * click
    };
    raw.min(c.daily_budget)
}
