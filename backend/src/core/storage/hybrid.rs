//! Local-first storage with Cloudflare R2 as fallback — **dev only**.
//!
//! Enabled by `STORAGE_LOCAL_FIRST=true` *and* configured R2 credentials (see
//! [`crate::core::config::StorageConfig::backend`]). It lets one dev server
//! show both kinds of media at once: objects seeded/uploaded to the local disk
//! and older objects that only exist in the R2 bucket.
//!
//! | operation                    | behaviour                                   |
//! |------------------------------|---------------------------------------------|
//! | `get_url`                    | local `/media` URL if the file exists, else R2 URL |
//! | `upload` / `presign_upload`  | local disk only — dev uploads never reach R2 |
//! | `fetch` / `serves_media`     | local disk (the `/media` route)             |
//! | `download`                   | local disk, else R2 (server-side processing) |
//! | `delete` / `delete_prefix`   | both tiers; a missing object is not an error |

use std::sync::Arc;

use async_trait::async_trait;

use crate::core::error::AppError;

use super::local::LocalStorage;
use super::{ObjectMeta, PresignedUpload, StorageService};

pub struct HybridStorage {
    local: LocalStorage,
    remote: Arc<dyn StorageService>,
}

impl HybridStorage {
    /// `remote` is R2 in production wiring; any [`StorageService`] in tests.
    pub fn new(local: LocalStorage, remote: Arc<dyn StorageService>) -> Self {
        Self { local, remote }
    }
}

#[async_trait]
impl StorageService for HybridStorage {
    async fn upload(
        &self,
        key: &str,
        content_type: &str,
        bytes: Vec<u8>,
    ) -> Result<String, AppError> {
        self.local.upload(key, content_type, bytes).await
    }

    async fn presign_upload(
        &self,
        key: &str,
        content_type: &str,
    ) -> Result<PresignedUpload, AppError> {
        self.local.presign_upload(key, content_type).await
    }

    fn get_url(&self, key: &str) -> String {
        // A sync stat per URL: fine for a dev-only backend.
        if self.local.contains(key) {
            self.local.get_url(key)
        } else {
            self.remote.get_url(key)
        }
    }

    async fn delete(&self, key: &str) -> Result<(), AppError> {
        // Always attempt both; report the first failure.
        let local = self.local.delete(key).await;
        let remote = self.remote.delete(key).await;
        local.and(remote)
    }

    async fn delete_prefix(&self, prefix: &str) -> Result<(), AppError> {
        let local = self.local.delete_prefix(prefix).await;
        let remote = self.remote.delete_prefix(prefix).await;
        local.and(remote)
    }

    async fn fetch(&self, key: &str) -> Result<Option<(Vec<u8>, String)>, AppError> {
        self.local.fetch(key).await
    }

    async fn download(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
        match self.local.download(key).await? {
            Some(bytes) => Ok(Some(bytes)),
            None => self.remote.download(key).await,
        }
    }

    async fn stat(&self, key: &str) -> Result<Option<ObjectMeta>, AppError> {
        self.local.stat(key).await
    }

    async fn fetch_range(
        &self,
        key: &str,
        start: u64,
        end: u64,
    ) -> Result<Option<Vec<u8>>, AppError> {
        self.local.fetch_range(key, start, end).await
    }

    fn signed_read_url(&self, key: &str, token: &str) -> Option<String> {
        // Only objects with a local copy can be served (and checked) here.
        if self.local.contains(key) {
            self.local.signed_read_url(key, token)
        } else {
            None
        }
    }

    fn signed_upload_url(&self, key: &str, token: &str) -> Option<String> {
        self.local.signed_upload_url(key, token)
    }

    fn serves_media(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use async_trait::async_trait;

    use super::*;
    use crate::core::error::AppError;
    use crate::core::storage::local::LocalStorage;
    use crate::core::storage::{PresignedUpload, StorageService};

    const LOCAL_URL: &str = "http://localhost:8080";
    const R2_URL: &str = "https://r2.example.test";

    /// Stands in for R2: records calls, never touches the network.
    #[derive(Default)]
    struct FakeRemote {
        deleted: Mutex<Vec<String>>,
        deleted_prefixes: Mutex<Vec<String>>,
        uploads: Mutex<Vec<String>>,
        fail_delete: bool,
    }

    #[async_trait]
    impl StorageService for FakeRemote {
        async fn upload(&self, key: &str, _ct: &str, _b: Vec<u8>) -> Result<String, AppError> {
            self.uploads.lock().unwrap().push(key.to_string());
            Ok(key.to_string())
        }
        async fn presign_upload(&self, key: &str, ct: &str) -> Result<PresignedUpload, AppError> {
            self.uploads.lock().unwrap().push(key.to_string());
            Ok(PresignedUpload {
                url: format!("{R2_URL}/presigned/{key}"),
                method: "PUT",
                headers: vec![("content-type".into(), ct.into())],
                key: key.to_string(),
                expires_in: 900,
            })
        }
        fn get_url(&self, key: &str) -> String {
            format!("{R2_URL}/{key}")
        }
        async fn delete(&self, key: &str) -> Result<(), AppError> {
            if self.fail_delete {
                return Err(AppError::Storage("boom".into()));
            }
            self.deleted.lock().unwrap().push(key.to_string());
            Ok(())
        }
        async fn download(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
            Ok((key == "posts/u1/only-in-r2.jpg").then(|| b"r2-bytes".to_vec()))
        }
        async fn delete_prefix(&self, prefix: &str) -> Result<(), AppError> {
            self.deleted_prefixes
                .lock()
                .unwrap()
                .push(prefix.to_string());
            Ok(())
        }
    }

    struct Fixture {
        dir: std::path::PathBuf,
        remote: Arc<FakeRemote>,
        hybrid: HybridStorage,
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn fixture_with(remote: FakeRemote) -> Fixture {
        let dir = std::env::temp_dir().join(format!("circleup-hybrid-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let remote = Arc::new(remote);
        let local = LocalStorage::new(dir.to_str().unwrap(), LOCAL_URL, 900);
        let hybrid = HybridStorage::new(local, remote.clone());
        Fixture {
            dir,
            remote,
            hybrid,
        }
    }

    fn fixture() -> Fixture {
        fixture_with(FakeRemote::default())
    }

    fn put_local(f: &Fixture, key: &str) {
        let path = f.dir.join(key);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"bytes").unwrap();
    }

    #[test]
    fn signed_reads_only_for_local_copies_and_uploads_always_local() {
        let f = fixture();
        put_local(&f, "videos/v/hls/master.m3u8");
        assert_eq!(
            f.hybrid
                .signed_read_url("videos/v/hls/master.m3u8", "tok")
                .as_deref(),
            Some("http://localhost:8080/media/s/tok/videos/v/hls/master.m3u8")
        );
        // Only on R2: no signed local URL (the caller falls back to R2's).
        assert_eq!(
            f.hybrid
                .signed_read_url("videos/old/hls/master.m3u8", "tok"),
            None
        );
        assert_eq!(
            f.hybrid
                .signed_upload_url("posts/u/new.jpg", "tok")
                .as_deref(),
            Some("http://localhost:8080/media/s/tok/posts/u/new.jpg")
        );
    }

    #[test]
    fn get_url_prefers_local_when_file_exists() {
        let f = fixture();
        put_local(&f, "posts/u1/a.jpg");
        assert_eq!(
            f.hybrid.get_url("posts/u1/a.jpg"),
            format!("{LOCAL_URL}/media/posts/u1/a.jpg")
        );
    }

    #[test]
    fn get_url_falls_back_to_remote_when_missing_locally() {
        let f = fixture();
        assert_eq!(
            f.hybrid.get_url("posts/u1/old.jpg"),
            format!("{R2_URL}/posts/u1/old.jpg")
        );
    }

    #[test]
    fn get_url_ignores_directories_with_the_key_name() {
        let f = fixture();
        std::fs::create_dir_all(f.dir.join("posts/u1")).unwrap();
        assert_eq!(f.hybrid.get_url("posts/u1"), format!("{R2_URL}/posts/u1"));
    }

    #[test]
    fn get_url_never_probes_outside_the_local_dir() {
        let f = fixture();
        // A file that exists *next to* the root must not be reachable via `..`.
        let outside = f
            .dir
            .parent()
            .unwrap()
            .join(format!("escape-{}.jpg", uuid::Uuid::new_v4()));
        std::fs::write(&outside, b"x").unwrap();
        let key = format!("../{}", outside.file_name().unwrap().to_str().unwrap());
        let url = f.hybrid.get_url(&key);
        let _ = std::fs::remove_file(&outside);
        assert_eq!(url, format!("{R2_URL}/{key}"));
        assert_eq!(
            f.hybrid.get_url("/etc/hosts"),
            format!("{R2_URL}//etc/hosts")
        );
    }

    #[tokio::test]
    async fn upload_writes_locally_and_never_touches_remote() {
        let f = fixture();
        let key = f
            .hybrid
            .upload("posts/u1/new.jpg", "image/jpeg", b"img".to_vec())
            .await
            .unwrap();
        assert_eq!(key, "posts/u1/new.jpg");
        assert_eq!(
            std::fs::read(f.dir.join("posts/u1/new.jpg")).unwrap(),
            b"img"
        );
        assert!(f.remote.uploads.lock().unwrap().is_empty());
        assert_eq!(
            f.hybrid.get_url(&key),
            format!("{LOCAL_URL}/media/posts/u1/new.jpg")
        );
    }

    #[tokio::test]
    async fn upload_rejects_invalid_keys() {
        let f = fixture();
        let err = f
            .hybrid
            .upload("../x.jpg", "image/jpeg", vec![1])
            .await
            .unwrap_err();
        assert!(matches!(err, AppError::BadRequest(_)), "got {err:?}");
    }

    #[tokio::test]
    async fn presign_points_at_local_media_route() {
        let f = fixture();
        let p = f
            .hybrid
            .presign_upload("posts/u1/p.jpg", "image/jpeg")
            .await
            .unwrap();
        assert_eq!(p.url, format!("{LOCAL_URL}/media/posts/u1/p.jpg"));
        assert_eq!(p.key, "posts/u1/p.jpg");
        assert!(f.remote.uploads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn fetch_and_serves_media_use_local_disk() {
        let f = fixture();
        assert!(f.hybrid.serves_media());
        put_local(&f, "posts/u1/a.jpg");
        let (bytes, ct) = f.hybrid.fetch("posts/u1/a.jpg").await.unwrap().unwrap();
        assert_eq!(bytes, b"bytes");
        assert_eq!(ct, "image/jpeg");
        assert!(f
            .hybrid
            .fetch("posts/u1/missing.jpg")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn download_prefers_local_then_falls_back_to_remote() {
        let f = fixture();
        put_local(&f, "posts/u1/a.jpg");
        assert_eq!(
            f.hybrid.download("posts/u1/a.jpg").await.unwrap().unwrap(),
            b"bytes"
        );
        assert_eq!(
            f.hybrid
                .download("posts/u1/only-in-r2.jpg")
                .await
                .unwrap()
                .unwrap(),
            b"r2-bytes"
        );
        assert!(f
            .hybrid
            .download("posts/u1/nowhere.jpg")
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn delete_removes_from_both() {
        let f = fixture();
        put_local(&f, "posts/u1/a.jpg");
        f.hybrid.delete("posts/u1/a.jpg").await.unwrap();
        assert!(!f.dir.join("posts/u1/a.jpg").exists());
        assert_eq!(
            *f.remote.deleted.lock().unwrap(),
            vec!["posts/u1/a.jpg".to_string()]
        );
    }

    #[tokio::test]
    async fn delete_of_object_missing_everywhere_is_ok() {
        let f = fixture();
        f.hybrid.delete("posts/u1/never.jpg").await.unwrap();
        assert_eq!(
            *f.remote.deleted.lock().unwrap(),
            vec!["posts/u1/never.jpg".to_string()]
        );
    }

    #[tokio::test]
    async fn delete_still_removes_local_copy_when_remote_fails() {
        let f = fixture_with(FakeRemote {
            fail_delete: true,
            ..Default::default()
        });
        put_local(&f, "posts/u1/a.jpg");
        assert!(f.hybrid.delete("posts/u1/a.jpg").await.is_err());
        assert!(!f.dir.join("posts/u1/a.jpg").exists());
    }

    #[tokio::test]
    async fn delete_prefix_removes_from_both() {
        let f = fixture();
        put_local(&f, "videos/v1/hls/360p.m3u8");
        f.hybrid.delete_prefix("videos/v1/hls/").await.unwrap();
        assert!(!f.dir.join("videos/v1/hls").exists());
        assert_eq!(
            *f.remote.deleted_prefixes.lock().unwrap(),
            vec!["videos/v1/hls/".to_string()]
        );
    }
}
