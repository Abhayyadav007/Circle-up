//! Handlers for `ads`: credits, campaigns and creatives. Every route needs a
//! signed-in user and only ever touches that user's own rows.

use std::collections::HashMap;

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use uuid::Uuid;

use crate::core::auth::current_user::CurrentUser;
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;

use super::dto::{
    CampaignDto, CampaignStatsDto, CampaignStore, CreateCampaignRequest, CreativeDto, CreditsDto,
    EventDto, GrantRequest, PricesDto, StatsParams, StatsTotals, UpdateCampaignRequest,
};
use super::policy::{
    self as p, Budget, CreativeInput, DeliveryFacts, EventKind, Objective, CREATIVES_MAX,
};
use super::repository::{self as repo, CampaignPatch, CampaignRow, CreativeRow};
use super::serving;

// -------------------------------------------------------------- credits --

pub async fn credits(
    user: CurrentUser,
    State(state): State<AppState>,
) -> Result<Json<CreditsDto>, AppError> {
    let (balance, granted_total) = repo::credits(state.db(), user.id).await?;
    Ok(Json(credits_dto(&state, balance, granted_total)))
}

fn credits_dto(state: &AppState, balance: i64, granted_total: i64) -> CreditsDto {
    let ads = &state.config().ads;
    CreditsDto {
        balance,
        granted_total,
        test_mode: true,
        grants_enabled: ads.test_grants,
        prices: PricesDto {
            impression: ads.prices.impression,
            click: ads.prices.click,
        },
    }
}

/// Free TEST credits; only when `ADS_TEST_GRANTS=true`.
pub async fn grant(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<GrantRequest>,
) -> Result<Json<CreditsDto>, AppError> {
    let ads = &state.config().ads;
    if !ads.test_grants {
        return Err(AppError::Forbidden);
    }
    if !(1..=ads.grant_max).contains(&body.amount) {
        return Err(AppError::bad_request(format!(
            "amount must be between 1 and {}",
            ads.grant_max
        )));
    }
    let (balance, granted) =
        repo::grant(state.db(), user.id, body.amount, ads.grant_lifetime_max).await?;
    Ok(Json(credits_dto(&state, balance, granted)))
}

// ------------------------------------------------------------ campaigns --

fn check_creative_count(n: usize) -> Result<(), AppError> {
    if n == 0 || n > CREATIVES_MAX {
        return Err(AppError::bad_request(format!(
            "a campaign needs 1–{CREATIVES_MAX} creatives"
        )));
    }
    Ok(())
}

pub async fn create_campaign(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<CreateCampaignRequest>,
) -> Result<(StatusCode, Json<CampaignDto>), AppError> {
    let clean = body.campaign.validate(Utc::now())?;
    check_creative_count(body.creatives.len())?;
    let creatives = body
        .creatives
        .into_iter()
        .map(CreativeInput::validate)
        .collect::<Result<Vec<_>, _>>()?;
    let id = repo::create_campaign(state.db(), user.id, body.store_id, &clean, &creatives).await?;
    let dto = load(&state, user.id, id).await?;
    Ok((StatusCode::CREATED, Json(dto)))
}

pub async fn list_campaigns(
    user: CurrentUser,
    State(state): State<AppState>,
    Query(page): Query<PageParams>,
) -> Result<Json<Page<CampaignDto>>, AppError> {
    let limit = page.limit();
    let rows =
        repo::list_campaigns(state.db(), user.id, page.decode_cursor()?.as_ref(), limit).await?;
    let page = Page::build(rows, limit, CampaignRow::cursor);
    let items = views(&state, page.items).await?;
    Ok(Json(Page {
        items,
        next_cursor: page.next_cursor,
    }))
}

pub async fn get_campaign(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<CampaignDto>, AppError> {
    Ok(Json(load(&state, user.id, id).await?))
}

pub async fn update_campaign(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateCampaignRequest>,
) -> Result<Json<CampaignDto>, AppError> {
    let name = body.name.as_deref().map(p::clean_name).transpose()?;
    if let Some(s) = body.status.as_deref() {
        if s != "active" && s != "paused" {
            return Err(AppError::bad_request(
                "status must be active or paused (DELETE archives)",
            ));
        }
    }
    if let Some(d) = body.daily_budget {
        p::check_daily_budget(d)?;
    }
    repo::update_campaign(
        state.db(),
        user.id,
        id,
        CampaignPatch {
            name: name.as_deref(),
            status: body.status.as_deref(),
            daily_budget: body.daily_budget,
            ends_at: body.ends_at,
        },
        Utc::now(),
    )
    .await?;
    Ok(Json(load(&state, user.id, id).await?))
}

pub async fn archive_campaign(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    if !repo::archive_campaign(state.db(), user.id, id).await? {
        return Err(AppError::NotFound("campaign"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------ creatives --

pub async fn add_creative(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreativeInput>,
) -> Result<(StatusCode, Json<CreativeDto>), AppError> {
    let input = body.validate()?;
    let row = repo::add_creative(state.db(), user.id, id, &input).await?;
    Ok((StatusCode::CREATED, Json(creative_view(row))))
}

pub async fn deactivate_creative(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    if !repo::deactivate_creative(state.db(), user.id, id).await? {
        return Err(AppError::NotFound("creative"));
    }
    Ok(StatusCode::NO_CONTENT)
}

// ---------------------------------------------------------------- views --

async fn load(state: &AppState, owner: Uuid, id: Uuid) -> Result<CampaignDto, AppError> {
    let row = repo::campaign_by_id(state.db(), owner, id)
        .await?
        .ok_or(AppError::NotFound("campaign"))?;
    Ok(views(state, vec![row]).await?.remove(0))
}

async fn views(state: &AppState, rows: Vec<CampaignRow>) -> Result<Vec<CampaignDto>, AppError> {
    let ids: Vec<Uuid> = rows.iter().map(|r| r.id).collect();
    let mut by_campaign: HashMap<Uuid, Vec<CreativeDto>> = HashMap::new();
    for c in repo::creatives_of(state.db(), &ids).await? {
        by_campaign
            .entry(c.campaign_id)
            .or_default()
            .push(creative_view(c));
    }
    let now = Utc::now();
    let prices = state.config().ads.prices;
    Ok(rows
        .into_iter()
        .map(|r| {
            let objective = Objective::parse(&r.objective).unwrap_or(Objective::Views);
            let delivery = p::delivery_status(&DeliveryFacts {
                status: r.status.clone(),
                starts_at: r.starts_at,
                ends_at: r.ends_at,
                budget: Budget {
                    daily: r.daily_budget,
                    total: r.total_budget,
                    spent_total: r.spent_total,
                    spent_today: r.spent_today,
                },
                unit_cost: prices.unit(objective),
                active_creatives: r.active_creatives,
                now,
            });
            CampaignDto {
                creatives: by_campaign.remove(&r.id).unwrap_or_default(),
                id: r.id,
                store: CampaignStore {
                    id: r.store_id,
                    name: r.store_name,
                },
                name: r.name,
                objective: r.objective,
                daily_budget: r.daily_budget,
                total_budget: r.total_budget,
                spent_total: r.spent_total,
                spent_today: r.spent_today,
                starts_at: r.starts_at,
                ends_at: r.ends_at,
                status: r.status,
                delivery,
                placements: r.placements,
                keywords: r.keywords,
                created_at: r.created_at,
            }
        })
        .collect())
}

fn creative_view(c: CreativeRow) -> CreativeDto {
    let (kind, content_id) = match (c.video_id, c.post_id) {
        (Some(v), _) => (c.video_kind.unwrap_or_else(|| "video".into()), v),
        (None, Some(p)) => ("post".into(), p),
        (None, None) => ("post".into(), Uuid::nil()),
    };
    CreativeDto {
        id: c.id,
        kind,
        content_id,
        headline: c.headline,
        cta: c.cta,
        product_id: c.product_id,
        active: c.active,
        created_at: c.created_at,
    }
}

// ---------------------------------------------------------------- stats --

pub async fn campaign_stats(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    Query(params): Query<StatsParams>,
    State(state): State<AppState>,
) -> Result<Json<CampaignStatsDto>, AppError> {
    let range = params.range.unwrap_or_else(|| "7d".into());
    let days = match range.as_str() {
        "7d" => 7,
        "28d" => 28,
        "90d" => 90,
        _ => return Err(AppError::bad_request("range must be 7d, 28d or 90d")),
    };
    let days_rows = repo::daily_stats(state.db(), user.id, id, days)
        .await?
        .ok_or(AppError::NotFound("campaign"))?;
    let (impressions, clicks, spend) = days_rows.iter().fold((0, 0, 0), |(i, c, s), d| {
        (i + d.impressions, c + d.clicks, s + d.spend)
    });
    let ctr = if impressions > 0 {
        clicks as f64 / impressions as f64
    } else {
        0.0
    };
    Ok(Json(CampaignStatsDto {
        campaign_id: id,
        range,
        totals: StatsTotals {
            impressions,
            clicks,
            spend,
            ctr,
        },
        days: days_rows,
    }))
}

// --------------------------------------------------------------- events --

pub async fn impression(
    user: CurrentUser,
    Path(serve): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<EventDto>, AppError> {
    track(&state, user.id, serve, EventKind::Impression).await
}

pub async fn click(
    user: CurrentUser,
    Path(serve): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<EventDto>, AppError> {
    track(&state, user.id, serve, EventKind::Click).await
}

async fn track(
    state: &AppState,
    viewer: Uuid,
    serve: Uuid,
    kind: EventKind,
) -> Result<Json<EventDto>, AppError> {
    Ok(Json(
        serving::record_event(
            state.db(),
            &state.config().ads,
            viewer,
            serve,
            kind,
            Utc::now(),
        )
        .await?,
    ))
}
