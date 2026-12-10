//! Ad serving and event tracking.
//!
//! Serving (`/feed`, `/reels`, `/videos`): for a signed-in viewer, pick at
//! most one eligible creative per page, record an `ad_serves` row, and insert
//! the promoted card at [`policy::ad_slot`] with a `sponsored` block.
//! Eligibility is a single SQL query (status, schedule, store active, owner
//! excluded, placement, content still listed, budget headroom, frequency cap,
//! keywords); pacing and the final choice are applied in Rust.
//!
//! Serving is best effort: any error is logged and the page goes out without
//! an ad. Known soft spot: two simultaneous page loads by one viewer can both
//! pass the frequency cap (cap + 1 at worst); spend is never affected.
//!
//! Events: only the served viewer, within `event_window_secs`, once per kind
//! per serve. A click also records a missing impression. The campaign row is
//! locked while charging, so concurrent events can never overspend; an event
//! that does not fit the remaining budget is recorded with cost 0.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::state::AppState;
use crate::features::feed::dto::FeedItem;
use crate::features::videos::dto::VideoDto;
use crate::features::videos::repository::{visible_to, Scope};

use super::config::AdsConfig;
use super::dto::{Destination, EventDto, SponsorProduct, SponsorStore, SponsoredInfo, WithSponsor};
use super::policy::{self as p, Budget, EventKind, Objective, Placement};

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Candidate {
    pub campaign_id: Uuid,
    pub objective: String,
    pub daily_budget: i64,
    pub spent_today: i64,
    pub creative_id: Uuid,
    pub video_id: Option<Uuid>,
    pub post_id: Option<Uuid>,
    pub headline: String,
    pub cta: String,
    pub store_id: Uuid,
    pub store_name: String,
    pub store_logo_key: Option<String>,
    pub product_id: Option<Uuid>,
    pub product_title: Option<String>,
    pub product_price: Option<i64>,
    pub product_currency: Option<String>,
    pub product_url: Option<String>,
}

/// Eligible creatives for `viewer` on `placement`, least-spent campaigns
/// (share of today's budget) first. `exclude` = content already on the page.
pub async fn candidates(
    pool: &PgPool,
    cfg: &AdsConfig,
    viewer: Uuid,
    placement: Placement,
    exclude: &[Uuid],
) -> Result<Vec<Candidate>, AppError> {
    let listed = visible_to("v", "$1", Scope::Listed);
    let sql = format!(
        r#"
        WITH interest AS (
            SELECT COALESCE(string_agg(t, ' '), '') AS text FROM (
                (SELECT lower(v.title) AS t FROM likes l JOIN videos v ON v.id = l.video_id
                  WHERE l.user_id = $1 AND l.created_at > now() - interval '30 days')
                UNION ALL
                (SELECT lower(po.caption) FROM likes l JOIN posts po ON po.id = l.post_id
                  WHERE l.user_id = $1 AND l.created_at > now() - interval '30 days')
                UNION ALL
                (SELECT lower(v.title) FROM video_views vv JOIN videos v ON v.id = vv.video_id
                  WHERE vv.viewer_id = $1 AND vv.created_at > now() - interval '30 days')
                LIMIT 300
            ) x
        )
        SELECT c.id AS campaign_id, c.objective, c.daily_budget,
               COALESCE(d.spend, 0) AS spent_today,
               cr.id AS creative_id, cr.video_id, cr.post_id, cr.headline, cr.cta,
               s.id AS store_id, s.name AS store_name, s.logo_key AS store_logo_key,
               pr.id AS product_id, pr.title AS product_title, pr.price_minor AS product_price,
               pr.currency AS product_currency, pr.external_url AS product_url
          FROM campaigns c
          JOIN stores s ON s.id = c.store_id AND s.status = 'active'
          JOIN creatives cr ON cr.campaign_id = c.id AND cr.active
          LEFT JOIN videos v ON v.id = cr.video_id
          LEFT JOIN posts po ON po.id = cr.post_id
          LEFT JOIN products pr ON pr.id = cr.product_id AND pr.active
          LEFT JOIN campaign_daily_stats d
                 ON d.campaign_id = c.id AND d.day = (now() AT TIME ZONE 'UTC')::date
         CROSS JOIN interest i
         WHERE c.status = 'active'
           AND c.starts_at <= now() AND (c.ends_at IS NULL OR c.ends_at > now())
           AND c.owner_id <> $1
           AND $2 = ANY(c.placements)
           AND CASE $2
                 WHEN 'feed' THEN po.id IS NOT NULL OR (v.id IS NOT NULL AND {listed})
                 WHEN 'reels' THEN v.kind = 'reel' AND {listed}
                 ELSE v.kind = 'video' AND {listed}
               END
           AND NOT (COALESCE(cr.video_id, cr.post_id) = ANY($6))
           AND c.spent_total + (CASE c.objective WHEN 'views' THEN $3 ELSE $4 END) <= c.total_budget
           AND COALESCE(d.spend, 0) + (CASE c.objective WHEN 'views' THEN $3 ELSE $4 END) <= c.daily_budget
           AND (SELECT count(*) FROM ad_serves sv
                 WHERE sv.viewer_id = $1 AND sv.campaign_id = c.id
                   AND sv.created_at > now() - interval '24 hours') < $5
           AND (cardinality(c.keywords) = 0
                OR EXISTS (SELECT 1 FROM unnest(c.keywords) k WHERE strpos(i.text, k) > 0))
         ORDER BY COALESCE(d.spend, 0)::float8 / c.daily_budget, random()
         LIMIT 20"#
    );
    Ok(sqlx::query_as::<_, Candidate>(&sql)
        .bind(viewer)
        .bind(placement.as_str())
        .bind(cfg.prices.impression)
        .bind(cfg.prices.click)
        .bind(cfg.frequency_cap)
        .bind(exclude)
        .fetch_all(pool)
        .await?)
}

/// First candidate that pacing allows (candidates arrive least-spent first).
pub fn choose(cands: Vec<Candidate>, cfg: &AdsConfig, now: DateTime<Utc>) -> Option<Candidate> {
    let fraction = cfg
        .day_fraction_override
        .unwrap_or_else(|| p::day_fraction(now));
    cands.into_iter().find(|c| {
        let objective = Objective::parse(&c.objective).unwrap_or(Objective::Views);
        !cfg.pacing
            || p::pace_allows(
                c.daily_budget,
                c.spent_today,
                cfg.prices.unit(objective),
                fraction,
            )
    })
}

async fn record_serve(
    pool: &PgPool,
    c: &Candidate,
    viewer: Uuid,
    placement: Placement,
) -> Result<Uuid, AppError> {
    Ok(sqlx::query_scalar(
        r#"INSERT INTO ad_serves (creative_id, campaign_id, viewer_id, placement)
           VALUES ($1, $2, $3, $4) RETURNING id"#,
    )
    .bind(c.creative_id)
    .bind(c.campaign_id)
    .bind(viewer)
    .bind(placement.as_str())
    .fetch_one(pool)
    .await?)
}

fn info(state: &AppState, c: Candidate, serve_id: Uuid) -> SponsoredInfo {
    let product = match (
        c.product_id,
        c.product_title,
        c.product_price,
        c.product_currency,
        c.product_url,
    ) {
        (Some(id), Some(title), Some(price_minor), Some(currency), Some(external_url)) => {
            Some(SponsorProduct {
                id,
                title,
                price_minor,
                currency,
                external_url,
            })
        }
        _ => None,
    };
    SponsoredInfo {
        label: "Sponsored",
        serve_id,
        campaign_id: c.campaign_id,
        creative_id: c.creative_id,
        headline: c.headline,
        cta: c.cta,
        store: SponsorStore {
            id: c.store_id,
            name: c.store_name,
            logo_url: c
                .store_logo_key
                .as_deref()
                .map(|k| state.storage().get_url(k)),
        },
        product,
    }
}

/// Picks a creative and loads its card with `load`; records the serve only
/// when the card loaded. Errors are logged, never returned.
async fn sponsor<T, F, Fut>(
    state: &AppState,
    viewer: Option<Uuid>,
    placement: Placement,
    page_ids: &[Uuid],
    load: F,
) -> Option<WithSponsor<T>>
where
    F: FnOnce(Candidate) -> Fut,
    Fut: std::future::Future<Output = Result<Option<T>, AppError>>,
{
    let viewer = viewer?;
    p::ad_slot(page_ids.len())?;
    let cfg = &state.config().ads;
    let result: Result<Option<WithSponsor<T>>, AppError> = async {
        let cands = candidates(state.db(), cfg, viewer, placement, page_ids).await?;
        let Some(pick) = choose(cands, cfg, Utc::now()) else {
            return Ok(None);
        };
        let Some(card) = load(pick.clone()).await? else {
            return Ok(None);
        };
        let serve = record_serve(state.db(), &pick, viewer, placement).await?;
        Ok(Some(WithSponsor {
            item: card,
            sponsored: Some(info(state, pick, serve)),
        }))
    }
    .await;
    result.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "ad serving failed; page served without an ad");
        None
    })
}

/// Sponsored video/reel card for `/reels` or `/videos`.
pub async fn video_ad(
    state: &AppState,
    viewer: Option<Uuid>,
    placement: Placement,
    page_ids: &[Uuid],
) -> Option<WithSponsor<VideoDto>> {
    sponsor(state, viewer, placement, page_ids, |c| async move {
        let Some(id) = c.video_id else {
            return Ok(None);
        };
        let rows =
            crate::features::video_feeds::repository::listed_by_ids(state.db(), viewer, &[id])
                .await?;
        Ok(rows
            .into_iter()
            .next()
            .map(|r| crate::features::videos::handlers::view(state, r)))
    })
    .await
}

/// Sponsored post or video card for the home feed.
pub async fn feed_ad(
    state: &AppState,
    viewer: Option<Uuid>,
    page_ids: &[Uuid],
) -> Option<WithSponsor<FeedItem>> {
    sponsor(state, viewer, Placement::Feed, page_ids, |c| async move {
        if let Some(id) = c.post_id {
            let rows =
                crate::features::feed::repository::posts_by_ids(state.db(), viewer, &[id]).await?;
            return Ok(rows
                .into_iter()
                .next()
                .map(|r| FeedItem::post(crate::features::posts::handlers::view(state, r))));
        }
        let Some(id) = c.video_id else {
            return Ok(None);
        };
        let rows =
            crate::features::video_feeds::repository::listed_by_ids(state.db(), viewer, &[id])
                .await?;
        Ok(rows
            .into_iter()
            .next()
            .map(|r| FeedItem::Video(crate::features::videos::handlers::view(state, r))))
    })
    .await
}

/// Wraps organic `items` and inserts `ad` at the ad slot.
pub fn mix<T>(items: Vec<T>, ad: Option<WithSponsor<T>>) -> Vec<WithSponsor<T>> {
    let slot = p::ad_slot(items.len());
    let mut out: Vec<WithSponsor<T>> = items.into_iter().map(WithSponsor::organic).collect();
    if let (Some(slot), Some(ad)) = (slot, ad) {
        out.insert(slot, ad);
    }
    out
}

// --------------------------------------------------------------- events --

pub async fn record_event(
    pool: &PgPool,
    cfg: &AdsConfig,
    viewer: Uuid,
    serve: Uuid,
    kind: EventKind,
    now: DateTime<Utc>,
) -> Result<EventDto, AppError> {
    let mut tx = pool.begin().await?;
    let row: Option<(Uuid, DateTime<Utc>, Option<Uuid>, Option<String>)> = sqlx::query_as(
        r#"SELECT sv.campaign_id, sv.created_at, pr.id, pr.external_url
             FROM ad_serves sv
             JOIN creatives cr ON cr.id = sv.creative_id
             LEFT JOIN products pr ON pr.id = cr.product_id
            WHERE sv.id = $1 AND sv.viewer_id = $2"#,
    )
    .bind(serve)
    .bind(viewer)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((campaign, served_at, product_id, product_url)) = row else {
        return Err(AppError::NotFound("serve"));
    };
    if served_at < now - Duration::seconds(cfg.event_window_secs) {
        return Err(AppError::Conflict("this ad serve has expired".into()));
    }
    let (objective, daily, total, spent_total, refunded): (String, i64, i64, i64, bool) =
        sqlx::query_as(
            r#"SELECT objective, daily_budget, total_budget, spent_total, refunded
                 FROM campaigns WHERE id = $1 FOR UPDATE"#,
        )
        .bind(campaign)
        .fetch_one(&mut *tx)
        .await?;
    let spent_today: i64 = sqlx::query_scalar(
        r#"SELECT COALESCE((SELECT spend FROM campaign_daily_stats
                             WHERE campaign_id = $1 AND day = (now() AT TIME ZONE 'UTC')::date), 0)"#,
    )
    .bind(campaign)
    .fetch_one(&mut *tx)
    .await?;
    let objective = Objective::parse(&objective).unwrap_or(Objective::Views);
    let mut budget = Budget {
        daily,
        total,
        spent_total,
        spent_today,
    };

    let kinds: &[EventKind] = match kind {
        EventKind::Impression => &[EventKind::Impression],
        EventKind::Click => &[EventKind::Impression, EventKind::Click],
    };
    let mut recorded = false;
    let mut charged = 0;
    for &k in kinds {
        // Archived campaigns were refunded: their escrow is gone, never charge.
        let cost = if refunded {
            0
        } else {
            budget.charge(cfg.prices.cost(objective, k))
        };
        let inserted: Option<Uuid> = sqlx::query_scalar(
            r#"INSERT INTO ad_events (serve_id, campaign_id, kind, cost) VALUES ($1, $2, $3, $4)
               ON CONFLICT (serve_id, kind) DO NOTHING RETURNING id"#,
        )
        .bind(serve)
        .bind(campaign)
        .bind(k.as_str())
        .bind(cost)
        .fetch_optional(&mut *tx)
        .await?;
        if inserted.is_none() {
            continue;
        }
        if cost > 0 {
            sqlx::query("UPDATE campaigns SET spent_total = spent_total + $2 WHERE id = $1")
                .bind(campaign)
                .bind(cost)
                .execute(&mut *tx)
                .await?;
            budget.spent_total += cost;
            budget.spent_today += cost;
        }
        let impression = i64::from(k == EventKind::Impression);
        sqlx::query(
            r#"INSERT INTO campaign_daily_stats (campaign_id, day, impressions, clicks, spend)
               VALUES ($1, (now() AT TIME ZONE 'UTC')::date, $2, $3, $4)
               ON CONFLICT (campaign_id, day) DO UPDATE
                  SET impressions = campaign_daily_stats.impressions + EXCLUDED.impressions,
                      clicks = campaign_daily_stats.clicks + EXCLUDED.clicks,
                      spend = campaign_daily_stats.spend + EXCLUDED.spend"#,
        )
        .bind(campaign)
        .bind(impression)
        .bind(1 - impression)
        .bind(cost)
        .execute(&mut *tx)
        .await?;
        charged += cost;
        if k == kind {
            recorded = true;
        }
    }
    tx.commit().await?;
    let destination = match (kind, product_id, product_url) {
        (EventKind::Click, Some(product_id), Some(url)) => Some(Destination { product_id, url }),
        _ => None,
    };
    Ok(EventDto {
        recorded,
        charged,
        destination,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::ads::policy::Prices;

    fn cand(daily: i64, spent_today: i64) -> Candidate {
        Candidate {
            campaign_id: Uuid::new_v4(),
            objective: "views".into(),
            daily_budget: daily,
            spent_today,
            creative_id: Uuid::new_v4(),
            video_id: Some(Uuid::new_v4()),
            post_id: None,
            headline: "h".into(),
            cta: "shop_now".into(),
            store_id: Uuid::new_v4(),
            store_name: "s".into(),
            store_logo_key: None,
            product_id: None,
            product_title: None,
            product_price: None,
            product_currency: None,
            product_url: None,
        }
    }

    fn cfg(pacing: bool, fraction: f64) -> AdsConfig {
        AdsConfig {
            pacing,
            day_fraction_override: Some(fraction),
            prices: Prices {
                impression: 1,
                click: 10,
            },
            ..AdsConfig::default()
        }
    }

    fn sponsored(n: u8) -> WithSponsor<u8> {
        WithSponsor {
            item: n,
            sponsored: None,
        }
    }

    #[test]
    fn mix_puts_the_ad_at_index_three_or_the_end() {
        let out = mix(vec![1, 2, 3, 4, 5], Some(sponsored(9)));
        let items: Vec<u8> = out.iter().map(|w| w.item).collect();
        assert_eq!(items, vec![1, 2, 3, 9, 4, 5]);
        let out = mix(vec![1, 2], Some(sponsored(9)));
        assert_eq!(
            out.iter().map(|w| w.item).collect::<Vec<_>>(),
            vec![1, 2, 9]
        );
        assert!(mix(Vec::<u8>::new(), Some(sponsored(9))).is_empty());
        assert_eq!(mix(vec![1, 2, 3, 4], None).len(), 4);
    }

    #[test]
    fn choose_skips_campaigns_pacing_holds_back() {
        let held = cand(8, 2);
        let fresh = cand(8, 0);
        let fresh_id = fresh.campaign_id;
        let pick = choose(vec![held.clone(), fresh], &cfg(true, 0.0), Utc::now()).unwrap();
        assert_eq!(pick.campaign_id, fresh_id);
        assert!(choose(vec![held.clone()], &cfg(true, 0.0), Utc::now()).is_none());
        assert!(choose(vec![held.clone()], &cfg(false, 0.0), Utc::now()).is_some());
        assert!(choose(vec![held], &cfg(true, 0.75), Utc::now()).is_some());
    }
}
