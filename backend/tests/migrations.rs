//! Schema tests for migrations 0007–0010 (videos, engagement, avatar key,
//! post image variants).
//!
//! Unit-level checks look at the migration files only. Integration tests run
//! the real migrations against a real Postgres (`DATABASE_URL`). Each
//! integration test gets its own throwaway schema, so tests can run in
//! parallel and never touch tables in `public`.
//!
//! Run with: `DATABASE_URL=postgres://… cargo test --test migrations`

use std::borrow::Cow;
use std::path::Path;

use sqlx::migrate::Migrator;
use sqlx::postgres::{PgPool, PgPoolOptions};
use sqlx::{Executor, Row};
use uuid::Uuid;

/// Base URL the 0009 backfill treats as "our storage" in these tests.
const STORAGE_BASE: &str = "https://cdn.example.test";

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

// ---------------------------------------------------------------- helpers --

/// A pool whose every connection works inside a fresh, private schema.
struct TestDb {
    pool: PgPool,
    schema: String,
}

impl TestDb {
    async fn new() -> Self {
        let _ = dotenvy::dotenv();
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL must point at a test db");

        // Extensions are database-wide; install them once in `public` so the
        // migrations' `CREATE EXTENSION IF NOT EXISTS` is a no-op per schema.
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(&url)
            .await
            .expect("connect to test db");
        let mut tx = admin.begin().await.unwrap();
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

        let schema = format!("mig_{}", Uuid::new_v4().simple());
        admin
            .execute(format!("CREATE SCHEMA {schema}").as_str())
            .await
            .unwrap();
        admin.close().await;

        let search_path = schema.clone();
        let pool = PgPoolOptions::new()
            .max_connections(1)
            .after_connect(move |conn, _| {
                let sql = format!(
                    "SET search_path TO {search_path}, public; \
                     SET circleup.storage_public_base = '{STORAGE_BASE}';"
                );
                Box::pin(async move {
                    conn.execute(sql.as_str()).await?;
                    Ok(())
                })
            })
            .connect(&url)
            .await
            .expect("connect to test schema");
        TestDb { pool, schema }
    }

    /// Apply every migration up to and including `version`.
    async fn migrate_to(&self, version: i64) {
        let subset: Vec<_> = MIGRATOR
            .migrations
            .iter()
            .filter(|m| m.version <= version)
            .cloned()
            .collect();
        let migrator = Migrator {
            migrations: Cow::Owned(subset),
            ..Migrator::DEFAULT
        };
        migrator.run(&self.pool).await.expect("partial migrations");
    }

    async fn migrate_all(&self) {
        MIGRATOR.run(&self.pool).await.expect("migrations");
    }

    async fn drop(self) {
        self.pool.close().await;
        let url = std::env::var("DATABASE_URL").unwrap();
        if let Ok(admin) = PgPool::connect(&url).await {
            let _ = admin
                .execute(format!("DROP SCHEMA {} CASCADE", self.schema).as_str())
                .await;
        }
    }
}

async fn user(pool: &PgPool, name: &str, avatar_url: Option<&str>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO users (username, email, password_hash, avatar_url)
         VALUES ($1, $1 || '@example.test', 'x', $2) RETURNING id",
    )
    .bind(name)
    .bind(avatar_url)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn post(pool: &PgPool, author: Uuid) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO posts (author_id, image_key) VALUES ($1, 'posts/a/b.jpg') RETURNING id",
    )
    .bind(author)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn video(pool: &PgPool, author: Uuid) -> Uuid {
    sqlx::query_scalar("INSERT INTO videos (author_id, kind) VALUES ($1, 'video') RETURNING id")
        .bind(author)
        .fetch_one(pool)
        .await
        .unwrap()
}

async fn post_comment(pool: &PgPool, post: Uuid, author: Uuid, parent: Option<Uuid>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO comments (post_id, author_id, body, parent_id) VALUES ($1, $2, 'hi', $3) RETURNING id",
    )
    .bind(post)
    .bind(author)
    .bind(parent)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// Run a statement expected to violate a CHECK constraint.
async fn assert_check_violation(pool: &PgPool, sql: &str, binds: &[Uuid]) {
    let mut q = sqlx::query(sql);
    for b in binds {
        q = q.bind(*b);
    }
    let err = q
        .execute(pool)
        .await
        .expect_err(&format!("should fail: {sql}"));
    let code = err
        .as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned());
    assert_eq!(
        code.as_deref(),
        Some("23514"),
        "expected check_violation, got {err}"
    );
}

async fn assert_unique_violation(pool: &PgPool, sql: &str, binds: &[Uuid]) {
    let mut q = sqlx::query(sql);
    for b in binds {
        q = q.bind(*b);
    }
    let err = q
        .execute(pool)
        .await
        .expect_err(&format!("should fail: {sql}"));
    let code = err
        .as_database_error()
        .and_then(|e| e.code())
        .map(|c| c.into_owned());
    assert_eq!(
        code.as_deref(),
        Some("23505"),
        "expected unique_violation, got {err}"
    );
}

// ------------------------------------------------------------- unit level --

/// Reserved migration number blocks (overnight brief): core work below 20,
/// then one block of ten per slice. Gaps inside and between blocks are fine.
const RESERVED_BLOCKS: [(&str, std::ops::RangeInclusive<i64>); 6] = [
    ("core", 1..=19),
    ("live", 20..=29),
    ("pods", 30..=39),
    ("stores", 40..=49),
    ("wallet", 50..=59),
    ("media/privacy", 60..=69),
];

/// `(version, file name)` of every migration file, sorted by name.
fn migration_files() -> Vec<(i64, String)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("migrations");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".sql"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|n| {
            let prefix = n.split('_').next().unwrap();
            assert_eq!(prefix.len(), 4, "four-digit prefix: {n}");
            (
                prefix
                    .parse()
                    .unwrap_or_else(|_| panic!("numeric prefix: {n}")),
                n,
            )
        })
        .collect()
}

#[test]
fn migration_numbers_are_unique_increasing_and_in_reserved_blocks() {
    let files = migration_files();
    for pair in files.windows(2) {
        assert!(
            pair[0].0 < pair[1].0,
            "duplicate or unordered migration numbers: {} / {}",
            pair[0].1,
            pair[1].1
        );
    }
    for (version, name) in &files {
        assert!(
            RESERVED_BLOCKS.iter().any(|(_, r)| r.contains(version)),
            "{name} is outside every reserved block"
        );
    }
    for expected in [
        "0007_videos.sql",
        "0008_video_engagement.sql",
        "0009_avatar_key.sql",
    ] {
        assert!(
            files.iter().any(|(_, n)| n == expected),
            "missing {expected}"
        );
    }
}

#[test]
fn embedded_migrator_matches_files_on_disk() {
    let embedded: Vec<i64> = MIGRATOR.migrations.iter().map(|m| m.version).collect();
    let on_disk: Vec<i64> = migration_files().into_iter().map(|(v, _)| v).collect();
    assert_eq!(
        embedded, on_disk,
        "rebuild: build.rs reruns when migrations change"
    );
}

#[test]
fn pods_migrations_stay_in_their_block() {
    for (version, name) in migration_files() {
        if name.contains("pod") {
            assert!((30..=39).contains(&version), "{name}");
        }
    }
}

#[test]
fn wallet_migrations_stay_in_their_block() {
    let wallet: Vec<(i64, String)> = migration_files()
        .into_iter()
        .filter(|(_, n)| n.contains("wallet") || n.contains("ledger") || n.contains("superlike"))
        .collect();
    assert!(!wallet.is_empty(), "wallet migrations missing");
    for (version, name) in wallet {
        assert!((50..=59).contains(&version), "{name} outside 0050-0059");
    }
}

// ------------------------------------------------------- integration level --

#[tokio::test]
async fn migrations_apply_and_enforce_constraints() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "alice", None).await;

    // A like must target something.
    assert_check_violation(p, "INSERT INTO likes (user_id) VALUES ($1)", &[u]).await;
    // Unknown video kind.
    assert_check_violation(
        p,
        "INSERT INTO videos (author_id, kind) VALUES ($1, 'live')",
        &[u],
    )
    .await;

    // Reply-to-a-reply is allowed by the DB (the handler flattens it).
    let po = post(p, u).await;
    let top = post_comment(p, po, u, None).await;
    let reply = post_comment(p, po, u, Some(top)).await;
    post_comment(p, po, u, Some(reply)).await;

    db.drop().await;
}

#[tokio::test]
async fn likes_target_exactly_one_thing_once() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "bob", None).await;
    let po = post(p, u).await;
    let v = video(p, u).await;

    assert_check_violation(
        p,
        "INSERT INTO likes (user_id, post_id, video_id) VALUES ($1, $2, $3)",
        &[u, po, v],
    )
    .await;

    sqlx::query("INSERT INTO likes (user_id, post_id) VALUES ($1, $2)")
        .bind(u)
        .bind(po)
        .execute(p)
        .await
        .unwrap();
    sqlx::query("INSERT INTO likes (user_id, video_id) VALUES ($1, $2)")
        .bind(u)
        .bind(v)
        .execute(p)
        .await
        .unwrap();
    assert_unique_violation(
        p,
        "INSERT INTO likes (user_id, post_id) VALUES ($1, $2)",
        &[u, po],
    )
    .await;
    assert_unique_violation(
        p,
        "INSERT INTO likes (user_id, video_id) VALUES ($1, $2)",
        &[u, v],
    )
    .await;

    // The existing likes slice relies on this being an idempotent no-op.
    let r =
        sqlx::query("INSERT INTO likes (user_id, post_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(u)
            .bind(po)
            .execute(p)
            .await
            .unwrap();
    assert_eq!(r.rows_affected(), 0);

    // Deleting the video removes its likes.
    sqlx::query("DELETE FROM videos WHERE id = $1")
        .bind(v)
        .execute(p)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM likes WHERE user_id = $1")
        .bind(u)
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!(n, 1);

    db.drop().await;
}

#[tokio::test]
async fn comments_target_exactly_one_thing_and_replies_cascade() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "carol", None).await;
    let po = post(p, u).await;
    let v = video(p, u).await;

    assert_check_violation(
        p,
        "INSERT INTO comments (author_id, body) VALUES ($1, 'x')",
        &[u],
    )
    .await;
    assert_check_violation(
        p,
        "INSERT INTO comments (post_id, video_id, author_id, body) VALUES ($1, $2, $3, 'x')",
        &[po, v, u],
    )
    .await;

    let top: Uuid = sqlx::query_scalar(
        "INSERT INTO comments (video_id, author_id, body) VALUES ($1, $2, 'top') RETURNING id",
    )
    .bind(v)
    .bind(u)
    .fetch_one(p)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO comments (video_id, author_id, body, parent_id) VALUES ($1, $2, 'reply', $3)",
    )
    .bind(v)
    .bind(u)
    .bind(top)
    .execute(p)
    .await
    .unwrap();

    sqlx::query("DELETE FROM comments WHERE id = $1")
        .bind(top)
        .execute(p)
        .await
        .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM comments")
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!(n, 0, "deleting a parent deletes its replies");

    db.drop().await;
}

#[tokio::test]
async fn video_enums_are_checked() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "dave", None).await;

    let row = sqlx::query("INSERT INTO videos (author_id, kind) VALUES ($1, 'reel') RETURNING status, visibility, title, description")
        .bind(u)
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!(row.get::<String, _>("status"), "uploaded");
    assert_eq!(row.get::<String, _>("visibility"), "public");
    assert_eq!(row.get::<String, _>("title"), "");
    assert_eq!(row.get::<String, _>("description"), "");

    assert_check_violation(
        p,
        "INSERT INTO videos (author_id, kind, status) VALUES ($1, 'video', 'gone')",
        &[u],
    )
    .await;
    assert_check_violation(
        p,
        "INSERT INTO videos (author_id, kind, visibility) VALUES ($1, 'video', 'secret')",
        &[u],
    )
    .await;

    let v = video(p, u).await;
    let state: String =
        sqlx::query_scalar("INSERT INTO video_jobs (video_id) VALUES ($1) RETURNING state")
            .bind(v)
            .fetch_one(p)
            .await
            .unwrap();
    assert_eq!(state, "queued");
    assert_check_violation(
        p,
        "UPDATE video_jobs SET state = 'paused' WHERE video_id = $1",
        &[v],
    )
    .await;
    // Finalizing twice must not enqueue a second job.
    assert_unique_violation(p, "INSERT INTO video_jobs (video_id) VALUES ($1)", &[v]).await;

    db.drop().await;
}

#[tokio::test]
async fn views_allow_anonymous_and_cascade_with_video() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "erin", None).await;
    let v = video(p, u).await;

    sqlx::query("INSERT INTO video_views (video_id, viewer_id, watched_ms) VALUES ($1, NULL, 1500), ($1, $2, 3000)")
        .bind(v)
        .bind(u)
        .execute(p)
        .await
        .unwrap();
    assert_check_violation(
        p,
        "INSERT INTO video_views (video_id, watched_ms) VALUES ($1, -1)",
        &[v],
    )
    .await;

    sqlx::query("INSERT INTO video_jobs (video_id) VALUES ($1)")
        .bind(v)
        .execute(p)
        .await
        .unwrap();
    sqlx::query("DELETE FROM videos WHERE id = $1")
        .bind(v)
        .execute(p)
        .await
        .unwrap();
    let views: i64 = sqlx::query_scalar("SELECT count(*) FROM video_views")
        .fetch_one(p)
        .await
        .unwrap();
    let jobs: i64 = sqlx::query_scalar("SELECT count(*) FROM video_jobs")
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!((views, jobs), (0, 0));

    // Deleting a viewer keeps the view for the creator's analytics.
    let v2 = video(p, u).await;
    let viewer = user(p, "frank", None).await;
    sqlx::query("INSERT INTO video_views (video_id, viewer_id, watched_ms) VALUES ($1, $2, 10)")
        .bind(v2)
        .bind(viewer)
        .execute(p)
        .await
        .unwrap();
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(viewer)
        .execute(p)
        .await
        .unwrap();
    let anon: i64 = sqlx::query_scalar("SELECT count(*) FROM video_views WHERE viewer_id IS NULL")
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!(anon, 1);

    db.drop().await;
}

#[tokio::test]
async fn users_get_channel_columns() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "gina", None).await;

    let row =
        sqlx::query("SELECT avatar_key, banner_key, default_visibility FROM users WHERE id = $1")
            .bind(u)
            .fetch_one(p)
            .await
            .unwrap();
    assert_eq!(row.get::<Option<String>, _>("avatar_key"), None);
    assert_eq!(row.get::<Option<String>, _>("banner_key"), None);
    assert_eq!(row.get::<String, _>("default_visibility"), "public");

    sqlx::query("UPDATE users SET default_visibility = 'unlisted' WHERE id = $1")
        .bind(u)
        .execute(p)
        .await
        .unwrap();
    assert_check_violation(
        p,
        "UPDATE users SET default_visibility = 'friends' WHERE id = $1",
        &[u],
    )
    .await;

    db.drop().await;
}

#[tokio::test]
async fn existing_likes_comments_and_avatars_survive() {
    let db = TestDb::new().await;
    db.migrate_to(6).await;
    let p = &db.pool;

    let ours = format!("{STORAGE_BASE}/avatars/u1/me.jpg");
    let google = "https://lh3.googleusercontent.com/a/xyz";
    let a = user(p, "hank", Some(&ours)).await;
    let b = user(p, "iris", Some(google)).await;
    let c = user(p, "jack", None).await;
    let po = post(p, a).await;
    for liker in [a, b] {
        sqlx::query("INSERT INTO likes (user_id, post_id) VALUES ($1, $2)")
            .bind(liker)
            .bind(po)
            .execute(p)
            .await
            .unwrap();
    }
    let cm: Uuid = sqlx::query_scalar(
        "INSERT INTO comments (post_id, author_id, body) VALUES ($1, $2, 'old') RETURNING id",
    )
    .bind(po)
    .bind(b)
    .fetch_one(p)
    .await
    .unwrap();

    db.migrate_all().await;

    let likes: Vec<(Uuid, Option<Uuid>, Option<Uuid>)> =
        sqlx::query_as("SELECT user_id, post_id, video_id FROM likes ORDER BY user_id")
            .fetch_all(p)
            .await
            .unwrap();
    assert_eq!(likes.len(), 2);
    assert!(likes
        .iter()
        .all(|(_, post_id, video_id)| *post_id == Some(po) && video_id.is_none()));
    assert_unique_violation(
        p,
        "INSERT INTO likes (user_id, post_id) VALUES ($1, $2)",
        &[a, po],
    )
    .await;

    let (body, post_id, parent): (String, Option<Uuid>, Option<Uuid>) =
        sqlx::query_as("SELECT body, post_id, parent_id FROM comments WHERE id = $1")
            .bind(cm)
            .fetch_one(p)
            .await
            .unwrap();
    assert_eq!((body.as_str(), post_id, parent), ("old", Some(po), None));

    let keys: Vec<(Uuid, Option<String>)> = sqlx::query_as("SELECT id, avatar_key FROM users")
        .fetch_all(p)
        .await
        .unwrap();
    let key_of = |id: Uuid| keys.iter().find(|(u, _)| *u == id).unwrap().1.clone();
    assert_eq!(key_of(a).as_deref(), Some("avatars/u1/me.jpg"));
    assert_eq!(key_of(b), None, "external URLs are not our keys");
    assert_eq!(key_of(c), None);

    db.drop().await;
}

// ------------------------------------------------------- 0010 variants --

#[tokio::test]
async fn existing_posts_get_null_variant_keys() {
    let db = TestDb::new().await;
    db.migrate_to(9).await;
    let p = &db.pool;
    let u = user(p, "hank", None).await;
    let old = post(p, u).await;

    db.migrate_all().await;
    let row = sqlx::query("SELECT image_thumb_key, image_medium_key FROM posts WHERE id = $1")
        .bind(old)
        .fetch_one(p)
        .await
        .unwrap();
    assert_eq!(row.get::<Option<String>, _>("image_thumb_key"), None);
    assert_eq!(row.get::<Option<String>, _>("image_medium_key"), None);
    db.drop().await;
}

#[tokio::test]
async fn post_variant_keys_are_set_together() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "iris", None).await;
    let id = post(p, u).await;

    sqlx::query(
        "UPDATE posts SET image_thumb_key = 'posts/a/b_thumb.jpg',
                          image_medium_key = 'posts/a/b_medium.jpg' WHERE id = $1",
    )
    .bind(id)
    .execute(p)
    .await
    .unwrap();
    assert_check_violation(
        p,
        "UPDATE posts SET image_medium_key = NULL WHERE id = $1",
        &[id],
    )
    .await;
    db.drop().await;
}

// ------------------------------------------------------------------ wallet --

async fn account(pool: &PgPool, owner: Option<Uuid>, kind: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES ($1, $2, 'INR') RETURNING id",
    )
    .bind(owner)
    .bind(kind)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn system_account(pool: &PgPool, kind: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM ledger_accounts WHERE owner_id IS NULL AND kind = $1")
        .bind(kind)
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn wallet_system_accounts_exist_once() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    for kind in ["platform_fee", "external_clearing", "payout_clearing"] {
        let n: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM ledger_accounts WHERE owner_id IS NULL AND kind = $1",
        )
        .bind(kind)
        .fetch_one(p)
        .await
        .unwrap();
        assert_eq!(n, 1, "{kind}");
    }
    assert_unique_violation(
        p,
        "INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES (NULL, 'platform_fee', 'INR')",
        &[],
    )
    .await;
    db.drop().await;
}

#[tokio::test]
async fn ledger_balances_never_go_negative_except_external_clearing() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "wally", None).await;
    let wallet = account(p, Some(u), "user_wallet").await;
    assert_unique_violation(
        p,
        "INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES ($1, 'user_wallet', 'INR')",
        &[u],
    )
    .await;
    assert_check_violation(
        p,
        "UPDATE ledger_accounts SET balance_minor = -1 WHERE id = $1",
        &[wallet],
    )
    .await;
    for kind in ["platform_fee", "payout_clearing"] {
        let id = system_account(p, kind).await;
        assert_check_violation(
            p,
            "UPDATE ledger_accounts SET balance_minor = -1 WHERE id = $1",
            &[id],
        )
        .await;
    }
    let ext = system_account(p, "external_clearing").await;
    sqlx::query("UPDATE ledger_accounts SET balance_minor = -500 WHERE id = $1")
        .bind(ext)
        .execute(p)
        .await
        .unwrap();
    assert_check_violation(
        p,
        "INSERT INTO ledger_accounts (owner_id, kind, currency) VALUES ($1, 'bogus', 'INR')",
        &[u],
    )
    .await;
    db.drop().await;
}

#[tokio::test]
async fn ledger_transactions_must_balance_at_commit() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let u = user(p, "bal", None).await;
    let wallet = account(p, Some(u), "user_wallet").await;
    let ext = system_account(p, "external_clearing").await;

    let post_entries = |legs: Vec<(Uuid, i64)>| {
        let pool = p.clone();
        async move {
            let mut tx = pool.begin().await.unwrap();
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO ledger_transactions (kind, initiator_id) VALUES ('topup', $1) RETURNING id",
            )
            .bind(u)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
            for (acct, amount) in legs {
                sqlx::query(
                    "INSERT INTO ledger_entries (transaction_id, account_id, amount_minor, balance_after)
                     VALUES ($1, $2, $3, 0)",
                )
                .bind(id)
                .bind(acct)
                .bind(amount)
                .execute(&mut *tx)
                .await?;
            }
            tx.commit().await
        }
    };
    post_entries(vec![(ext, -100), (wallet, 100)])
        .await
        .unwrap();
    let err = post_entries(vec![(ext, -100), (wallet, 99)])
        .await
        .unwrap_err();
    assert!(err.to_string().contains("unbalanced"), "{err}");
    let err = post_entries(vec![(wallet, 0)]).await.unwrap_err();
    assert_eq!(
        err.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    db.drop().await;
}

#[tokio::test]
async fn wallet_links_and_tx_hashes_are_unique() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let (a, b) = (user(p, "link_a", None).await, user(p, "link_b", None).await);
    let link = "INSERT INTO linked_wallets (user_id, chain, address) VALUES ($1, 'evm', '0xabc')";
    sqlx::query(link).bind(a).execute(p).await.unwrap();
    assert_unique_violation(p, link, &[b]).await;
    assert_check_violation(
        p,
        "INSERT INTO linked_wallets (user_id, chain, address) VALUES ($1, 'btc', 'x')",
        &[a],
    )
    .await;

    let intent = "INSERT INTO topup_intents (user_id, method, amount_minor, reference, chain_tx_hash, expires_at)
                  VALUES ($1, 'evm', 100, gen_random_uuid()::text, '0xhash', now())";
    sqlx::query(intent).bind(a).execute(p).await.unwrap();
    assert_unique_violation(p, intent, &[b]).await;
    assert_check_violation(
        p,
        "INSERT INTO topup_intents (user_id, method, amount_minor, reference, expires_at)
         VALUES ($1, 'upi', 0, 'r0', now())",
        &[a],
    )
    .await;
    db.drop().await;
}

#[tokio::test]
async fn superlikes_and_payouts_are_checked() {
    let db = TestDb::new().await;
    db.migrate_all().await;
    let p = &db.pool;
    let (a, b) = (
        user(p, "super_a", None).await,
        user(p, "super_b", None).await,
    );
    assert_check_violation(
        p,
        "INSERT INTO superlikes (sender_id, creator_id, content_type, content_id, tier, amount_minor, fee_minor)
         VALUES ($1, $2, 'post', gen_random_uuid(), 3, 3000, 300)",
        &[a, b],
    )
    .await;
    assert_check_violation(
        p,
        "INSERT INTO superlikes (sender_id, creator_id, content_type, content_id, tier, amount_minor, fee_minor)
         VALUES ($1, $1, 'post', gen_random_uuid(), 1, 1000, 100)",
        &[a],
    )
    .await;
    assert_check_violation(
        p,
        "INSERT INTO payout_requests (user_id, amount_minor, method, destination, status)
         VALUES ($1, 100, 'upi', 'x@upi', 'paid')",
        &[a],
    )
    .await;
    db.drop().await;
}
