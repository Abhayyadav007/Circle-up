//! On-disk storage backend, served by this server at `/media/{key}`.
//!
//! Used automatically in local dev when R2 credentials are not configured, so a
//! new contributor can exercise the full image-post flow without a Cloudflare
//! account. **Not for production** — no CDN, no redundancy.

use std::path::{Path, PathBuf};

use async_trait::async_trait;
use tokio::fs;

use crate::core::error::AppError;

use super::{ObjectMeta, PresignedUpload, StorageService};

#[derive(Clone)]
pub struct LocalStorage {
    root: PathBuf,
    /// e.g. `http://localhost:8080` — this server, as reachable by the client.
    public_url: String,
    presign_ttl_secs: u64,
}

impl LocalStorage {
    pub fn new(dir: &str, public_url: &str, presign_ttl_secs: u64) -> Self {
        Self {
            root: PathBuf::from(dir),
            public_url: public_url.trim_end_matches('/').to_string(),
            presign_ttl_secs,
        }
    }

    /// Resolve a key to a path, refusing anything that escapes `root`.
    fn path_for(&self, key: &str) -> Result<PathBuf, AppError> {
        if key.is_empty() || key.contains("..") || key.starts_with('/') || key.contains('\\') {
            return Err(AppError::bad_request("invalid object key"));
        }
        Ok(self.root.join(key))
    }

    /// Whether `key` is a regular file under the root. Invalid keys (e.g. ones
    /// trying to escape the root) are never contained.
    pub fn contains(&self, key: &str) -> bool {
        self.path_for(key).is_ok_and(|p| p.is_file())
    }
}

#[async_trait]
impl StorageService for LocalStorage {
    async fn upload(
        &self,
        key: &str,
        _content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<String, AppError> {
        let path = self.path_for(key)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .await
                .map_err(|e| AppError::Storage(format!("mkdir failed: {e}")))?;
        }
        fs::write(&path, &bytes)
            .await
            .map_err(|e| AppError::Storage(format!("write failed: {e}")))?;
        Ok(key.to_string())
    }

    async fn presign_upload(
        &self,
        key: &str,
        content_type: &str,
    ) -> Result<PresignedUpload, AppError> {
        // "Presigned" here just means: PUT the bytes to our own /media route.
        Ok(PresignedUpload {
            url: format!("{}/media/{}", self.public_url, key),
            method: "PUT",
            headers: vec![("content-type".to_string(), content_type.to_string())],
            key: key.to_string(),
            expires_in: self.presign_ttl_secs,
        })
    }

    fn get_url(&self, key: &str) -> String {
        format!("{}/media/{}", self.public_url, key)
    }

    async fn delete(&self, key: &str) -> Result<(), AppError> {
        let path = self.path_for(key)?;
        match fs::remove_file(&path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::Storage(format!("delete failed: {e}"))),
        }
    }

    async fn delete_prefix(&self, prefix: &str) -> Result<(), AppError> {
        let path = self.path_for(prefix.trim_end_matches('/'))?;
        match fs::remove_dir_all(&path).await {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(AppError::Storage(format!("delete failed: {e}"))),
        }
    }

    async fn fetch(&self, key: &str) -> Result<Option<(Vec<u8>, String)>, AppError> {
        let path = self.path_for(key)?;
        match fs::read(&path).await {
            Ok(bytes) => Ok(Some((bytes, content_type_for(&path)))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(AppError::Storage(format!("read failed: {e}"))),
        }
    }

    async fn stat(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        let path = self.path_for(key)?;
        match fs::metadata(&path).await {
            Ok(meta) if meta.is_file() => {
                let nanos = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                Ok(Some(ObjectMeta {
                    len: meta.len(),
                    content_type: content_type_for(&path),
                    version: format!("{:x}-{nanos:x}", meta.len()),
                }))
            }
            Ok(_) => Ok(None),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(AppError::Storage(format!("stat failed: {e}"))),
        }
    }

    async fn fetch_range(
        &self,
        key: &str,
        start: u64,
        end: u64,
    ) -> Result<Option<Vec<u8>>, AppError> {
        use tokio::io::{AsyncReadExt, AsyncSeekExt};
        let path = self.path_for(key)?;
        let mut file = match fs::File::open(&path).await {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(AppError::Storage(format!("open failed: {e}"))),
        };
        let io = |e: std::io::Error| AppError::Storage(format!("read failed: {e}"));
        let len = file.metadata().await.map_err(io)?.len();
        if len == 0 || start >= len || start > end {
            return Ok(Some(Vec::new()));
        }
        let end = end.min(len - 1);
        file.seek(std::io::SeekFrom::Start(start))
            .await
            .map_err(io)?;
        let mut buf = vec![0; (end - start + 1) as usize];
        file.read_exact(&mut buf).await.map_err(io)?;
        Ok(Some(buf))
    }

    fn signed_read_url(&self, key: &str, token: &str) -> Option<String> {
        Some(format!("{}/media/s/{token}/{key}", self.public_url))
    }

    fn signed_upload_url(&self, key: &str, token: &str) -> Option<String> {
        Some(format!("{}/media/s/{token}/{key}", self.public_url))
    }

    fn serves_media(&self) -> bool {
        true
    }
}

fn content_type_for(path: &Path) -> String {
    match path.extension().and_then(|e| e.to_str()) {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("gif") => "image/gif",
        // HLS output of the transcoder: players reject octet-stream playlists.
        Some("m3u8") => "application/vnd.apple.mpegurl",
        Some("ts") => "video/mp2t",
        Some("m4s") => "video/iso.segment",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        _ => "application/octet-stream",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn download_reads_stored_bytes_and_none_when_missing() {
        let dir = std::env::temp_dir().join(format!("circleup-local-{}", uuid::Uuid::new_v4()));
        let s = LocalStorage::new(dir.to_str().unwrap(), "http://x", 900);
        s.upload("posts/u/a.jpg", "image/jpeg", b"abc".to_vec())
            .await
            .unwrap();
        let got = s.download("posts/u/a.jpg").await.unwrap();
        let missing = s.download("posts/u/b.jpg").await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got.as_deref(), Some(&b"abc"[..]));
        assert!(missing.is_none());
    }
}
