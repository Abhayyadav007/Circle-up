//! One-off: generate image variants (thumb 320 px, medium 1080 px JPEG) for
//! posts created before variants existed (`image_thumb_key IS NULL`).
//!
//! ```sh
//! cargo run --bin backfill_variants -- --database-url postgres://localhost/circleup_dev --yes
//! cargo run --bin backfill_variants -- --database-url <url> --yes --limit 500
//! ```
//!
//! Safety, like the `seed` tool:
//! * The database URL is taken **only** from `--database-url`, never from
//!   `DATABASE_URL`/`.env`, and `--yes` is required.
//! * Storage comes from the usual env config (`R2_*`, `LOCAL_STORAGE_DIR`,
//!   `STORAGE_LOCAL_FIRST`, optionally via `.env`) so originals are read from
//!   where the API serves them; `--media-dir` forces local-disk storage.
//! * Idempotent: posts that already have variants are skipped; a post whose
//!   original is missing or not an image is logged and left `null`.
//! * Run migrations first (0010 adds the columns); this tool does not migrate.

use circleup_backend::core::config::StorageConfig;
use circleup_backend::core::state::build_storage;
use circleup_backend::features::posts::variants;
use sqlx::postgres::PgPoolOptions;

const USAGE: &str = "usage: backfill_variants --database-url <url> --yes [--limit <n>] \
[--media-dir <dir>] [--schema <name>]";

#[derive(Debug, Clone, PartialEq, Eq)]
struct Options {
    database_url: String,
    /// Process at most this many posts.
    limit: Option<u64>,
    /// Use this schema (search_path) instead of `public`.
    schema: Option<String>,
    /// Force local-disk storage rooted here.
    media_dir: Option<String>,
}

/// Parse CLI args (without the program name). Refuses to run unless the
/// database URL is given explicitly and `--yes` confirms it.
fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Options, String> {
    let mut url = None;
    let mut yes = false;
    let mut limit = None;
    let mut schema = None;
    let mut media_dir = None;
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
            "--limit" => {
                let n = value("--limit")?;
                limit = Some(n.parse::<u64>().map_err(|_| "--limit must be a number")?);
            }
            "--schema" => {
                let name = value("--schema")?;
                if !is_identifier(&name) {
                    return Err("--schema must be lowercase letters, digits and _".into());
                }
                schema = Some(name);
            }
            "--yes" => yes = true,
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
    Ok(Options {
        database_url,
        limit,
        schema,
        media_dir,
    })
}

fn is_identifier(name: &str) -> bool {
    name.len() <= 63
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Hide the password in a connection URL before printing it.
fn redact(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return "***".into();
    };
    match rest.split_once('@') {
        Some((creds, host)) if creds.contains(':') => {
            let user = creds.split(':').next().unwrap_or_default();
            format!("{scheme}://{user}:***@{host}")
        }
        _ => url.to_string(),
    }
}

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
        eprintln!("backfill_variants failed: {e:#}");
        std::process::exit(1);
    }
}

async fn run(opts: Options) -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "warn".into()),
        )
        .init();
    // `.env` only supplies storage settings; the DB comes from the flag.
    let _ = dotenvy::dotenv();
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let mut storage_cfg = StorageConfig::from_lookup(env)?;
    if let Some(dir) = opts.media_dir.clone() {
        // Force plain local storage rooted at `dir`.
        storage_cfg.r2_access_key_id.clear();
        storage_cfg.r2_secret_access_key.clear();
        storage_cfg.local_dir = dir;
    }
    let public_url = env("PUBLIC_URL").unwrap_or_else(|| "http://localhost:8080".into());
    let storage = build_storage(&storage_cfg, &public_url).await;

    println!("backfill_variants: target {}", redact(&opts.database_url));
    let mut pool = PgPoolOptions::new().max_connections(2);
    if let Some(schema) = opts.schema.clone() {
        println!("backfill_variants: schema {schema}");
        pool = pool.after_connect(move |conn, _| {
            let sql = format!("SET search_path TO {schema}, public");
            Box::pin(async move {
                sqlx::Executor::execute(conn, sql.as_str()).await?;
                Ok(())
            })
        });
    }
    let db = pool.connect(&opts.database_url).await?;
    let report = variants::backfill(&db, storage.as_ref(), opts.limit).await?;
    db.close().await;
    println!(
        "backfill_variants: {} processed, {} generated, {} failed (see warnings)",
        report.processed, report.generated, report.failed
    );
    Ok(())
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
    fn refuses_without_yes_and_redacts_the_password() {
        let err = parse_args(args(&["--database-url", "postgres://u:pw@h/db"])).unwrap_err();
        assert!(err.contains("--yes"), "{err}");
        assert!(!err.contains("pw@"), "{err}");
    }

    #[test]
    fn refuses_non_postgres_urls_and_bad_values() {
        assert!(parse_args(args(&["--database-url", "mysql://h/db", "--yes"])).is_err());
        assert!(parse_args(args(&[
            "--database-url",
            "postgres://h/db",
            "--yes",
            "--limit",
            "x"
        ]))
        .is_err());
        assert!(parse_args(args(&[
            "--database-url",
            "postgres://h/db",
            "--yes",
            "--schema",
            "Bad;"
        ]))
        .is_err());
        assert!(parse_args(args(&[
            "--database-url",
            "postgres://h/db",
            "--yes",
            "--what"
        ]))
        .is_err());
    }

    #[test]
    fn accepts_url_yes_and_options() {
        let o = parse_args(args(&[
            "--database-url",
            "postgres://h/db",
            "--yes",
            "--limit",
            "50",
            "--schema",
            "s_1",
            "--media-dir",
            "/tmp/m",
        ]))
        .unwrap();
        assert_eq!(
            o,
            Options {
                database_url: "postgres://h/db".into(),
                limit: Some(50),
                schema: Some("s_1".into()),
                media_dir: Some("/tmp/m".into()),
            }
        );
    }

    #[test]
    fn redacts_passwords_only() {
        assert_eq!(
            redact("postgres://u:secret@h:5432/db"),
            "postgres://u:***@h:5432/db"
        );
        assert_eq!(redact("postgres://h/db"), "postgres://h/db");
    }
}
