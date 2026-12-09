//! Handlers for `stores`.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use uuid::Uuid;

use crate::core::auth::current_user::{CurrentUser, MaybeUser};
use crate::core::error::AppError;
use crate::core::pagination::{Page, PageParams};
use crate::core::state::AppState;
use crate::core::storage::{build_key, PresignedUpload};

use crate::features::posts::dto::ImageVariants;
use crate::features::posts::variants::{self, variant_keys};

use super::dto::{
    CreateProductRequest, CreateStoreRequest, ProductDto, ProductImage, ProductStore, StoreDto,
    StoreOwner, UpdateProductRequest, UpdateStoreRequest, UploadRequest,
};
use super::policy::{self as p, PRODUCT_DESCRIPTION_MAX, STORE_DESCRIPTION_MAX};
use super::repository::{self as repo, NewProduct, ProductPatch, ProductRow, StorePatch, StoreRow};

pub async fn upload_url(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<UploadRequest>,
) -> Result<Json<PresignedUpload>, AppError> {
    let ext = p::image_extension(&body.content_type)?;
    let key = build_key(&format!("stores/{}", user.id), ext);
    Ok(Json(
        state
            .storage()
            .presign_upload(&key, &body.content_type)
            .await?,
    ))
}

// --------------------------------------------------------------- stores --

pub async fn create_store(
    user: CurrentUser,
    State(state): State<AppState>,
    Json(body): Json<CreateStoreRequest>,
) -> Result<(StatusCode, Json<StoreDto>), AppError> {
    let name = p::clean_name(&body.name)?;
    let description = body.description.unwrap_or_default();
    p::check_text("description", &description, STORE_DESCRIPTION_MAX)?;
    if let Some(key) = &body.logo_key {
        p::check_image_key(user.id, key)?;
    }
    let row = repo::create_store(
        state.db(),
        user.id,
        &name,
        description.trim(),
        body.logo_key.as_deref(),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(store_view(&state, row, Some(user.id))),
    ))
}

pub async fn get_store(
    MaybeUser(viewer): MaybeUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<StoreDto>, AppError> {
    let viewer = viewer.map(|v| v.id);
    let row = repo::store_by_id(state.db(), viewer, id)
        .await?
        .ok_or(AppError::NotFound("store"))?;
    Ok(Json(store_view(&state, row, viewer)))
}

pub async fn my_stores(
    user: CurrentUser,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<StoreDto>>, AppError> {
    let limit = params.limit();
    let rows = repo::list_owned(state.db(), user.id, params.decode_cursor()?, limit).await?;
    Ok(Json(store_page(&state, rows, limit, Some(user.id))))
}

pub async fn user_stores(
    MaybeUser(viewer): MaybeUser,
    Path(username): Path<String>,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<StoreDto>>, AppError> {
    let viewer = viewer.map(|v| v.id);
    let limit = params.limit();
    let rows = repo::list_public(
        state.db(),
        viewer,
        &username.to_lowercase(),
        params.decode_cursor()?,
        limit,
    )
    .await?;
    Ok(Json(store_page(&state, rows, limit, viewer)))
}

pub async fn update_store(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateStoreRequest>,
) -> Result<Json<StoreDto>, AppError> {
    let name = body.name.as_deref().map(p::clean_name).transpose()?;
    if let Some(d) = &body.description {
        p::check_text("description", d, STORE_DESCRIPTION_MAX)?;
    }
    if let Some(Some(key)) = &body.logo_key {
        p::check_image_key(user.id, key)?;
    }
    if let Some(s) = &body.status {
        p::check_store_status(s)?;
    }
    let row = repo::update_store(
        state.db(),
        user.id,
        id,
        StorePatch {
            name: name.as_deref(),
            description: body.description.as_deref().map(str::trim),
            logo_key: body.logo_key.as_ref().map(|o| o.as_deref()),
            status: body.status.as_deref(),
        },
    )
    .await?;
    Ok(Json(store_view(&state, row, Some(user.id))))
}

/// DELETE archives (never hard-deletes) so campaign escrow stays refundable.
pub async fn archive_store(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    let mut tx = state.db().begin().await?;
    if !repo::archive_store_tx(&mut tx, user.id, id).await? {
        return Err(AppError::NotFound("store"));
    }
    crate::features::ads::repository::archive_store_campaigns_tx(&mut tx, user.id, id).await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------- products --

pub async fn create_product(
    user: CurrentUser,
    Path(store_id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<CreateProductRequest>,
) -> Result<(StatusCode, Json<ProductDto>), AppError> {
    let title = p::clean_title(&body.title)?;
    let description = body.description.unwrap_or_default();
    p::check_text("description", &description, PRODUCT_DESCRIPTION_MAX)?;
    p::check_price(body.price_minor)?;
    let currency = p::clean_currency(body.currency.as_deref())?;
    p::check_image_keys(user.id, &body.image_keys)?;
    let url = body.external_url.trim();
    p::check_url(url)?;
    p::check_stock(body.stock)?;

    let row = repo::create_product(
        state.db(),
        user.id,
        store_id,
        NewProduct {
            title: &title,
            description: description.trim(),
            price_minor: body.price_minor,
            currency: &currency,
            image_keys: &body.image_keys,
            external_url: url,
            stock: body.stock,
            active: body.active.unwrap_or(true),
        },
    )
    .await?;
    let row = with_variants(&state, row).await?;
    Ok((StatusCode::CREATED, Json(product_view(&state, row))))
}

pub async fn list_products(
    MaybeUser(viewer): MaybeUser,
    Path(store_id): Path<Uuid>,
    Query(params): Query<PageParams>,
    State(state): State<AppState>,
) -> Result<Json<Page<ProductDto>>, AppError> {
    let viewer = viewer.map(|v| v.id);
    repo::store_by_id(state.db(), viewer, store_id)
        .await?
        .ok_or(AppError::NotFound("store"))?;
    let limit = params.limit();
    let rows =
        repo::list_products(state.db(), viewer, store_id, params.decode_cursor()?, limit).await?;
    let page = Page::build(rows, limit, ProductRow::cursor);
    Ok(Json(Page {
        items: page
            .items
            .into_iter()
            .map(|r| product_view(&state, r))
            .collect(),
        next_cursor: page.next_cursor,
    }))
}

pub async fn get_product(
    MaybeUser(viewer): MaybeUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<Json<ProductDto>, AppError> {
    let row = repo::product_by_id(state.db(), viewer.map(|v| v.id), id)
        .await?
        .ok_or(AppError::NotFound("product"))?;
    Ok(Json(product_view(&state, row)))
}

pub async fn update_product(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
    Json(body): Json<UpdateProductRequest>,
) -> Result<Json<ProductDto>, AppError> {
    let title = body.title.as_deref().map(p::clean_title).transpose()?;
    if let Some(d) = &body.description {
        p::check_text("description", d, PRODUCT_DESCRIPTION_MAX)?;
    }
    if let Some(price) = body.price_minor {
        p::check_price(price)?;
    }
    let currency = body
        .currency
        .as_deref()
        .map(|c| p::clean_currency(Some(c)))
        .transpose()?;
    if let Some(keys) = &body.image_keys {
        p::check_image_keys(user.id, keys)?;
    }
    let url = body.external_url.as_deref().map(str::trim);
    if let Some(u) = url {
        p::check_url(u)?;
    }
    if let Some(stock) = body.stock {
        p::check_stock(stock)?;
    }
    let row = repo::update_product(
        state.db(),
        user.id,
        id,
        ProductPatch {
            title: title.as_deref(),
            description: body.description.as_deref().map(str::trim),
            price_minor: body.price_minor,
            currency: currency.as_deref(),
            image_keys: body.image_keys.as_deref(),
            external_url: url,
            stock: body.stock,
            active: body.active,
        },
    )
    .await?;
    let row = with_variants(&state, row).await?;
    Ok(Json(product_view(&state, row)))
}

pub async fn delete_product(
    user: CurrentUser,
    Path(id): Path<Uuid>,
    State(state): State<AppState>,
) -> Result<StatusCode, AppError> {
    if repo::delete_product(state.db(), user.id, id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound("product"))
    }
}

/// Best-effort: render variants for images that lack them and record which
/// originals have them. Failures (e.g. a key never uploaded) only log; the
/// product keeps working with its original images.
async fn with_variants(state: &AppState, row: ProductRow) -> Result<ProductRow, AppError> {
    let missing: Vec<&String> = row
        .image_keys
        .iter()
        .filter(|k| !row.variant_ready.contains(k))
        .collect();
    if missing.is_empty() && row.variant_ready.iter().all(|k| row.image_keys.contains(k)) {
        return Ok(row);
    }
    let mut ready: Vec<String> = row
        .variant_ready
        .iter()
        .filter(|k| row.image_keys.contains(k))
        .cloned()
        .collect();
    for key in missing {
        match variants::generate(state.storage().as_ref(), key).await {
            Ok(_) => ready.push(key.clone()),
            Err(err) => {
                tracing::warn!(product_id = %row.id, %key, %err, "product image variants not generated")
            }
        }
    }
    repo::set_variant_ready(state.db(), row.id, &ready).await?;
    Ok(ProductRow {
        variant_ready: ready,
        ..row
    })
}

// -------------------------------------------------------------- mapping --

fn store_page(
    state: &AppState,
    rows: Vec<StoreRow>,
    limit: i64,
    viewer: Option<Uuid>,
) -> Page<StoreDto> {
    let page = Page::build(rows, limit, StoreRow::cursor);
    Page {
        items: page
            .items
            .into_iter()
            .map(|r| store_view(state, r, viewer))
            .collect(),
        next_cursor: page.next_cursor,
    }
}

pub(crate) fn store_view(state: &AppState, row: StoreRow, viewer: Option<Uuid>) -> StoreDto {
    StoreDto {
        id: row.id,
        is_owner: viewer == Some(row.owner_id),
        owner: StoreOwner {
            id: row.owner_id,
            username: row.owner_username,
            display_name: row.owner_display_name,
        },
        name: row.name,
        description: row.description,
        logo_url: row.logo_key.as_deref().map(|k| state.storage().get_url(k)),
        logo_key: row.logo_key,
        status: row.status,
        product_count: row.product_count,
        created_at: row.created_at,
    }
}

pub(crate) fn product_view(state: &AppState, row: ProductRow) -> ProductDto {
    let storage = state.storage();
    ProductDto {
        id: row.id,
        store: ProductStore {
            id: row.store_id,
            name: row.store_name,
            logo_url: row.store_logo_key.as_deref().map(|k| storage.get_url(k)),
        },
        title: row.title,
        description: row.description,
        price_minor: row.price_minor,
        currency: row.currency,
        images: row
            .image_keys
            .into_iter()
            .map(|key| {
                let image_variants = row.variant_ready.contains(&key).then(|| {
                    let v = variant_keys(&key);
                    ImageVariants {
                        thumb_url: storage.get_url(&v.thumb),
                        medium_url: storage.get_url(&v.medium),
                    }
                });
                ProductImage {
                    image_url: storage.get_url(&key),
                    key,
                    image_variants,
                }
            })
            .collect(),
        external_url: row.external_url,
        stock: row.stock,
        active: row.active,
        created_at: row.created_at,
    }
}
