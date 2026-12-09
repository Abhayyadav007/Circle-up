//! Dev seeder: fills a database with mock users, image posts (with their
//! thumb/medium variants), reels and long
//! videos (real ffmpeg clips uploaded through the storage trait and
//! transcoded by the real worker), follows, likes, comments with replies and
//! 28 days of views, so the app looks alive.
//!
//! ```sh
//! cargo run --bin seed -- --database-url postgres://localhost/circleup_dev --yes
//! cargo run --bin seed -- --database-url postgres://localhost/circleup_dev --yes --reset
//! cargo run --bin seed -- --database-url postgres://localhost/circleup_dev --yes --reset-only
//! ```
//!
//! Safety:
//! * The database URL is taken **only** from `--database-url`, never from
//!   `DATABASE_URL`/`.env`, and `--yes` is required.
//! * Every mock account's email ends with `@mock.circleup.test`; `--reset`
//!   deletes exactly those users (their content cascades) and their files.
//! * Media goes to local-disk storage (`--media-dir`, else `LOCAL_STORAGE_DIR`,
//!   else `./uploads`), served by the API at `/media/...`.
//!
//! Mock data comes from the same modules the end-to-end tests use.

#[path = "../../tests/common/catalog.rs"]
#[allow(dead_code)]
mod catalog;
#[path = "../../tests/common/media.rs"]
#[allow(dead_code)]
mod media;

use std::sync::Arc;

use circleup_backend::core::auth::password;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::StorageService;
use circleup_backend::features::posts::variants;
use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::worker::{JobOutcome, Worker};
use circleup_backend::features::videos::repository::{self as videos_repo, NewVideo};
use sqlx::postgres::{PgPool, PgPoolOptions};
use uuid::Uuid;

use catalog::{PlannedView, Rng, Role};
use media::{Asset, MockMedia};

const USAGE: &str = "usage: seed --database-url <url> --yes [--reset | --reset-only] \
[--media-dir <dir>] [--public-url <url>] [--schema <name>]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    database_url: String,
    reset: bool,
    reset_only: bool,
    media_dir: Option<String>,
    public_url: Option<String>,
    /// Seed into this schema (created if missing) instead of `public`.
    schema: Option<String>,
}

/// Parse CLI args (without the program name). Refuses to run unless the
/// database URL is given explicitly and `--yes` confirms it.
fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Options, String> {
    let mut url = None;
    let mut yes = false;
    let mut reset = false;
    let mut reset_only = false;
    let mut media_dir = None;
    let mut public_url = None;
    let mut schema = None;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .filter(|v| !v.starts_with("--") && !v.trim().is_empty())
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg.as_str() {
            "--database-url" => url = Some(value("--database-url")?),
            "--media-dir" => media_dir = Some(value("--media-dir")?),
            "--public-url" => public_url = Some(value("--public-url")?),
            "--schema" => {
                let name = value("--schema")?;
                if !is_identifier(&name) {
                    return Err("--schema must be lowercase letters, digits and _".into());
                }
                schema = Some(name);
            }
            "--yes" => yes = true,
            "--reset" => reset = true,
            "--reset-only" => reset_only = true,
            "-h" | "--help" => return Err(USAGE.into()),
            other => return Err(format!("unknown argument {other:?}\n{USAGE}")),
        }
    }
    let database_url = url.ok_or_else(|| {
        format!("refusing to run: pass the target with --database-url (DATABASE_URL is ignored)\n{USAGE}")
    })?;
    if !database_url.starts_with("postgres://") && !database_url.starts_with("postgresql://") {
        return Err("--database-url must be a postgres:// URL".into());
    }
    if !yes {
        return Err(format!(
            "refusing to run without --yes (target: {})\n{USAGE}",
            redact(&database_url)
        ));
    }
    if reset && reset_only {
        return Err("use either --reset or --reset-only".into());
    }
    Ok(Options {
        database_url,
        reset,
        reset_only,
        media_dir,
        public_url,
        schema,
    })
}

fn is_identifier(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// `postgres://user:secret@host/db` -> `postgres://user:***@host/db`.
fn redact(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "***".into();
    };
    match rest.split_once('@') {
        Some((creds, host)) => {
            let user = creds.split(':').next().unwrap_or_default();
            if creds.contains(':') {
                format!("{scheme}://{user}:***@{host}")
            } else {
                format!("{scheme}://{user}@{host}")
            }
        }
        None => url.to_string(),
    }
}

/// Shape of what gets seeded, per creator.
const REELS_PER_CREATOR: usize = 2;
const VIDEOS_PER_CREATOR: usize = 2;
const POSTS_PER_CREATOR: usize = 1;
const VIEW_DAYS: u32 = 28;

#[tokio::main]
async fn main() {
    let opts = match parse_args(std::env::args().skip(1)) {
        Ok(o) => o,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    if let Err(e) = run(opts).await {
        eprintln!("seed failed: {e:#}");
        std::process::exit(1);
    }
}

async fn run(opts: Options) -> anyhow::Result<()> {
    // `.env` only supplies storage/ffmpeg settings; the DB comes from the flag.
    let _ = dotenvy::dotenv();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let media_dir = opts
        .media_dir
        .clone()
        .or_else(|| env("LOCAL_STORAGE_DIR"))
        .unwrap_or_else(|| "./uploads".into());
    let public_url = opts
        .public_url
        .clone()
        .or_else(|| env("PUBLIC_URL"))
        .unwrap_or_else(|| "http://localhost:8080".into());

    println!("seed: target {}", redact(&opts.database_url));
    let mut pool = PgPoolOptions::new().max_connections(4);
    if let Some(schema) = opts.schema.clone() {
        println!("seed: schema {schema}");
        let admin = PgPool::connect(&opts.database_url).await?;
        sqlx::query(&format!("CREATE SCHEMA IF NOT EXISTS {schema}"))
            .execute(&admin)
            .await?;
        admin.close().await;
        pool = pool.after_connect(move |conn, _| {
            let sql = format!("SET search_path TO {schema}, public");
            Box::pin(async move {
                sqlx::Executor::execute(conn, sql.as_str()).await?;
                Ok(())
            })
        });
    }
    let db = pool.connect(&opts.database_url).await?;
    sqlx::migrate!("./migrations").run(&db).await?;
    let storage: Arc<dyn StorageService> =
        Arc::new(LocalStorage::new(&media_dir, &public_url, 900));

    if opts.reset || opts.reset_only {
        let removed = reset(&db, storage.as_ref()).await?;
        println!("seed: removed {removed} mock users and their files");
        if opts.reset_only {
            return Ok(());
        }
    }
    let existing: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email LIKE $1")
        .bind(catalog::mock_email_like())
        .fetch_one(&db)
        .await?;
    if existing > 0 {
        anyhow::bail!("{existing} mock users already exist; pass --reset to re-seed");
    }

    let media =
        MockMedia::locate().ok_or_else(|| anyhow::anyhow!("ffmpeg not found (set FFMPEG_PATH)"))?;
    let ffprobe = env("FFPROBE_PATH").unwrap_or_else(|| {
        let p = media.ffmpeg().with_file_name("ffprobe");
        if p.exists() {
            p.to_string_lossy().into_owned()
        } else {
            "ffprobe".into()
        }
    });
    let summary = seed(&db, storage.clone(), &media, &ffprobe).await?;
    println!("seed: done — {summary}");
    println!(
        "seed: sign in as any of {} with password {:?}",
        catalog::PERSONAS
            .iter()
            .map(|p| catalog::mock_email(p.username))
            .collect::<Vec<_>>()
            .join(", "),
        catalog::MOCK_PASSWORD
    );
    Ok(())
}

/// Delete every mock user (content cascades) and their stored files.
async fn reset(db: &PgPool, storage: &dyn StorageService) -> anyhow::Result<u64> {
    let users: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM users WHERE email LIKE $1")
        .bind(catalog::mock_email_like())
        .fetch_all(db)
        .await?;
    let videos: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM videos WHERE author_id = ANY($1)")
        .bind(&users)
        .fetch_all(db)
        .await?;
    for id in &videos {
        storage.delete_prefix(&format!("videos/{id}/")).await?;
    }
    for id in &users {
        storage.delete_prefix(&format!("videos/{id}/")).await?;
        storage.delete_prefix(&format!("posts/{id}/")).await?;
    }
    let deleted = sqlx::query("DELETE FROM users WHERE email LIKE $1")
        .bind(catalog::mock_email_like())
        .execute(db)
        .await?
        .rows_affected();
    Ok(deleted)
}

async fn seed(
    db: &PgPool,
    storage: Arc<dyn StorageService>,
    media: &MockMedia,
    ffprobe: &str,
) -> anyhow::Result<String> {
    let mut rng = Rng::new(20_261_209);
    let hash = password::hash(catalog::MOCK_PASSWORD)?;

    // --- users ---------------------------------------------------------
    let mut creators = Vec::new();
    let mut everyone = Vec::new();
    for p in catalog::PERSONAS {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO users (username, email, password_hash, display_name, bio, created_at)
             VALUES ($1, $2, $3, $4, $5, now() - interval '35 days') RETURNING id",
        )
        .bind(p.username)
        .bind(catalog::mock_email(p.username))
        .bind(&hash)
        .bind(p.display_name)
        .bind(p.bio)
        .fetch_one(db)
        .await?;
        everyone.push(id);
        if p.role == Role::Creator {
            creators.push(id);
        }
    }

    // --- posts ---------------------------------------------------------
    let mut posts = Vec::new();
    for (ci, creator) in creators.iter().enumerate() {
        for n in 0..POSTS_PER_CREATOR {
            let variant = (ci * POSTS_PER_CREATOR + n) as u8;
            let key = format!("posts/{creator}/{}.jpg", Uuid::new_v4());
            storage
                .upload(
                    &key,
                    "image/jpeg",
                    media.bytes(Asset::PostImage { variant })?,
                )
                .await?;
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO posts (author_id, image_key, caption, created_at)
                 VALUES ($1, $2, $3, now() - make_interval(days => $4)) RETURNING id",
            )
            .bind(creator)
            .bind(&key)
            .bind(catalog::pick(&catalog::POST_CAPTIONS, variant as usize))
            .bind(rng.range(1, 25) as i32)
            .fetch_one(db)
            .await?;
            // Same best-effort thumb/medium variants the API makes on create.
            variants::generate_and_record(db, storage.as_ref(), id, &key).await;
            posts.push(id);
        }
    }

    // --- reels and videos: upload sources, queue, transcode -------------
    let mut uploaded = Vec::new();
    for (ci, creator) in creators.iter().enumerate() {
        let items = (0..REELS_PER_CREATOR)
            .map(|n| ("reel", n))
            .chain((0..VIDEOS_PER_CREATOR).map(|n| ("video", n)));
        for (kind, n) in items {
            let variant = (ci * 2 + n) as u8;
            let (asset, title) = if kind == "reel" {
                (
                    Asset::Reel { variant },
                    catalog::pick(&catalog::REEL_TITLES, variant as usize),
                )
            } else {
                (
                    Asset::LongVideo { variant },
                    catalog::pick(&catalog::VIDEO_TITLES, variant as usize),
                )
            };
            let id = Uuid::new_v4();
            let source_key = format!("videos/{creator}/{id}/source.mp4");
            storage
                .upload(&source_key, "video/mp4", media.bytes(asset)?)
                .await?;
            videos_repo::create_uploaded(
                db,
                NewVideo {
                    id,
                    author_id: *creator,
                    kind,
                    title,
                    description: "Seeded mock content.",
                    visibility: Some("public"),
                    source_key: &source_key,
                },
            )
            .await?;
            videos_repo::finalize_owned(db, id, *creator).await?;
            uploaded.push((id, asset));
        }
    }
    println!("seed: transcoding {} clips…", uploaded.len());
    let worker = Worker::new(
        db.clone(),
        storage.clone(),
        Arc::new(FfmpegProcessor::new(media.ffmpeg(), ffprobe)),
    );
    let mut ready = 0;
    while let Some(outcome) = worker.run_once().await? {
        match outcome {
            JobOutcome::Ready { .. } => ready += 1,
            other => println!("seed: warning: {other:?}"),
        }
    }

    // Spread publish dates over the last 30 days so feeds look natural.
    for (i, (id, _)) in uploaded.iter().enumerate() {
        let days = 30 - (i as i32 * 29 / uploaded.len().max(1) as i32);
        sqlx::query(
            "UPDATE videos SET published_at = now() - make_interval(days => $2, hours => $3),
                               created_at   = now() - make_interval(days => $2, hours => $3)
             WHERE id = $1 AND status = 'ready'",
        )
        .bind(id)
        .bind(days)
        .bind(rng.range(0, 20) as i32)
        .execute(db)
        .await?;
    }

    // --- follows ---------------------------------------------------------
    let mut follows = 0;
    for follower in &everyone {
        for creator in &creators {
            if follower != creator && rng.chance(70) {
                sqlx::query(
                    "INSERT INTO follows (follower_id, followee_id, created_at)
                     VALUES ($1, $2, now() - make_interval(days => $3)) ON CONFLICT DO NOTHING",
                )
                .bind(follower)
                .bind(creator)
                .bind(rng.range(0, 34) as i32)
                .execute(db)
                .await?;
                follows += 1;
            }
        }
    }

    // --- likes -----------------------------------------------------------
    let mut likes = 0;
    for user in &everyone {
        for (video, _) in &uploaded {
            if rng.chance(55) {
                sqlx::query(
                    "INSERT INTO likes (user_id, video_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                )
                .bind(user)
                .bind(video)
                .execute(db)
                .await?;
                likes += 1;
            }
        }
        for post in &posts {
            if rng.chance(50) {
                sqlx::query(
                    "INSERT INTO likes (user_id, post_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
                )
                .bind(user)
                .bind(post)
                .execute(db)
                .await?;
                likes += 1;
            }
        }
    }

    // --- comments and one-level replies ------------------------------------
    let mut comments = 0;
    for (vi, (video, _)) in uploaded.iter().enumerate() {
        let author: Uuid = sqlx::query_scalar("SELECT author_id FROM videos WHERE id = $1")
            .bind(video)
            .fetch_one(db)
            .await?;
        for c in 0..rng.range(1, 3) as usize {
            let commenter = everyone[rng.range(0, everyone.len() as u32 - 1) as usize];
            let days = rng.range(1, 27) as i32;
            let top: Uuid = sqlx::query_scalar(
                "INSERT INTO comments (video_id, author_id, body, created_at)
                 VALUES ($1, $2, $3, now() - make_interval(days => $4)) RETURNING id",
            )
            .bind(video)
            .bind(commenter)
            .bind(catalog::pick(&catalog::COMMENTS, vi * 3 + c))
            .bind(days)
            .fetch_one(db)
            .await?;
            comments += 1;
            if rng.chance(60) {
                // The creator answers; replies always point at the top level.
                sqlx::query(
                    "INSERT INTO comments (video_id, author_id, body, parent_id, created_at)
                     VALUES ($1, $2, $3, $4, now() - make_interval(days => $5))",
                )
                .bind(video)
                .bind(author)
                .bind(catalog::pick(&catalog::REPLIES, vi + c))
                .bind(top)
                .bind((days - 1).max(0))
                .execute(db)
                .await?;
                comments += 1;
            }
        }
    }
    for (pi, post) in posts.iter().enumerate() {
        let commenter = everyone[(pi + 4) % everyone.len()];
        sqlx::query(
            "INSERT INTO comments (post_id, author_id, body, created_at)
             VALUES ($1, $2, $3, now() - interval '2 days')",
        )
        .bind(post)
        .bind(commenter)
        .bind(catalog::pick(&catalog::COMMENTS, pi))
        .execute(db)
        .await?;
        comments += 1;
    }

    // --- 28 days of views -------------------------------------------------
    let viewers: Vec<Uuid> = everyone.clone();
    let view_sql = format!(
        "INSERT INTO video_views (video_id, viewer_id, watched_ms, created_at)
         VALUES ($1, $2, $3, {})",
        catalog::planned_view_at_sql("$4", "$5")
    );
    let mut views = 0;
    for (vi, (video, asset)) in uploaded.iter().enumerate() {
        let duration = asset.duration_ms().unwrap_or(3_000) as i32;
        let plan: Vec<PlannedView> = catalog::view_schedule(vi as u64 + 1, VIEW_DAYS, duration);
        for (i, v) in plan.iter().enumerate() {
            // Today's views are anonymous so real viewers are not deduped
            // against seeded rows.
            let viewer = (v.days_ago > 0 && i % 3 != 0).then(|| viewers[i % viewers.len()]);
            sqlx::query(&view_sql)
                .bind(video)
                .bind(viewer)
                .bind(v.watched_ms)
                .bind(v.days_ago as i32)
                .bind(v.minute_of_day as i32)
                .execute(db)
                .await?;
            views += 1;
        }
    }

    Ok(format!(
        "{} users, {} posts, {}/{} videos ready, {follows} follows, {likes} likes, \
         {comments} comments, {views} views",
        everyone.len(),
        posts.len(),
        ready,
        uploaded.len()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn refuses_without_an_explicit_database_url() {
        let err = parse_args(args(&["--yes"])).unwrap_err();
        assert!(err.contains("--database-url"), "{err}");
    }

    #[test]
    fn refuses_without_yes() {
        let err = parse_args(args(&["--database-url", "postgres://u:pw@h/db"])).unwrap_err();
        assert!(err.contains("--yes"), "{err}");
        assert!(!err.contains("pw"), "password is redacted: {err}");
    }

    #[test]
    fn ignores_the_database_url_env_var() {
        // Even with DATABASE_URL set, the flag is required.
        std::env::set_var("DATABASE_URL", "postgres://localhost/whatever");
        assert!(parse_args(args(&["--yes"])).is_err());
    }

    #[test]
    fn accepts_url_and_yes_with_options() {
        let o = parse_args(args(&[
            "--database-url",
            "postgres://localhost/dev",
            "--yes",
            "--reset",
            "--media-dir",
            "/tmp/m",
        ]))
        .unwrap();
        assert_eq!(o.database_url, "postgres://localhost/dev");
        assert!(o.reset && !o.reset_only);
        assert_eq!(o.media_dir.as_deref(), Some("/tmp/m"));
    }

    #[test]
    fn rejects_bad_input() {
        for bad in [
            vec!["--database-url"],
            vec!["--database-url", "--yes"],
            vec!["--database-url", "mysql://x/db", "--yes"],
            vec![
                "--database-url",
                "postgres://x/db",
                "--yes",
                "--reset",
                "--reset-only",
            ],
            vec!["--database-url", "postgres://x/db", "--yes", "--frobnicate"],
        ] {
            assert!(parse_args(args(&bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn schema_must_be_a_plain_identifier() {
        let base = ["--database-url", "postgres://x/db", "--yes", "--schema"];
        let with = |s: &str| parse_args(args(&[base.as_slice(), &[s]].concat()));
        assert_eq!(
            with("seed_ab12").unwrap().schema.as_deref(),
            Some("seed_ab12")
        );
        for bad in ["Public", "1abc", "a;drop table users", "a-b", ""] {
            assert!(with(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn redacts_passwords_only() {
        assert_eq!(
            redact("postgres://u:secret@h:5432/db"),
            "postgres://u:***@h:5432/db"
        );
        assert_eq!(redact("postgres://u@h/db"), "postgres://u@h/db");
        assert_eq!(redact("postgres://h/db"), "postgres://h/db");
    }
}
