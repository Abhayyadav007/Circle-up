//! Runs the real `seed` binary against a private schema of the test database
//! (`--schema seed_<random>`, dropped afterwards), and
//! checks the safety switches, the seeded world, and `--reset`.
//!
//! Run with: `cargo test --test e2e_seed`

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::harness::{base_config, Scratch};
use common::{catalog, shop_catalog};
use sqlx::{Executor, PgPool};
use uuid::Uuid;

/// The seed binary. `SEED_BIN` overrides it: with a `CARGO_TARGET_DIR`
/// shared by several worktrees, `debug/seed` can be replaced by another
/// worktree's build mid-test; point `SEED_BIN` at this build's own copy.
fn seed(args: &[&str]) -> Output {
    let bin = std::env::var("SEED_BIN").unwrap_or_else(|_| env!("CARGO_BIN_EXE_seed").into());
    Command::new(bin)
        .args(args)
        .output()
        .expect("run seed binary")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn files_under(dir: &Path) -> usize {
    let mut n = 0;
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        n += if p.is_dir() { files_under(&p) } else { 1 };
    }
    n
}

/// A private schema of the test database for the seeder, dropped afterwards.
struct SeedSchema {
    url: String,
    name: String,
}

impl SeedSchema {
    async fn create() -> Self {
        let url = base_config().database_url;
        let pool = PgPool::connect(&url).await.unwrap();
        let current: String = sqlx::query_scalar("SELECT current_database()")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_ne!(current, "circleup", "never seed the main dev database");
        // Extensions live in `public`; make sure they exist (serialized).
        let mut tx = pool.begin().await.unwrap();
        tx.execute("SELECT pg_advisory_xact_lock(7000001)")
            .await
            .unwrap();
        tx.execute("CREATE EXTENSION IF NOT EXISTS citext SCHEMA public")
            .await
            .unwrap();
        tx.execute("CREATE EXTENSION IF NOT EXISTS pgcrypto SCHEMA public")
            .await
            .unwrap();
        tx.commit().await.unwrap();
        pool.close().await;
        let name = format!("seed_{}", &Uuid::new_v4().simple().to_string()[..12]);
        SeedSchema { url, name }
    }

    /// A pool that sees the seeded schema.
    async fn pool(&self) -> PgPool {
        let schema = self.name.clone();
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(2)
            .after_connect(move |conn, _| {
                let sql = format!("SET search_path TO {schema}, public");
                Box::pin(async move {
                    conn.execute(sql.as_str()).await?;
                    Ok(())
                })
            })
            .connect(&self.url)
            .await
            .unwrap()
    }

    async fn drop(self) {
        let pool = PgPool::connect(&self.url).await.unwrap();
        let _ = pool
            .execute(format!("DROP SCHEMA IF EXISTS {} CASCADE", self.name).as_str())
            .await;
        pool.close().await;
    }
}

/// The seeded pods match `pods_catalog`: owners, admins, channels, chat with
/// mentions, reactions and read cursors.
async fn assert_seeded_pods(pool: &PgPool) {
    use common::pods_catalog::PODS;
    assert_eq!(
        count(pool, "SELECT count(*) FROM pods").await,
        PODS.len() as i64
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM pod_channels").await,
        PODS.iter().map(|p| p.channels.len() as i64).sum::<i64>()
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_members WHERE role = 'owner'"
        )
        .await,
        PODS.len() as i64
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_members WHERE role = 'admin'"
        )
        .await,
        PODS.iter().map(|p| p.admins.len() as i64).sum::<i64>()
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pods WHERE visibility = 'private'"
        )
        .await,
        PODS.iter().filter(|p| p.visibility == "private").count() as i64
    );
    assert!(
        count(
            pool,
            "SELECT count(*) FROM pod_members WHERE role = 'member'"
        )
        .await
            > 0
    );
    // Every non-announcement channel has chat; announcements only from admins.
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_channels c WHERE c.kind = 'text'
               AND NOT EXISTS (SELECT 1 FROM pod_messages m WHERE m.channel_id = c.id)"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_messages m
               JOIN pod_channels c ON c.id = m.channel_id
               JOIN pod_members pm ON pm.pod_id = c.pod_id AND pm.user_id = m.author_id
              WHERE c.kind = 'announcement' AND pm.role = 'member'"
        )
        .await,
        0
    );
    // Authors are members of the pod they wrote in.
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_messages m JOIN pod_channels c ON c.id = m.channel_id
              WHERE NOT EXISTS (SELECT 1 FROM pod_members pm
                                 WHERE pm.pod_id = c.pod_id AND pm.user_id = m.author_id)"
        )
        .await,
        0
    );
    assert!(count(pool, "SELECT count(*) FROM pod_message_mentions").await > 0);
    assert!(count(pool, "SELECT count(*) FROM pod_reactions").await > 0);
    assert!(
        count(
            pool,
            "SELECT count(*) FROM pod_messages WHERE reply_to_id IS NOT NULL"
        )
        .await
            > 0
    );
    assert!(count(pool, "SELECT count(*) FROM pod_read_states").await > 0);
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM pod_messages WHERE created_at > now()"
        )
        .await,
        0
    );
}

async fn count(pool: &PgPool, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(pool).await.unwrap()
}

/// Stores, products, tags, credits and campaigns from `shop_catalog`, with
/// consistent money: balances equal the credit ledger, spend fits budgets.
async fn assert_shop_seeded(pool: &PgPool) {
    let stores = shop_catalog::STORES.len().min(catalog::creators().count());
    assert_eq!(
        count(pool, "SELECT count(*) FROM stores").await,
        stores as i64
    );
    let products: usize = shop_catalog::STORES[..stores]
        .iter()
        .map(|s| s.products.len())
        .sum();
    assert_eq!(
        count(pool, "SELECT count(*) FROM products").await,
        products as i64
    );
    assert_eq!(
        count(
            pool,
            "SELECT count(*) FROM products WHERE cardinality(variant_ready) = 1"
        )
        .await,
        products as i64,
        "product image variants generated"
    );
    assert!(
        count(
            pool,
            "SELECT count(*) FROM product_tags WHERE video_id IS NOT NULL"
        )
        .await
            > 0
    );
    assert!(
        count(
            pool,
            "SELECT count(*) FROM product_tags WHERE post_id IS NOT NULL"
        )
        .await
            > 0
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM campaigns").await,
        shop_catalog::CAMPAIGNS.len().min(stores) as i64
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM creatives").await,
        count(pool, "SELECT count(*) FROM campaigns").await
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM ad_credit_accounts a WHERE a.balance <> (SELECT sum(amount) FROM ad_credit_entries e WHERE e.user_id = a.user_id)").await,
        0,
        "balances match the credit ledger"
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM campaigns c WHERE c.spent_total <> (SELECT COALESCE(sum(spend), 0) FROM campaign_daily_stats d WHERE d.campaign_id = c.id) OR c.spent_total >= c.total_budget").await,
        0,
        "spend matches stats and fits the budget"
    );
    assert_eq!(
        count(pool, "SELECT count(*) FROM campaign_daily_stats WHERE day >= (now() AT TIME ZONE 'UTC')::date").await,
        0,
        "today's budget is left for live serving"
    );
}

#[test]
fn seed_refuses_without_explicit_url_and_yes() {
    let out = seed(&[]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("--database-url"));
    let out = seed(&["--database-url", "postgres://nobody@127.0.0.1:1/none"]);
    assert_eq!(out.status.code(), Some(2), "{}", text(&out));
    assert!(text(&out).contains("--yes"));
}

#[tokio::test]
async fn seed_fills_a_database_and_reset_removes_only_mock_data() {
    let _ffmpeg = require_ffmpeg!();
    let db = SeedSchema::create().await;
    let media = Scratch::new("seed-media");
    let dir = media.path().to_str().unwrap();
    let base = [
        "--database-url",
        db.url.as_str(),
        "--yes",
        "--media-dir",
        dir,
        "--schema",
        db.name.as_str(),
    ];

    let out = seed(&base);
    assert!(out.status.success(), "{}", text(&out));
    assert!(!text(&out).contains(&db.url), "never prints the raw URL");

    let pool = db.pool().await;
    assert_shop_seeded(&pool).await;
    // A real (non-mock) user who must survive every reset.
    sqlx::query("INSERT INTO users (username, email, password_hash) VALUES ('realuser', 'real@example.com', 'x')")
        .execute(&pool)
        .await
        .unwrap();

    let personas = catalog::PERSONAS.len() as i64;
    let creators = catalog::creators().count() as i64;
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE email LIKE '%@mock.circleup.test'"
        )
        .await,
        personas
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos WHERE status = 'ready'").await,
        creators * 4
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos WHERE status <> 'ready'").await,
        0
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos WHERE kind = 'reel'").await,
        creators * 2
    );
    // Media-privacy demo: one unlisted and one private long video, ready
    // (so their signed URLs can be tried), everything else public.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos WHERE visibility = 'unlisted' AND status = 'ready' AND kind = 'video'").await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos WHERE visibility = 'private' AND status = 'ready' AND kind = 'video'").await,
        1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM videos WHERE visibility = 'public'"
        )
        .await,
        creators * 4 - 2
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM posts").await, creators);
    // Seeded posts come with image variants, like posts created via the API.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM posts WHERE image_thumb_key IS NOT NULL AND image_medium_key IS NOT NULL"
        )
        .await,
        creators
    );
    assert_seeded_pods(&pool).await;
    assert!(count(&pool, "SELECT count(*) FROM follows").await > 0);
    // Live: a past stream per creator plus one live now with playable chunks.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM live_streams").await,
        creators + 1
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM live_streams WHERE status = 'live' AND last_seq = 2"
        )
        .await,
        1
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM live_segments").await, 3);
    assert!(count(&pool, "SELECT count(*) FROM live_chat_messages").await > creators * 3);
    assert!(
        std::fs::read_dir(media.path().join("live"))
            .unwrap()
            .count()
            == 1,
        "one live stream has media"
    );
    assert!(count(&pool, "SELECT count(*) FROM likes").await > 0);
    assert!(
        count(
            &pool,
            "SELECT count(*) FROM comments WHERE parent_id IS NOT NULL"
        )
        .await
            > 0
    );
    // Replies are one level deep.
    assert_eq!(
        count(&pool, "SELECT count(*) FROM comments c JOIN comments p ON c.parent_id = p.id WHERE p.parent_id IS NOT NULL").await,
        0
    );
    // 28 distinct UTC days of views, none in the future.
    assert_eq!(
        count(
            &pool,
            "SELECT count(DISTINCT (created_at AT TIME ZONE 'UTC')::date) FROM video_views"
        )
        .await,
        28
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM video_views WHERE created_at > now()"
        )
        .await,
        0
    );
    // Sources were deleted after transcoding; outputs exist on disk.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM videos WHERE source_key IS NOT NULL"
        )
        .await,
        0
    );
    let seeded_files = files_under(media.path());
    assert!(seeded_files > 0);

    // Seeded users can sign in with the mock password.
    let hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE username = 'mock_ava'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(circleup_backend::core::auth::password::verify(catalog::MOCK_PASSWORD, &hash).unwrap());

    // Wallet (TEST MODE): every user topped up and linked a mock wallet,
    // superlikes went to other people's content, one payout is pending, and
    // the ledger balances.
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM topup_intents WHERE status = 'confirmed'"
        )
        .await,
        personas
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM linked_wallets").await,
        personas
    );
    assert!(count(&pool, "SELECT count(*) FROM superlikes").await > 0);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM superlikes WHERE sender_id = creator_id"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM payout_requests WHERE status = 'pending'"
        )
        .await,
        1
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM (SELECT 1 FROM ledger_entries GROUP BY transaction_id HAVING SUM(amount_minor) <> 0) t").await,
        0
    );

    // Seeding twice without --reset refuses.
    let out = seed(&base);
    assert_eq!(out.status.code(), Some(1), "{}", text(&out));
    assert!(text(&out).contains("--reset"), "{}", text(&out));

    // --reset re-seeds to the same shape and leaves the real user alone.
    let mut reset = base.to_vec();
    reset.push("--reset");
    let out = seed(&reset);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE email LIKE '%@mock.circleup.test'"
        )
        .await,
        personas
    );
    assert_eq!(
        count(&pool, "SELECT count(*) FROM videos").await,
        creators * 4
    );
    assert_seeded_pods(&pool).await;
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM users WHERE username = 'realuser'"
        )
        .await,
        1
    );
    assert_eq!(
        files_under(media.path()),
        seeded_files,
        "old files removed, not piled up"
    );

    // --reset-only removes every mock row and file.
    let mut only = base.to_vec();
    only.push("--reset-only");
    let out = seed(&only);
    assert!(out.status.success(), "{}", text(&out));
    assert_eq!(
        count(&pool, "SELECT count(*) FROM users").await,
        1,
        "only the real user remains"
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM videos").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM video_views").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM pods").await, 0);
    assert_eq!(count(&pool, "SELECT count(*) FROM pod_messages").await, 0);
    for table in ["stores", "products", "campaigns", "ad_credit_accounts"] {
        assert_eq!(
            count(&pool, &format!("SELECT count(*) FROM {table}")).await,
            0,
            "{table}"
        );
    }
    assert_eq!(files_under(media.path()), 0, "all mock files deleted");
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM ledger_accounts WHERE owner_id IS NOT NULL"
        )
        .await,
        0
    );
    assert_eq!(count(&pool, "SELECT count(*) FROM ledger_entries").await, 0);
    assert_eq!(
        count(
            &pool,
            "SELECT count(*) FROM ledger_accounts WHERE balance_minor <> 0"
        )
        .await,
        0,
        "system balances recomputed after the purge"
    );

    pool.close().await;
    db.drop().await;
}
