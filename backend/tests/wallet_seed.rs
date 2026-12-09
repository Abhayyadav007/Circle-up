//! The wallet slice's seed data (`wallet::seed`), as used by the `seed` bin:
//! seeded balances, links, superlikes and payouts are real ledger movements
//! that the API reads back, and `purge` removes them so users can be deleted.
//!
//! Run with: `cargo test --test wallet_seed`

mod common;

use circleup_backend::features::wallet::model::ContentType;
use circleup_backend::features::wallet::seed::{self, SeedContent};
use common::harness::E2e;
use common::wallet::*;
use uuid::Uuid;

async fn post(e: &E2e, author: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO posts (author_id, image_key, caption) VALUES ($1, 'posts/x/a.jpg', 'Seeded') RETURNING id")
        .bind(author)
        .fetch_one(&e.pool)
        .await
        .unwrap()
}

async fn count(e: &E2e, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&e.pool).await.unwrap()
}

#[tokio::test]
async fn seeded_wallets_are_real_ledger_movements_the_api_reads_back() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let creator = e.signup(&E2e::username("seedc")).await;
    let fans = [
        e.signup(&E2e::username("seedf")).await,
        e.signup(&E2e::username("seedf")).await,
        e.signup(&E2e::username("seedf")).await,
    ];
    let reel = ready_video(&e.pool, creator.id, "reel", "public", "Seeded reel").await;
    let photo = post(&e, creator.id).await;
    let mut users: Vec<Uuid> = fans.iter().map(|f| f.id).collect();
    users.push(creator.id);
    let content = [
        SeedContent {
            content_type: ContentType::Video,
            id: reel,
            creator: creator.id,
        },
        SeedContent {
            content_type: ContentType::Post,
            id: photo,
            creator: creator.id,
        },
    ];

    let summary = seed::seed(&e.pool, &users, &content).await.unwrap();
    assert_eq!(summary.topups, 4, "every user gets test credits");
    assert_eq!(summary.links, 4, "every user links one mock wallet");
    assert!(summary.superlikes >= 6, "{summary:?}");
    assert_eq!(summary.payouts, 1, "{summary:?}");
    assert_ledger_consistent(&e.pool).await;

    // Nobody superlikes their own content.
    assert_eq!(
        count(
            &e,
            "SELECT count(*) FROM superlikes WHERE sender_id = creator_id"
        )
        .await,
        0
    );

    // Fans see their balance and history through the API.
    let w = e.get_ok("/api/v1/wallet", fans[0].auth()).await;
    let spent: i64 = sqlx::query_scalar(
        "SELECT COALESCE(SUM(amount_minor), 0)::BIGINT FROM superlikes WHERE sender_id = $1",
    )
    .bind(fans[0].id)
    .fetch_one(&e.pool)
    .await
    .unwrap();
    assert!(spent > 0);
    assert_eq!(w["balance_minor"], seed::TOPUP_MINOR - spent, "{w}");
    let links = e.get_ok("/api/v1/wallet/links", fans[0].auth()).await;
    assert_eq!(links["items"].as_array().unwrap().len(), 1, "{links}");

    // The creator sees earnings net of the fee, minus the pending payout.
    let earn = e.get_ok("/api/v1/studio/earnings", creator.auth()).await;
    let gross: i64 = sqlx::query_scalar(
        "SELECT SUM(amount_minor - fee_minor)::BIGINT FROM superlikes WHERE creator_id = $1",
    )
    .bind(creator.id)
    .fetch_one(&e.pool)
    .await
    .unwrap();
    assert_eq!(earn["pending_payout_minor"], seed::PAYOUT_MINOR, "{earn}");
    assert_eq!(earn["balance_minor"], gross - seed::PAYOUT_MINOR, "{earn}");
    let per_content = e
        .get_ok("/api/v1/studio/earnings/content", creator.auth())
        .await;
    assert_eq!(
        per_content["items"].as_array().unwrap().len(),
        2,
        "{per_content}"
    );
    e.finish().await;
}

#[tokio::test]
async fn purge_removes_seeded_money_so_users_can_be_deleted_and_keeps_others() {
    let (e, _) = wallet_e2e(require_ffmpeg!()).await;
    let creator = e.signup(&E2e::username("seedc")).await;
    let fan = e.signup(&E2e::username("seedf")).await;
    let real = e.signup(&E2e::username("real")).await;
    let reel = ready_video(&e.pool, creator.id, "reel", "public", "Seeded reel").await;
    let content = [SeedContent {
        content_type: ContentType::Video,
        id: reel,
        creator: creator.id,
    }];
    seed::seed(&e.pool, &[fan.id, creator.id], &content)
        .await
        .unwrap();
    // A real user's own top-up and superlike on seeded content.
    top_up(&e, &real, 5_000).await;
    let (status, body) = idem_post(
        &e,
        "/api/v1/superlikes",
        &real,
        &key(),
        serde_json::json!({ "content_type": "video", "content_id": reel, "tier": 1 }),
    )
    .await;
    assert_eq!(status, axum::http::StatusCode::CREATED, "{body}");

    // Users with ledger accounts cannot simply be deleted (audit trail).
    let blocked = sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(fan.id)
        .execute(&e.pool)
        .await;
    assert!(
        blocked.is_err(),
        "ledger accounts must protect their owners"
    );

    let removed = seed::purge(&e.pool, &[fan.id, creator.id]).await.unwrap();
    assert!(removed > 0);
    sqlx::query("DELETE FROM users WHERE id = ANY($1)")
        .bind(vec![fan.id, creator.id])
        .execute(&e.pool)
        .await
        .unwrap();
    assert_ledger_consistent(&e.pool).await;
    // The real user's top-up survives; the superlike to a purged creator is
    // undone, so their wallet is whole again.
    assert_eq!(balance(&e, &real).await, 5_000);
    let real_tx = e.get_ok("/api/v1/wallet/transactions", real.auth()).await;
    assert_eq!(real_tx["items"].as_array().unwrap().len(), 1, "{real_tx}");
    // Append-only protection is back on after the purge.
    let tamper = sqlx::query("DELETE FROM ledger_entries")
        .execute(&e.pool)
        .await;
    assert!(tamper.is_err(), "ledger entries must stay append-only");
    // Purging nobody is a no-op.
    assert_eq!(seed::purge(&e.pool, &[]).await.unwrap(), 0);
    e.finish().await;
}
