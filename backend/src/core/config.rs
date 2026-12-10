//! Typed application configuration, loaded once at startup from the environment.
//!
//! Every value has exactly one source: an environment variable (optionally
//! seeded from `backend/.env` in local dev). See `backend/.env.example` for the
//! full list with descriptions.

use std::env;

use crate::core::error::AppError;

#[derive(Debug, Clone)]
pub struct Config {
    /// TCP port the HTTP server binds to.
    pub port: u16,
    /// Public base URL of this server as reachable by clients (no trailing
    /// slash). Used to build local-storage media URLs in dev. iOS simulator:
    /// `http://localhost:8080`; Android emulator: `http://10.0.2.2:8080`;
    /// physical device: `http://<your-LAN-ip>:8080`.
    pub public_url: String,
    /// `RUST_LOG`-style filter string.
    pub log_filter: String,
    /// Emit logs as JSON (true in prod, pretty in dev).
    pub log_json: bool,

    /// Postgres connection string. The *only* knob needed to point at a
    /// different database (local Docker, Neon, Supabase, RDS, ...).
    pub database_url: String,
    pub db_max_connections: u32,
    /// Run `migrations/` on boot. Disable to run them as a separate deploy step.
    pub run_migrations_on_start: bool,

    pub jwt: JwtConfig,
    pub google_oauth: GoogleOAuthConfig,
    pub storage: StorageConfig,
    pub video: VideoLimits,
    pub pods: PodLimits,
    /// Wallet, superlikes, earnings (TEST MODE ONLY). See `features::wallet::config`.
    pub wallet: crate::features::wallet::config::WalletConfig,

    /// Transcoding worker (`features::video_pipeline`): binaries and poll interval.
    pub ffmpeg_path: String,
    pub ffprobe_path: String,
    pub worker_poll_secs: u64,
    /// Lifetime of signed `/media` URLs for private/unlisted media
    /// (`MEDIA_TOKEN_TTL_SECS`, default 1 hour).
    pub media_token_ttl_secs: u64,

    /// Ads / test credits (`ADS_*`), see `features::ads::config`.
    pub ads: crate::features::ads::config::AdsConfig,
}

#[derive(Debug, Clone)]
pub struct JwtConfig {
    /// HMAC signing secret. MUST be long and random in production.
    pub secret: String,
    /// Access token lifetime in seconds.
    pub access_ttl_secs: i64,
    /// Refresh token lifetime in seconds.
    pub refresh_ttl_secs: i64,
    /// `iss` / `aud` claim value.
    pub issuer: String,
}

#[derive(Debug, Clone)]
pub struct GoogleOAuthConfig {
    /// OAuth 2.0 client ID — also the expected `aud` of Google ID tokens.
    pub client_id: String,
    /// Client secret. Only needed for the auth-code flow; kept here so it lives
    /// in exactly one place.
    pub client_secret: String,
}

#[derive(Debug, Clone)]
pub struct StorageConfig {
    /// Cloudflare account ID — used to build the R2 endpoint URL.
    pub r2_account_id: String,
    pub r2_access_key_id: String,
    pub r2_secret_access_key: String,
    pub r2_bucket: String,
    /// Public base URL for objects (R2 public bucket URL or a custom domain),
    /// used by `StorageService::get_url`.
    pub public_base_url: String,
    /// Presigned upload URL lifetime in seconds.
    pub presign_ttl_secs: u64,
    /// Directory the local dev storage backend writes to (used when R2 is not
    /// configured, and as the first tier of the hybrid backend).
    pub local_dir: String,
    /// `STORAGE_LOCAL_FIRST` (default `false`): with R2 configured, serve files
    /// found under `local_dir` locally and fall back to R2 for the rest; new
    /// uploads stay on disk. Dev only. Ignored when R2 is not configured.
    pub local_first: bool,
}

/// Which [`crate::core::storage::StorageService`] implementation to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StorageBackend {
    /// Cloudflare R2 only (production).
    R2,
    /// Local disk only, served at `/media` (R2 not configured).
    Local,
    /// Local disk first, R2 fallback (`STORAGE_LOCAL_FIRST=true` + R2).
    Hybrid,
}

/// Upload limits for the `videos` slice (and the transcoder, which re-checks
/// duration after `ffprobe`).
#[derive(Debug, Clone)]
pub struct VideoLimits {
    /// Largest accepted source upload (`VIDEO_MAX_BYTES`).
    pub max_bytes: u64,
    /// Longest accepted long video, in seconds (`VIDEO_MAX_SECS`).
    pub max_secs: u32,
    /// Longest accepted reel, in seconds (`REEL_MAX_SECS`).
    pub reel_max_secs: u32,
}

impl Default for VideoLimits {
    fn default() -> Self {
        Self {
            max_bytes: 1024 * 1024 * 1024,
            max_secs: 15 * 60,
            reel_max_secs: 90,
        }
    }
}

/// Pods anti-spam limits.
#[derive(Debug, Clone)]
pub struct PodLimits {
    /// Messages one user may send to one channel per window (`PODS_MSG_RATE_COUNT`).
    pub msg_rate_count: u32,
    /// Window length in seconds (`PODS_MSG_RATE_WINDOW_SECS`).
    pub msg_rate_window_secs: u64,
}

impl Default for PodLimits {
    fn default() -> Self {
        Self {
            msg_rate_count: 10,
            msg_rate_window_secs: 10,
        }
    }
}

impl StorageConfig {
    /// S3-compatible endpoint for this account's R2.
    pub fn r2_endpoint(&self) -> String {
        format!("https://{}.r2.cloudflarestorage.com", self.r2_account_id)
    }

    /// Use real Cloudflare R2 when credentials are present; otherwise fall back
    /// to on-disk local storage served by this server (dev convenience).
    pub fn use_r2(&self) -> bool {
        !self.r2_access_key_id.is_empty() && !self.r2_secret_access_key.is_empty()
    }

    /// The backend this config selects. `local_first` only matters when R2 is
    /// configured; without R2 it is plain local storage either way.
    pub fn backend(&self) -> StorageBackend {
        match (self.use_r2(), self.local_first) {
            (true, true) => StorageBackend::Hybrid,
            (true, false) => StorageBackend::R2,
            (false, _) => StorageBackend::Local,
        }
    }

    /// Read the storage settings through `get` (the environment in
    /// [`Config::from_env`]; a map in tests). `get` returns `None` for unset or
    /// empty variables.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, AppError> {
        Ok(Self {
            r2_account_id: get("R2_ACCOUNT_ID").unwrap_or_default(),
            r2_access_key_id: get("R2_ACCESS_KEY_ID").unwrap_or_default(),
            r2_secret_access_key: get("R2_SECRET_ACCESS_KEY").unwrap_or_default(),
            r2_bucket: get("R2_BUCKET").unwrap_or_else(|| "circleup-dev".into()),
            public_base_url: get("R2_PUBLIC_BASE_URL").unwrap_or_default(),
            presign_ttl_secs: parse_value("R2_PRESIGN_TTL_SECS", get("R2_PRESIGN_TTL_SECS"), 900)?,
            local_dir: get("LOCAL_STORAGE_DIR").unwrap_or_else(|| "./uploads".into()),
            local_first: parse_value("STORAGE_LOCAL_FIRST", get("STORAGE_LOCAL_FIRST"), false)?,
        })
    }
}

impl Config {
    pub fn from_env() -> Result<Self, AppError> {
        let port = parse_or("PORT", 8080)?;
        Ok(Self {
            port,
            public_url: opt("PUBLIC_URL")
                .unwrap_or_else(|| format!("http://localhost:{port}"))
                .trim_end_matches('/')
                .to_string(),
            log_filter: opt("RUST_LOG").unwrap_or_else(|| "info,circleup_backend=debug".into()),
            log_json: parse_or("LOG_JSON", false)?,

            database_url: req("DATABASE_URL")?,
            db_max_connections: parse_or("DATABASE_MAX_CONNECTIONS", 10)?,
            run_migrations_on_start: parse_or("RUN_MIGRATIONS_ON_START", true)?,

            jwt: JwtConfig {
                secret: req("JWT_SECRET")?,
                access_ttl_secs: parse_or("JWT_ACCESS_TTL_SECS", 900)?, // 15m
                refresh_ttl_secs: parse_or("JWT_REFRESH_TTL_SECS", 60 * 60 * 24 * 30)?, // 30d
                issuer: opt("JWT_ISSUER").unwrap_or_else(|| "circleup".into()),
            },

            google_oauth: GoogleOAuthConfig {
                client_id: opt("GOOGLE_CLIENT_ID").unwrap_or_default(),
                client_secret: opt("GOOGLE_CLIENT_SECRET").unwrap_or_default(),
            },

            storage: StorageConfig::from_lookup(opt)?,
            wallet: crate::features::wallet::config::WalletConfig::from_lookup(opt)?,

            video: {
                let d = VideoLimits::default();
                VideoLimits {
                    max_bytes: parse_or("VIDEO_MAX_BYTES", d.max_bytes)?,
                    max_secs: parse_or("VIDEO_MAX_SECS", d.max_secs)?,
                    reel_max_secs: parse_or("REEL_MAX_SECS", d.reel_max_secs)?,
                }
            },
            pods: {
                let d = PodLimits::default();
                PodLimits {
                    msg_rate_count: parse_or("PODS_MSG_RATE_COUNT", d.msg_rate_count)?,
                    msg_rate_window_secs: parse_or(
                        "PODS_MSG_RATE_WINDOW_SECS",
                        d.msg_rate_window_secs,
                    )?,
                }
            },
            ffmpeg_path: opt("FFMPEG_PATH").unwrap_or_else(|| "ffmpeg".into()),
            ffprobe_path: opt("FFPROBE_PATH").unwrap_or_else(|| "ffprobe".into()),
            worker_poll_secs: parse_or("WORKER_POLL_SECS", 5)?,
            media_token_ttl_secs: parse_or("MEDIA_TOKEN_TTL_SECS", 3600)?,
            ads: crate::features::ads::config::AdsConfig::from_env()?,
        })
    }
}

fn req(key: &str) -> Result<String, AppError> {
    env::var(key).map_err(|_| AppError::Config(format!("missing required env var: {key}")))
}

fn opt(key: &str) -> Option<String> {
    env::var(key).ok().filter(|v| !v.is_empty())
}

fn parse_or<T>(key: &str, default: T) -> Result<T, AppError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    parse_value(key, opt(key), default)
}

/// Parse an optional raw value, naming `key` in the error.
fn parse_value<T>(key: &str, raw: Option<String>, default: T) -> Result<T, AppError>
where
    T: std::str::FromStr,
    T::Err: std::fmt::Display,
{
    match raw {
        Some(v) => v
            .parse::<T>()
            .map_err(|e| AppError::Config(format!("invalid {key}: {e}"))),
        None => Ok(default),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
                .filter(|v| !v.is_empty())
        }
    }

    const R2: &[(&str, &str)] = &[
        ("R2_ACCOUNT_ID", "acct"),
        ("R2_ACCESS_KEY_ID", "fake-id"),
        ("R2_SECRET_ACCESS_KEY", "fake-secret"),
    ];

    #[test]
    fn storage_local_first_defaults_off() {
        let cfg = StorageConfig::from_lookup(lookup(R2)).unwrap();
        assert!(!cfg.local_first);
        assert_eq!(cfg.backend(), StorageBackend::R2);
    }

    #[test]
    fn storage_without_r2_is_plain_local() {
        let cfg = StorageConfig::from_lookup(lookup(&[])).unwrap();
        assert_eq!(cfg.backend(), StorageBackend::Local);
        assert_eq!(cfg.local_dir, "./uploads");
    }

    #[test]
    fn storage_local_first_with_r2_is_hybrid() {
        const ENV: &[(&str, &str)] = &[
            ("R2_ACCOUNT_ID", "acct"),
            ("R2_ACCESS_KEY_ID", "fake-id"),
            ("R2_SECRET_ACCESS_KEY", "fake-secret"),
            ("STORAGE_LOCAL_FIRST", "true"),
        ];
        let cfg = StorageConfig::from_lookup(lookup(ENV)).unwrap();
        assert!(cfg.local_first);
        assert_eq!(cfg.backend(), StorageBackend::Hybrid);
    }

    #[test]
    fn storage_local_first_without_r2_falls_back_to_plain_local() {
        let cfg = StorageConfig::from_lookup(lookup(&[("STORAGE_LOCAL_FIRST", "true")])).unwrap();
        assert!(cfg.local_first);
        assert_eq!(cfg.backend(), StorageBackend::Local);
    }

    #[test]
    fn storage_local_first_explicit_false_keeps_r2() {
        const ENV: &[(&str, &str)] = &[
            ("R2_ACCESS_KEY_ID", "fake-id"),
            ("R2_SECRET_ACCESS_KEY", "fake-secret"),
            ("STORAGE_LOCAL_FIRST", "false"),
        ];
        let cfg = StorageConfig::from_lookup(lookup(ENV)).unwrap();
        assert_eq!(cfg.backend(), StorageBackend::R2);
    }

    #[test]
    fn storage_local_first_rejects_garbage() {
        let err = StorageConfig::from_lookup(lookup(&[("STORAGE_LOCAL_FIRST", "yes please")]))
            .unwrap_err();
        assert!(err.to_string().contains("STORAGE_LOCAL_FIRST"), "{err}");
    }

    #[test]
    fn video_limits_default_to_spec_values() {
        let limits = VideoLimits::default();
        assert_eq!(limits.max_bytes, 1024 * 1024 * 1024);
        assert_eq!(limits.max_secs, 900);
        assert_eq!(limits.reel_max_secs, 90);
    }

    #[test]
    fn pod_limits_default_to_ten_messages_per_ten_seconds() {
        let limits = PodLimits::default();
        assert_eq!(limits.msg_rate_count, 10);
        assert_eq!(limits.msg_rate_window_secs, 10);
    }
}
