//! `AppState` — the shared handle every handler receives via `State<AppState>`.
//!
//! It is a thin `Arc` newtype: cloning is cheap (bumps a refcount) and it holds
//! the DB pool, parsed config, and the storage service behind its trait.

use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::auth::provider::{AuthProviderRegistry, GoogleAuthProvider};
use crate::core::config::{Config, StorageBackend, StorageConfig};
use crate::core::db;
use crate::core::error::AppError;
use crate::core::rate_limit::RateLimiter;
use crate::core::realtime::{InProcessHub, RealtimeHub};
use crate::core::storage::{
    hybrid::HybridStorage, local::LocalStorage, r2::R2Storage, StorageService,
};
use crate::features::wallet::chain::ChainVerifier;
use crate::features::wallet::services::{build_chain_verifier, WalletServices};

#[derive(Clone)]
pub struct AppState(Arc<Inner>);

struct Inner {
    config: Config,
    db: PgPool,
    storage: Arc<dyn StorageService>,
    auth_providers: AuthProviderRegistry,
    realtime: Arc<dyn RealtimeHub>,
    /// Pod message sends per (user, channel).
    pod_message_limiter: RateLimiter<(Uuid, Uuid)>,
    wallet: WalletServices,
}

impl AppState {
    /// Build state from config: connect the pool, construct the storage client,
    /// and register OAuth providers.
    pub async fn bootstrap(config: Config) -> Result<Self, AppError> {
        let db = db::connect(&config).await?;

        let storage = build_storage(&config.storage, &config.public_url).await;

        let mut auth_providers = AuthProviderRegistry::new();
        auth_providers.register(Arc::new(GoogleAuthProvider::new(
            config.google_oauth.client_id.clone(),
        )));
        let chain = build_chain_verifier(&config.wallet);
        Ok(Self::assemble(config, db, storage, auth_providers, chain))
    }

    /// Build state from parts — used by integration tests. The chain verifier
    /// comes from config (the mock unless `WALLET_CHAIN_VERIFIER=testnet`).
    pub fn from_parts(config: Config, db: PgPool, storage: Arc<dyn StorageService>) -> Self {
        let chain = build_chain_verifier(&config.wallet);
        Self::from_parts_with_chain(config, db, storage, chain)
    }

    /// Like [`AppState::from_parts`], with an explicit chain verifier.
    pub fn from_parts_with_chain(
        config: Config,
        db: PgPool,
        storage: Arc<dyn StorageService>,
        chain: Arc<dyn ChainVerifier>,
    ) -> Self {
        let mut auth_providers = AuthProviderRegistry::new();
        auth_providers.register(Arc::new(GoogleAuthProvider::new(
            config.google_oauth.client_id.clone(),
        )));
        Self::assemble(config, db, storage, auth_providers, chain)
    }

    fn assemble(
        config: Config,
        db: PgPool,
        storage: Arc<dyn StorageService>,
        auth_providers: AuthProviderRegistry,
        chain: Arc<dyn ChainVerifier>,
    ) -> Self {
        let pod_message_limiter = RateLimiter::new(
            config.pods.msg_rate_count,
            Duration::from_secs(config.pods.msg_rate_window_secs),
        );
        let wallet = WalletServices::new(&config.wallet, chain);
        Self(Arc::new(Inner {
            config,
            db,
            storage,
            auth_providers,
            realtime: Arc::new(InProcessHub::default()),
            pod_message_limiter,
            wallet,
        }))
    }

    pub fn config(&self) -> &Config {
        &self.0.config
    }

    pub fn db(&self) -> &PgPool {
        &self.0.db
    }

    pub fn storage(&self) -> &Arc<dyn StorageService> {
        &self.0.storage
    }

    pub fn auth_providers(&self) -> &AuthProviderRegistry {
        &self.0.auth_providers
    }

    /// The realtime pub/sub hub (WebSocket fan-out, presence).
    pub fn realtime(&self) -> &Arc<dyn RealtimeHub> {
        &self.0.realtime
    }

    pub fn pod_message_limiter(&self) -> &RateLimiter<(Uuid, Uuid)> {
        &self.0.pod_message_limiter
    }

    pub fn wallet(&self) -> &WalletServices {
        &self.0.wallet
    }
}

/// Construct the storage backend selected by [`StorageConfig::backend`].
/// `public_url` is this server's base URL, used for local `/media` URLs.
pub async fn build_storage(cfg: &StorageConfig, public_url: &str) -> Arc<dyn StorageService> {
    let local = || LocalStorage::new(&cfg.local_dir, public_url, cfg.presign_ttl_secs);
    match cfg.backend() {
        StorageBackend::R2 => {
            tracing::info!(bucket = %cfg.r2_bucket, "storage: Cloudflare R2");
            Arc::new(R2Storage::new(cfg).await)
        }
        StorageBackend::Hybrid => {
            tracing::warn!(
                dir = %cfg.local_dir,
                bucket = %cfg.r2_bucket,
                "storage: local disk first, R2 fallback (STORAGE_LOCAL_FIRST=true) — dev only; uploads stay local"
            );
            Arc::new(HybridStorage::new(
                local(),
                Arc::new(R2Storage::new(cfg).await),
            ))
        }
        StorageBackend::Local => {
            if cfg.local_first {
                tracing::warn!("STORAGE_LOCAL_FIRST=true ignored: R2 is not configured");
            }
            tracing::warn!(
                dir = %cfg.local_dir,
                "storage: local disk (R2 not configured) — set R2_* env vars for production"
            );
            Arc::new(local())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::StorageConfig;

    /// Fake, never-used credentials: building the R2 client does no I/O.
    fn cfg(local_first: bool, with_r2: bool, dir: &str) -> StorageConfig {
        let r2 = |v: &str| {
            if with_r2 {
                v.to_string()
            } else {
                String::new()
            }
        };
        StorageConfig {
            r2_account_id: r2("acct"),
            r2_access_key_id: r2("fake-id"),
            r2_secret_access_key: r2("fake-secret"),
            r2_bucket: "bucket".into(),
            public_base_url: "https://r2.example.test".into(),
            presign_ttl_secs: 900,
            local_dir: dir.into(),
            local_first,
        }
    }

    #[tokio::test]
    async fn build_storage_r2_only_by_default() {
        let s = build_storage(&cfg(false, true, "./unused"), "http://api.test").await;
        assert!(!s.serves_media());
        assert_eq!(s.get_url("a.jpg"), "https://r2.example.test/a.jpg");
    }

    #[tokio::test]
    async fn build_storage_plain_local_without_r2_even_if_flag_on() {
        let s = build_storage(&cfg(true, false, "./unused"), "http://api.test").await;
        assert!(s.serves_media());
        assert_eq!(s.get_url("a.jpg"), "http://api.test/media/a.jpg");
    }

    #[tokio::test]
    async fn build_storage_hybrid_when_flag_on_with_r2() {
        let dir = std::env::temp_dir().join(format!("circleup-state-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("here.jpg"), b"x").unwrap();
        let s = build_storage(&cfg(true, true, dir.to_str().unwrap()), "http://api.test").await;
        let (local, remote) = (s.get_url("here.jpg"), s.get_url("gone.jpg"));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(s.serves_media());
        assert_eq!(local, "http://api.test/media/here.jpg");
        assert_eq!(remote, "https://r2.example.test/gone.jpg");
    }
}
