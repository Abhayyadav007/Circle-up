//! Dev seeder: fills a database with mock users, image posts (with their
//! thumb/medium variants), reels and long
//! videos (real ffmpeg clips uploaded through the storage trait and
//! transcoded by the real worker), follows, likes, comments with replies and
//! 28 days of views, plus wallet test credits, superlikes, stores, products, product tags and
//! ad campaigns with a week of stats, so the app looks alive.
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
#[path = "../../tests/common/pods_catalog.rs"]
#[allow(dead_code)]
mod pods_catalog;
#[path = "../../tests/common/shop_catalog.rs"]
#[allow(dead_code)]
mod shop_catalog;

use std::sync::Arc;

use circleup_backend::core::auth::password;
use circleup_backend::core::storage::local::LocalStorage;
use circleup_backend::core::storage::StorageService;
use circleup_backend::features::live::converter::{FfmpegLiveConverter, LiveConverter};
use circleup_backend::features::live::playlist::{live_playlist, segment_file, PlaylistSegment};
use circleup_backend::features::pods::validate as pods_validate;
use circleup_backend::features::posts::variants;
use circleup_backend::features::video_pipeline::ffmpeg::FfmpegProcessor;
use circleup_backend::features::video_pipeline::worker::{JobOutcome, Worker};
use circleup_backend::features::videos::repository::{self as videos_repo, NewVideo};
use circleup_backend::features::wallet::model::ContentType;
use circleup_backend::features::wallet::seed::{self as wallet_seed, SeedContent};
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
        storage.delete_prefix(&format!("stores/{id}/")).await?;
    }
    // Ledger accounts protect their owners; undo the seeded money first.
    wallet_seed::purge(db, &users).await?;
    let streams: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM live_streams WHERE owner_id = ANY($1)")
            .bind(&users)
            .fetch_all(db)
            .await?;
    for id in &streams {
        storage.delete_prefix(&format!("live/{id}/")).await?;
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
    let mut superlikable = Vec::new();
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
            superlikable.push(SeedContent {
                content_type: ContentType::Post,
                id,
                creator: *creator,
            });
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
            // Media-privacy demo: the first creator's last long video is
            // unlisted and the second's private (signed /media URLs only).
            let last_video = kind == "video" && n + 1 == VIDEOS_PER_CREATOR;
            let visibility = match (last_video, ci) {
                (true, 0) => "unlisted",
                (true, 1) => "private",
                _ => "public",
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
                    visibility: Some(visibility),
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

    // --- wallet: test credits, linked mock wallets, superlikes, a payout ---
    let ready_videos: Vec<(Uuid, Uuid)> =
        sqlx::query_as("SELECT id, author_id FROM videos WHERE id = ANY($1) AND status = 'ready'")
            .bind(uploaded.iter().map(|(id, _)| *id).collect::<Vec<_>>())
            .fetch_all(db)
            .await?;
    superlikable.extend(ready_videos.into_iter().map(|(id, creator)| SeedContent {
        content_type: ContentType::Video,
        id,
        creator,
    }));
    let wallet = wallet_seed::seed(db, &everyone, &superlikable).await?;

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

    let pods = seed_pods(db, &everyone, &mut rng).await?;
    let shop = seed_shop(db, storage.as_ref(), media, &creators).await?;
    let (streams, chat) =
        seed_live(db, storage.as_ref(), media, ffprobe, &creators, &everyone).await?;

    Ok(format!(
        "{} users, {} posts, {}/{} videos ready, {follows} follows, {likes} likes, \
         {comments} comments, {views} views, {pods}, {shop}, {streams} live streams, {chat} live chat messages; wallet: {wallet}",
        everyone.len(),
        posts.len(),
        ready,
        uploaded.len()
    ))
}

/// Pods from `pods_catalog`: owners and admins as listed, ~70% of the other
/// personas as members, chat over the last week (mentions, replies,
/// reactions) and read cursors that leave some messages unread.
/// `everyone[i]` is `catalog::PERSONAS[i]`.
async fn seed_pods(db: &PgPool, everyone: &[Uuid], rng: &mut Rng) -> anyhow::Result<String> {
    let (mut pods, mut messages, mut reactions) = (0, 0, 0);
    for spec in pods_catalog::PODS {
        let owner = everyone[spec.owner];
        let pod: Uuid = sqlx::query_scalar(
            "INSERT INTO pods (owner_id, name, description, visibility, invite_code, created_at)
             VALUES ($1, $2, $3, $4, $5, now() - interval '30 days') RETURNING id",
        )
        .bind(owner)
        .bind(spec.name)
        .bind(spec.description)
        .bind(spec.visibility)
        .bind(pods_validate::new_invite_code())
        .fetch_one(db)
        .await?;
        pods += 1;

        // (persona index, role)
        let mut members: Vec<(usize, &str)> = vec![(spec.owner, "owner")];
        for (i, _) in catalog::PERSONAS.iter().enumerate() {
            if i == spec.owner {
                continue;
            }
            if spec.admins.contains(&i) {
                members.push((i, "admin"));
            } else if rng.chance(70) {
                members.push((i, "member"));
            }
        }
        for (i, role) in &members {
            let days = if *role == "owner" {
                30
            } else {
                rng.range(10, 29) as i32
            };
            sqlx::query(
                "INSERT INTO pod_members (pod_id, user_id, role, joined_at)
                 VALUES ($1, $2, $3, now() - make_interval(days => $4))",
            )
            .bind(pod)
            .bind(everyone[*i])
            .bind(role)
            .bind(days)
            .execute(db)
            .await?;
        }
        let posters: Vec<usize> = members
            .iter()
            .filter(|(_, r)| *r != "member")
            .map(|(i, _)| *i)
            .collect();

        for (position, ch) in spec.channels.iter().enumerate() {
            let channel: Uuid = sqlx::query_scalar(
                "INSERT INTO pod_channels (pod_id, name, kind, position, created_at)
                 VALUES ($1, $2, $3, $4, now() - interval '30 days') RETURNING id",
            )
            .bind(pod)
            .bind(ch.name)
            .bind(ch.kind)
            .bind(position as i32)
            .fetch_one(db)
            .await?;

            let announcement = ch.kind == "announcement";
            let count = if announcement {
                rng.range(2, 3)
            } else {
                rng.range(8, 14)
            } as usize;
            // Spread over the last 7 days, oldest first, never in the future.
            let mut sent: Vec<(Uuid, i32)> = Vec::new();
            for n in 0..count {
                let author = if announcement {
                    posters[rng.range(0, posters.len() as u32 - 1) as usize]
                } else {
                    members[rng.range(0, members.len() as u32 - 1) as usize].0
                };
                let line = rng.range(0, pods_catalog::MESSAGES.len() as u32 - 1) as usize;
                let mentioned = members
                    .iter()
                    .map(|(i, _)| *i)
                    .find(|i| *i != author && rng.chance(50))
                    .unwrap_or(spec.owner);
                let body =
                    pods_catalog::render_message(line, catalog::PERSONAS[mentioned].username);
                let minutes_ago = ((count - n) * 7 * 24 * 60 / (count + 1)) as i32 + 1;
                let reply_to = (n > 0 && rng.chance(20)).then(|| sent[n - 1].0);
                let id: Uuid = sqlx::query_scalar(
                    "INSERT INTO pod_messages (channel_id, author_id, body, reply_to_id, created_at, updated_at)
                     VALUES ($1, $2, $3, $4, now() - make_interval(mins => $5), now() - make_interval(mins => $5))
                     RETURNING id",
                )
                .bind(channel)
                .bind(everyone[author])
                .bind(&body)
                .bind(reply_to)
                .bind(minutes_ago)
                .fetch_one(db)
                .await?;
                messages += 1;
                if body.contains(&format!("@{}", catalog::PERSONAS[mentioned].username))
                    && mentioned != author
                {
                    sqlx::query(
                        "INSERT INTO pod_message_mentions (message_id, user_id) VALUES ($1, $2)",
                    )
                    .bind(id)
                    .bind(everyone[mentioned])
                    .execute(db)
                    .await?;
                }
                if rng.chance(40) {
                    for _ in 0..rng.range(1, 3) {
                        let who = members[rng.range(0, members.len() as u32 - 1) as usize].0;
                        let emoji =
                            catalog::pick(&pods_catalog::REACTIONS, rng.range(0, 3) as usize);
                        reactions += sqlx::query(
                            "INSERT INTO pod_reactions (message_id, user_id, emoji) VALUES ($1, $2, $3)
                             ON CONFLICT DO NOTHING",
                        )
                        .bind(id)
                        .bind(everyone[who])
                        .bind(emoji)
                        .execute(db)
                        .await?
                        .rows_affected();
                    }
                }
                sent.push((id, minutes_ago));
            }
            // Read cursors part-way through, so badges show some unread.
            for (i, _) in &members {
                if rng.chance(60) {
                    let (id, minutes_ago) = sent[sent.len() * 2 / 3];
                    sqlx::query(
                        "INSERT INTO pod_read_states (channel_id, user_id, last_read_at, last_read_message_id)
                         VALUES ($1, $2, now() - make_interval(mins => $4), $3)",
                    )
                    .bind(channel)
                    .bind(everyone[*i])
                    .bind(id)
                    .bind(minutes_ago)
                    .execute(db)
                    .await?;
                }
            }
        }
    }
    Ok(format!(
        "{pods} pods, {messages} pod messages, {reactions} reactions"
    ))
}

/// Stores, products (with images and variants), product tags on the
/// creators' content, test credits and campaigns with a week of stats.
/// Credits follow the API's escrow rule: grant, then debit each campaign's
/// total budget; seeded spend never exceeds a budget.
async fn seed_shop(
    db: &PgPool,
    storage: &dyn StorageService,
    media: &MockMedia,
    creators: &[Uuid],
) -> anyhow::Result<String> {
    let prices = circleup_backend::features::ads::config::AdsConfig::from_env()
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .prices;
    let (mut stores, mut products, mut tags, mut campaigns) = (0, 0, 0, 0);
    for (si, (store, creator)) in shop_catalog::STORES.iter().zip(creators).enumerate() {
        let logo = format!("stores/{creator}/{}.jpg", Uuid::new_v4());
        storage
            .upload(
                &logo,
                "image/jpeg",
                media.bytes(Asset::PostImage {
                    variant: 20 + si as u8,
                })?,
            )
            .await?;
        let store_id: Uuid = sqlx::query_scalar(
            "INSERT INTO stores (owner_id, name, description, logo_key, created_at)
             VALUES ($1, $2, $3, $4, now() - interval '20 days') RETURNING id",
        )
        .bind(creator)
        .bind(store.name)
        .bind(store.description)
        .bind(&logo)
        .fetch_one(db)
        .await?;
        stores += 1;

        let mut product_ids = Vec::new();
        for (pi, p) in store.products.iter().enumerate() {
            let key = format!("stores/{creator}/{}.jpg", Uuid::new_v4());
            storage
                .upload(
                    &key,
                    "image/jpeg",
                    media.bytes(Asset::PostImage {
                        variant: (30 + si * 5 + pi) as u8,
                    })?,
                )
                .await?;
            let id: Uuid = sqlx::query_scalar(
                "INSERT INTO products (store_id, title, description, price_minor, image_keys,
                                       external_url, stock, created_at)
                 VALUES ($1, $2, $3, $4, ARRAY[$5], $6, $7, now() - make_interval(days => $8))
                 RETURNING id",
            )
            .bind(store_id)
            .bind(p.title)
            .bind(p.description)
            .bind(p.price_minor)
            .bind(&key)
            .bind(shop_catalog::product_url(si, pi))
            .bind(p.stock)
            .bind(19 - pi as i32)
            .fetch_one(db)
            .await?;
            if variants::generate(storage, &key).await.is_ok() {
                sqlx::query("UPDATE products SET variant_ready = image_keys WHERE id = $1")
                    .bind(id)
                    .execute(db)
                    .await?;
            }
            product_ids.push(id);
            products += 1;
        }

        // Tags: every product on each ready video (timecodes spread out),
        // the first product on the newest post.
        let videos: Vec<(Uuid, i32)> = sqlx::query_as(
            "SELECT id, COALESCE(duration_ms, 0) FROM videos
              WHERE author_id = $1 AND status = 'ready' ORDER BY published_at DESC",
        )
        .bind(creator)
        .fetch_all(db)
        .await?;
        for (video, duration) in &videos {
            for (pos, product) in product_ids.iter().enumerate() {
                let at = i64::from(*duration) * pos as i64 / product_ids.len().max(1) as i64;
                sqlx::query(
                    "INSERT INTO product_tags (product_id, video_id, timecode_ms, position)
                     VALUES ($1, $2, $3, $4)",
                )
                .bind(product)
                .bind(video)
                .bind(at)
                .bind(pos as i16)
                .execute(db)
                .await?;
                tags += 1;
            }
        }
        let post: Option<Uuid> = sqlx::query_scalar(
            "SELECT id FROM posts WHERE author_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(creator)
        .fetch_optional(db)
        .await?;
        if let (Some(post), Some(product)) = (post, product_ids.first()) {
            sqlx::query(
                "INSERT INTO product_tags (product_id, post_id, position) VALUES ($1, $2, 0)",
            )
            .bind(product)
            .bind(post)
            .execute(db)
            .await?;
            tags += 1;
        }

        // Credits and one campaign per store.
        let mut balance = shop_catalog::CREATOR_CREDITS;
        sqlx::query(
            "INSERT INTO ad_credit_entries (user_id, amount, reason, created_at)
             VALUES ($1, $2, 'grant', now() - interval '9 days')",
        )
        .bind(creator)
        .bind(balance)
        .execute(db)
        .await?;
        if let Some(c) = shop_catalog::CAMPAIGNS.get(si) {
            let target: Option<Uuid> = match c.promote {
                shop_catalog::Promote::Reel => {
                    sqlx::query_scalar(
                        "SELECT id FROM videos WHERE author_id = $1 AND kind = 'reel'
                        AND status = 'ready' AND visibility = 'public'
                      ORDER BY published_at DESC LIMIT 1",
                    )
                    .bind(creator)
                    .fetch_optional(db)
                    .await?
                }
                shop_catalog::Promote::Post => post,
            };
            if let Some(target) = target {
                let campaign: Uuid = sqlx::query_scalar(
                    "INSERT INTO campaigns (store_id, owner_id, name, objective, daily_budget,
                                            total_budget, starts_at, keywords, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, now() - interval '8 days', $7,
                             now() - interval '8 days')
                     RETURNING id",
                )
                .bind(store_id)
                .bind(creator)
                .bind(c.name)
                .bind(c.objective)
                .bind(c.daily_budget)
                .bind(c.total_budget)
                .bind(c.keywords)
                .fetch_one(db)
                .await?;
                let (video_id, post_id) = match c.promote {
                    shop_catalog::Promote::Reel => (Some(target), None),
                    shop_catalog::Promote::Post => (None, Some(target)),
                };
                sqlx::query(
                    "INSERT INTO creatives (campaign_id, video_id, post_id, headline, cta, product_id)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(campaign)
                .bind(video_id)
                .bind(post_id)
                .bind(c.headline)
                .bind(c.cta)
                .bind(if c.with_product { product_ids.first().copied() } else { None })
                .execute(db)
                .await?;
                sqlx::query(
                    "INSERT INTO ad_credit_entries (user_id, amount, reason, campaign_id, created_at)
                     VALUES ($1, $2, 'escrow', $3, now() - interval '8 days')",
                )
                .bind(creator)
                .bind(-c.total_budget)
                .bind(campaign)
                .execute(db)
                .await?;
                balance -= c.total_budget;
                // History stops yesterday, so today's budget is untouched and
                // the campaign serves in the app right away.
                let mut spent = 0;
                for days_ago in 1..=shop_catalog::STATS_DAYS {
                    let traffic = shop_catalog::day_traffic(si, days_ago);
                    let spend =
                        shop_catalog::day_spend(c, traffic, prices.impression, prices.click);
                    sqlx::query(
                        "INSERT INTO campaign_daily_stats (campaign_id, day, impressions, clicks, spend)
                         VALUES ($1, (now() AT TIME ZONE 'UTC')::date - $2, $3, $4, $5)",
                    )
                    .bind(campaign)
                    .bind(days_ago as i32)
                    .bind(traffic.0)
                    .bind(traffic.1)
                    .bind(spend)
                    .execute(db)
                    .await?;
                    spent += spend;
                }
                sqlx::query("UPDATE campaigns SET spent_total = $2 WHERE id = $1")
                    .bind(campaign)
                    .bind(spent)
                    .execute(db)
                    .await?;
                campaigns += 1;
            }
        }
        sqlx::query(
            "INSERT INTO ad_credit_accounts (user_id, balance, granted_total) VALUES ($1, $2, $3)",
        )
        .bind(creator)
        .bind(balance)
        .bind(shop_catalog::CREATOR_CREDITS)
        .execute(db)
        .await?;
    }
    Ok(format!(
        "{stores} stores, {products} products, {tags} product tags, {campaigns} campaigns"
    ))
}

/// Live slice: one past (ended) stream per creator with its chat history, and
/// one stream that is live right now for the first creator, with three real
/// chunks so it plays. It drops out of "live now" a minute after seeding
/// (no new chunks), like a phone that stopped streaming.
async fn seed_live(
    db: &PgPool,
    storage: &dyn StorageService,
    media: &MockMedia,
    ffprobe: &str,
    creators: &[Uuid],
    everyone: &[Uuid],
) -> anyhow::Result<(usize, usize)> {
    let mut streams = 0;
    let mut messages = 0;
    for (ci, creator) in creators.iter().enumerate() {
        let started = 3 + ci as i32;
        let stream: Uuid = sqlx::query_scalar(
            "INSERT INTO live_streams (owner_id, title, status, started_at, ended_at)
             VALUES ($1, $2, 'ended', now() - make_interval(days => $3),
                     now() - make_interval(days => $3) + interval '25 minutes')
             RETURNING id",
        )
        .bind(creator)
        .bind(catalog::pick(&catalog::LIVE_TITLES, ci))
        .bind(started)
        .fetch_one(db)
        .await?;
        streams += 1;
        messages += seed_chat(db, stream, everyone, ci, &format!("{started} days")).await?;
    }

    let Some(host) = creators.first() else {
        return Ok((streams, messages));
    };
    let stream: Uuid = sqlx::query_scalar(
        "INSERT INTO live_streams (owner_id, title) VALUES ($1, $2) RETURNING id",
    )
    .bind(host)
    .bind(catalog::pick(&catalog::LIVE_TITLES, creators.len()))
    .fetch_one(db)
    .await?;
    streams += 1;

    let converter = FfmpegLiveConverter::new(media.ffmpeg(), ffprobe);
    let dir = std::env::temp_dir().join(format!("circleup-seed-live-{}", Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir)?;
    let mut window = Vec::new();
    for seq in 0..3 {
        let chunk = media.path(Asset::LongVideo { variant: seq as u8 })?;
        let out = dir.join(format!("{seq}.ts"));
        let duration_ms = converter.to_segment(&chunk, &out).await?;
        let key = format!("live/{stream}/{}", segment_file(seq));
        storage
            .upload(&key, "video/mp2t", std::fs::read(&out)?)
            .await?;
        sqlx::query(
            "INSERT INTO live_segments (stream_id, seq, key, duration_ms, sha256)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(stream)
        .bind(seq)
        .bind(&key)
        .bind(duration_ms)
        .bind(format!("seed-{seq}"))
        .execute(db)
        .await?;
        window.push(PlaylistSegment { seq, duration_ms });
    }
    let _ = std::fs::remove_dir_all(&dir);
    sqlx::query("UPDATE live_streams SET last_seq = 2, last_segment_at = now() WHERE id = $1")
        .bind(stream)
        .execute(db)
        .await?;
    storage
        .upload(
            &format!("live/{stream}/index.m3u8"),
            "application/vnd.apple.mpegurl",
            live_playlist(&window, false).into_bytes(),
        )
        .await?;
    messages += seed_chat(db, stream, everyone, creators.len(), "0 days").await?;
    for viewer in everyone.iter().skip(1).take(3) {
        sqlx::query("INSERT INTO live_viewers (stream_id, viewer_id) VALUES ($1, $2)")
            .bind(stream)
            .bind(viewer)
            .execute(db)
            .await?;
    }
    Ok((streams, messages))
}

/// A few chat lines from different people, a minute apart, `ago` in the past.
async fn seed_chat(
    db: &PgPool,
    stream: Uuid,
    everyone: &[Uuid],
    salt: usize,
    ago: &str,
) -> anyhow::Result<usize> {
    let n = 4 + salt % 3;
    for i in 0..n {
        sqlx::query(
            "INSERT INTO live_chat_messages (stream_id, author_id, body, created_at)
             VALUES ($1, $2, $3, now() - $4::interval + make_interval(mins => $5))",
        )
        .bind(stream)
        .bind(everyone[(salt + i) % everyone.len()])
        .bind(catalog::pick(&catalog::LIVE_CHAT, salt + i))
        .bind(ago)
        .bind(i as i32)
        .execute(db)
        .await?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use circleup_backend::features::ads::policy::{CampaignInput, CreativeInput};
    use circleup_backend::features::stores::policy as store_policy;

    #[test]
    fn shop_catalog_passes_the_api_validators() {
        let now = chrono::Utc::now();
        for (si, store) in shop_catalog::STORES.iter().enumerate() {
            store_policy::clean_name(store.name).unwrap();
            assert!(!store.products.is_empty() && store.products.len() <= 10);
            for (pi, p) in store.products.iter().enumerate() {
                store_policy::clean_title(p.title).unwrap();
                store_policy::check_price(p.price_minor).unwrap();
                store_policy::check_stock(p.stock).unwrap();
                store_policy::check_url(&shop_catalog::product_url(si, pi)).unwrap();
            }
        }
        for (ci, c) in shop_catalog::CAMPAIGNS.iter().enumerate() {
            CampaignInput {
                name: c.name.into(),
                objective: c.objective.into(),
                daily_budget: c.daily_budget,
                total_budget: c.total_budget,
                starts_at: None,
                ends_at: None,
                placements: None,
                keywords: c.keywords.iter().map(|k| k.to_string()).collect(),
            }
            .validate(now)
            .unwrap();
            CreativeInput {
                video_id: Some(Uuid::nil()),
                post_id: None,
                headline: c.headline.into(),
                cta: c.cta.into(),
                product_id: None,
            }
            .validate()
            .unwrap();
            // A week of seeded spend fits the budget and leaves room today.
            let spent: i64 = (1..=shop_catalog::STATS_DAYS)
                .map(|d| shop_catalog::day_spend(c, shop_catalog::day_traffic(ci, d), 1, 10))
                .sum();
            assert!(spent < c.total_budget, "{}", c.name);
        }
        let escrow: i64 = shop_catalog::CAMPAIGNS.iter().map(|c| c.total_budget).sum();
        assert!(escrow <= shop_catalog::CREATOR_CREDITS);
    }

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
