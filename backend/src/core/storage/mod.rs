//! Object storage abstraction.
//!
//! Handlers and repositories depend only on the [`StorageService`] trait, never
//! on `aws-sdk-s3` directly. Swapping Cloudflare R2 for S3 / GCS / a local disk
//! is a new `impl StorageService` plus one line in [`AppState::bootstrap`].
//!
//! The preferred upload path is **presigned PUT URLs**: the client uploads
//! straight to R2 and only tells our API the resulting object key. Large image
//! bytes never pass through the Axum process.
//!
//! When R2 credentials are absent (fresh clone, no Cloudflare account yet) the
//! app falls back to [`local::LocalStorage`]: files are written to disk and
//! served by this server at `/media/{key}`. The client flow is identical — the
//! presigned URL just points back at us instead of R2.
//!
//! In dev, `STORAGE_LOCAL_FIRST=true` together with R2 credentials selects
//! [`hybrid::HybridStorage`]: local disk first, R2 as fallback, so locally
//! seeded media and older R2-only objects both resolve. Uploads stay local and
//! deletes hit both tiers. The flag defaults to `false`, leaving production on
//! plain R2. Backend selection lives in
//! [`crate::core::config::StorageConfig::backend`].

pub mod hybrid;
pub mod local;
pub mod r2;

use async_trait::async_trait;

use crate::core::error::AppError;

/// Size, type and version of a stored object (for `HEAD`, `ETag`, ranges).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectMeta {
    pub len: u64,
    pub content_type: String,
    /// Changes whenever the object is rewritten (`ETag` input).
    pub version: String,
}

/// A presigned request the client can execute directly against the bucket.
#[derive(Debug, Clone, serde::Serialize)]
pub struct PresignedUpload {
    /// Fully-qualified URL to `PUT` the bytes to.
    pub url: String,
    /// HTTP method (always `PUT` for now).
    pub method: &'static str,
    /// Headers the client must echo back on the upload request.
    pub headers: Vec<(String, String)>,
    /// The object key to send back to our API once the upload completes.
    pub key: String,
    /// Seconds until `url` stops working.
    pub expires_in: u64,
}

#[async_trait]
pub trait StorageService: Send + Sync {
    /// Server-side upload (used for small assets / tests). Returns the key.
    async fn upload(
        &self,
        key: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<String, AppError>;

    /// Mint a presigned PUT URL for a client-side upload.
    async fn presign_upload(
        &self,
        key: &str,
        content_type: &str,
    ) -> Result<PresignedUpload, AppError>;

    /// Public URL for a stored object (via the bucket's public domain).
    fn get_url(&self, key: &str) -> String;

    /// Delete an object. Missing objects are not an error.
    async fn delete(&self, key: &str) -> Result<(), AppError>;

    /// Delete every object whose key starts with `prefix` (e.g. all HLS
    /// renditions of one video). Missing objects are not an error. Both real
    /// backends override this; the default no-op only serves test fakes.
    async fn delete_prefix(&self, _prefix: &str) -> Result<(), AppError> {
        Ok(())
    }

    /// Read object bytes + content-type. Only implemented by backends that serve
    /// media *through* this server (local dev). R2 serves objects from its own
    /// public domain, so it returns `None` and the `/media` route 404s.
    async fn fetch(&self, _key: &str) -> Result<Option<(Vec<u8>, String)>, AppError> {
        Ok(None)
    }

    /// Read an object's bytes for server-side processing (e.g. post image
    /// variants). `None` when the object does not exist. Unlike [`fetch`],
    /// this works for every real backend: the default reads through `fetch`
    /// (local disk); R2 overrides it with `GetObject`.
    ///
    /// [`fetch`]: StorageService::fetch
    async fn download(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self.fetch(key).await?.map(|(bytes, _)| bytes))
    }

    /// Metadata of an object served through this server; `None` when missing.
    /// The default derives it from [`StorageService::fetch`].
    async fn stat(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        Ok(self
            .fetch(key)
            .await?
            .map(|(bytes, content_type)| ObjectMeta {
                len: bytes.len() as u64,
                content_type,
                version: format!("{:x}", bytes.len()),
            }))
    }

    /// Bytes `start..=end` of an object served through this server; `None`
    /// when missing. Callers pass a range inside the object's length. The
    /// default slices [`StorageService::fetch`]; local disk seeks instead.
    async fn fetch_range(
        &self,
        key: &str,
        start: u64,
        end: u64,
    ) -> Result<Option<Vec<u8>>, AppError> {
        Ok(self.fetch(key).await?.map(|(bytes, _)| {
            let len = bytes.len() as u64;
            if len == 0 || start >= len {
                return Vec::new();
            }
            bytes[start as usize..=end.min(len - 1) as usize].to_vec()
        }))
    }

    /// `/media/s/<token>/<key>` on this server when it serves `key` itself
    /// (for signed reads of restricted media); `None` otherwise.
    fn signed_read_url(&self, _key: &str, _token: &str) -> Option<String> {
        None
    }

    /// `/media/s/<token>/<key>` when uploads of `key` go to this server's
    /// `PUT /media` route; `None` for backends with their own presigning.
    fn signed_upload_url(&self, _key: &str, _token: &str) -> Option<String> {
        None
    }

    /// Whether this backend accepts uploads at `PUT /media/{key}` (local dev).
    fn serves_media(&self) -> bool {
        false
    }
}

/// An author's avatar URL: from `avatar_key` when set (keys, not URLs, are
/// the source of truth), else the legacy stored `avatar_url` (e.g. a Google
/// profile picture).
pub fn avatar_url(
    storage: &dyn StorageService,
    key: Option<&str>,
    legacy_url: Option<String>,
) -> Option<String> {
    key.map(|k| storage.get_url(k)).or(legacy_url)
}

/// Build a namespaced object key, e.g. `posts/<uuid>/<uuid>.jpg`.
pub fn build_key(prefix: &str, ext: &str) -> String {
    let ext = ext.trim_start_matches('.');
    format!("{prefix}/{}.{ext}", uuid::Uuid::new_v4())
}
