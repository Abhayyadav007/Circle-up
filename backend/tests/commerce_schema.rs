//! Schema guarantees of migrations 0040–0042 (stores, product tags, ads):
//! the database itself refuses states the API must never produce.
//!
//! Run with: `cargo test --test commerce_schema`

mod common;

use common::harness::E2e;
use sqlx::PgPool;
use uuid::Uuid;

async fn user(db: &PgPool) -> Uuid {
    let name = E2e::username("s");
    sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash) VALUES ($1, $1 || '@x.test', 'x') RETURNING id",
    )
    .bind(name)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn store(db: &PgPool, owner: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO stores (owner_id, name) VALUES ($1, 'Shop') RETURNING id")
        .bind(owner)
        .fetch_one(db)
        .await
        .unwrap()
}

async fn product(db: &PgPool, store: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO products (store_id, title, price_minor, external_url)
         VALUES ($1, 'Mug', 49900, 'https://shop.example.test/mug') RETURNING id",
    )
    .bind(store)
    .fetch_one(db)
    .await
    .unwrap()
}

async fn post(db: &PgPool, owner: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO posts (author_id, image_key) VALUES ($1, 'posts/x.jpg') RETURNING id",
    )
    .bind(owner)
    .fetch_one(db)
    .await
    .unwrap()
}

#[tokio::test]
async fn commerce_schema_enforces_invariants() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let db = &e.pool;
    let owner = user(db).await;
    let s = store(db, owner).await;
    let p = product(db, s).await;
    let post_id = post(db, owner).await;

    // Products: defaults and bounds.
    let currency: String = sqlx::query_scalar("SELECT currency FROM products WHERE id = $1")
        .bind(p)
        .fetch_one(db)
        .await
        .unwrap();
    assert_eq!(currency, "INR");
    for bad in [
        "INSERT INTO products (store_id, title, price_minor, external_url) VALUES ($1, 'x', -1, 'https://a.test')",
        "INSERT INTO products (store_id, title, price_minor, external_url, currency) VALUES ($1, 'x', 1, 'https://a.test', 'inr')",
        "INSERT INTO products (store_id, title, price_minor, external_url) VALUES ($1, '', 1, 'https://a.test')",
    ] {
        assert!(sqlx::query(bad).bind(s).execute(db).await.is_err(), "{bad}");
    }

    // Tags: exactly one target, timecode only for videos, unique per content.
    assert!(
        sqlx::query("INSERT INTO product_tags (product_id) VALUES ($1)")
            .bind(p)
            .execute(db)
            .await
            .is_err()
    );
    assert!(sqlx::query(
        "INSERT INTO product_tags (product_id, post_id, timecode_ms) VALUES ($1, $2, 10)"
    )
    .bind(p)
    .bind(post_id)
    .execute(db)
    .await
    .is_err());
    sqlx::query("INSERT INTO product_tags (product_id, post_id) VALUES ($1, $2)")
        .bind(p)
        .bind(post_id)
        .execute(db)
        .await
        .unwrap();
    assert!(
        sqlx::query("INSERT INTO product_tags (product_id, post_id) VALUES ($1, $2)")
            .bind(p)
            .bind(post_id)
            .execute(db)
            .await
            .is_err()
    );

    // Credits can never go negative.
    sqlx::query("INSERT INTO ad_credit_accounts (user_id, balance) VALUES ($1, 5)")
        .bind(owner)
        .execute(db)
        .await
        .unwrap();
    assert!(
        sqlx::query("UPDATE ad_credit_accounts SET balance = balance - 6 WHERE user_id = $1")
            .bind(owner)
            .execute(db)
            .await
            .is_err()
    );

    // Campaign spend never exceeds its total budget; daily <= total.
    let campaign: Uuid = sqlx::query_scalar(
        "INSERT INTO campaigns (store_id, owner_id, name, objective, daily_budget, total_budget, starts_at)
         VALUES ($1, $2, 'c', 'views', 10, 100, now()) RETURNING id",
    )
    .bind(s)
    .bind(owner)
    .fetch_one(db)
    .await
    .unwrap();
    assert!(
        sqlx::query("UPDATE campaigns SET spent_total = 101 WHERE id = $1")
            .bind(campaign)
            .execute(db)
            .await
            .is_err()
    );
    assert!(sqlx::query(
        "INSERT INTO campaigns (store_id, owner_id, name, objective, daily_budget, total_budget, starts_at)
         VALUES ($1, $2, 'c', 'views', 200, 100, now())"
    )
    .bind(s)
    .bind(owner)
    .execute(db)
    .await
    .is_err());

    // One event of each kind per serve.
    let creative: Uuid = sqlx::query_scalar(
        "INSERT INTO creatives (campaign_id, post_id, headline, cta) VALUES ($1, $2, 'Buy', 'shop_now') RETURNING id",
    )
    .bind(campaign)
    .bind(post_id)
    .fetch_one(db)
    .await
    .unwrap();
    let viewer = user(db).await;
    let serve: Uuid = sqlx::query_scalar(
        "INSERT INTO ad_serves (creative_id, campaign_id, viewer_id, placement) VALUES ($1, $2, $3, 'feed') RETURNING id",
    )
    .bind(creative)
    .bind(campaign)
    .bind(viewer)
    .fetch_one(db)
    .await
    .unwrap();
    let event = "INSERT INTO ad_events (serve_id, campaign_id, kind) VALUES ($1, $2, 'impression')";
    sqlx::query(event)
        .bind(serve)
        .bind(campaign)
        .execute(db)
        .await
        .unwrap();
    assert!(sqlx::query(event)
        .bind(serve)
        .bind(campaign)
        .execute(db)
        .await
        .is_err());

    e.finish().await;
}
