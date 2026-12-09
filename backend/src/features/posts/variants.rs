//! Server-side image variants for posts.
//!
//! A 5 MB original takes tens of seconds on a slow connection, so when a post
//! is created we also store two downscaled JPEGs next to it:
//!
//! | variant  | width            | key                          |
//! |----------|------------------|------------------------------|
//! | `thumb`  | 320 px (grids)   | `posts/<u>/<id>_thumb.jpg`   |
//! | `medium` | 1080 px (feeds)  | `posts/<u>/<id>_medium.jpg`  |
//!
//! Aspect ratio is kept and images are never upscaled. EXIF orientation is
//! applied, CMYK becomes RGB and transparency is flattened onto white.
//!
//! Variants are best-effort: [`generate_and_record`] never fails post creation.
//! On any error (missing original, corrupt bytes, storage failure) it logs and
//! the post keeps `image_variants = null`; clients then use `image_url`.
//! Decoding/encoding is CPU-bound and runs on `spawn_blocking`.

use std::io::Cursor;

use image::imageops::FilterType;

use sqlx::PgPool;
use uuid::Uuid;

use crate::core::error::AppError;
use crate::core::storage::StorageService;

use super::repository;
use image::{DynamicImage, ImageReader, Limits, RgbImage};

/// Width of the grid thumbnail.
pub const THUMB_WIDTH: u32 = 320;
/// Width of the feed/detail image.
pub const MEDIUM_WIDTH: u32 = 1080;
const JPEG_QUALITY: u8 = 82;
/// Decoder guard against decompression bombs (a 50 MP photo is ~8k x 6k).
const MAX_SIDE: u32 = 12_000;
const MAX_ALLOC: u64 = 512 * 1024 * 1024;

/// Object keys of a post's variants.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VariantKeys {
    pub thumb: String,
    pub medium: String,
}

/// Encoded variant bytes (JPEG).
#[derive(Debug)]
pub struct Rendered {
    pub thumb: Vec<u8>,
    pub medium: Vec<u8>,
}

/// `posts/u/abc.png` → `posts/u/abc_thumb.jpg` / `posts/u/abc_medium.jpg`.
pub fn variant_keys(original: &str) -> VariantKeys {
    let (dir, file) = match original.rsplit_once('/') {
        Some((dir, file)) => (format!("{dir}/"), file),
        None => (String::new(), original),
    };
    let stem = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
    VariantKeys {
        thumb: format!("{dir}{stem}_thumb.jpg"),
        medium: format!("{dir}{stem}_medium.jpg"),
    }
}

/// Download `original_key`, render both variants off the async runtime and
/// upload them next to it. Errors if any step fails; nothing is recorded.
pub async fn generate(
    storage: &dyn StorageService,
    original_key: &str,
) -> Result<VariantKeys, AppError> {
    let bytes = storage
        .download(original_key)
        .await?
        .ok_or_else(|| AppError::bad_request("original image not found"))?;
    let rendered = tokio::task::spawn_blocking(move || render(&bytes))
        .await
        .map_err(|e| AppError::Unexpected(anyhow::anyhow!("variant task failed: {e}")))?
        .map_err(|e| AppError::bad_request(format!("not a usable image: {e}")))?;
    let keys = variant_keys(original_key);
    storage
        .upload(&keys.thumb, "image/jpeg", rendered.thumb)
        .await?;
    storage
        .upload(&keys.medium, "image/jpeg", rendered.medium)
        .await?;
    Ok(keys)
}

/// Generate a post's variants and record their keys. Never fails: on any
/// error it logs a warning, records nothing and returns `None`, so the post
/// keeps `image_variants = null`.
pub async fn generate_and_record(
    db: &PgPool,
    storage: &dyn StorageService,
    post_id: Uuid,
    original_key: &str,
) -> Option<VariantKeys> {
    let result = match generate(storage, original_key).await {
        Ok(keys) => repository::set_variants(db, post_id, &keys.thumb, &keys.medium)
            .await
            .map(|()| keys),
        Err(err) => Err(err),
    };
    match result {
        Ok(keys) => Some(keys),
        Err(err) => {
            tracing::warn!(%post_id, %original_key, %err, "post image variants not generated");
            None
        }
    }
}

/// Outcome of a [`backfill`] run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BackfillReport {
    /// Posts without variants that were attempted.
    pub processed: u64,
    pub generated: u64,
    /// Attempts that left the post without variants (logged).
    pub failed: u64,
}

const BACKFILL_BATCH: i64 = 100;

/// Generate variants for posts that have none (oldest id first, at most
/// `limit` posts). Failures are counted and skipped, so a broken original
/// never stalls the run; re-running retries only posts still without variants.
pub async fn backfill(
    db: &PgPool,
    storage: &dyn StorageService,
    limit: Option<u64>,
) -> Result<BackfillReport, AppError> {
    let mut report = BackfillReport::default();
    let mut after: Option<Uuid> = None;
    loop {
        let remaining = limit.map_or(BACKFILL_BATCH, |l| {
            (l - report.processed).min(BACKFILL_BATCH as u64) as i64
        });
        if remaining == 0 {
            return Ok(report);
        }
        let batch = repository::without_variants(db, after, remaining).await?;
        let Some((last, _)) = batch.last() else {
            return Ok(report);
        };
        after = Some(*last);
        for (id, key) in &batch {
            report.processed += 1;
            match generate_and_record(db, storage, *id, key).await {
                Some(_) => report.generated += 1,
                None => report.failed += 1,
            }
        }
    }
}

/// Size of `w x h` scaled to `target_w` wide, keeping aspect, never upscaling.
pub fn scaled_size(w: u32, h: u32, target_w: u32) -> (u32, u32) {
    if w <= target_w {
        return (w, h);
    }
    let nh = (u64::from(h) * u64::from(target_w) + u64::from(w) / 2) / u64::from(w);
    (target_w, nh.max(1) as u32)
}

/// Decode `original` and encode both variants. Pure and CPU-bound: call it
/// from a blocking thread.
pub fn render(original: &[u8]) -> Result<Rendered, image::ImageError> {
    let img = flatten(decode(original)?);
    let medium = shrink(&img, MEDIUM_WIDTH);
    let thumb = shrink(&medium, THUMB_WIDTH);
    Ok(Rendered {
        thumb: encode_jpeg(&thumb)?,
        medium: encode_jpeg(&medium)?,
    })
}

fn decode(bytes: &[u8]) -> Result<DynamicImage, image::ImageError> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let orientation = image::ImageDecoder::orientation(&mut decoder)?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img)
}

/// To 8-bit RGB, compositing any alpha channel onto white.
fn flatten(img: DynamicImage) -> RgbImage {
    if !img.color().has_alpha() {
        return img.into_rgb8();
    }
    let rgba = img.into_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let over = |c: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        image::Rgb([over(r), over(g), over(b)])
    })
}

fn shrink(img: &RgbImage, target_w: u32) -> RgbImage {
    let (w, h) = scaled_size(img.width(), img.height(), target_w);
    if (w, h) == img.dimensions() {
        return img.clone();
    }
    image::imageops::resize(img, w, h, FilterType::CatmullRom)
}

fn encode_jpeg(img: &RgbImage) -> Result<Vec<u8>, image::ImageError> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(img)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};

    use super::*;

    fn encode(img: &DynamicImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, format).unwrap();
        out.into_inner()
    }

    fn jpeg(w: u32, h: u32) -> Vec<u8> {
        let img = RgbImage::from_fn(w, h, |x, y| Rgb([(x % 256) as u8, (y % 256) as u8, 90]));
        encode(&DynamicImage::ImageRgb8(img), ImageFormat::Jpeg)
    }

    fn decode(bytes: &[u8]) -> DynamicImage {
        assert_eq!(&bytes[..2], b"\xFF\xD8", "variant is not a JPEG");
        image::load_from_memory_with_format(bytes, ImageFormat::Jpeg).unwrap()
    }

    fn dims(bytes: &[u8]) -> (u32, u32) {
        let img = decode(bytes);
        (img.width(), img.height())
    }

    /// Minimal little-endian TIFF block holding only an Orientation tag.
    fn exif_orientation(value: u16) -> Vec<u8> {
        let mut t = b"II*\0".to_vec();
        t.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        t.extend_from_slice(&1u16.to_le_bytes()); // one entry
        t.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
        t.extend_from_slice(&3u16.to_le_bytes()); // SHORT
        t.extend_from_slice(&1u32.to_le_bytes()); // count
        t.extend_from_slice(&value.to_le_bytes());
        t.extend_from_slice(&[0, 0]); // value padding
        t.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
        t
    }

    // ------------------------------------------------------ generate --

    use std::collections::HashMap;
    use std::sync::Mutex;

    use async_trait::async_trait;

    use crate::core::error::AppError;
    use crate::core::storage::{PresignedUpload, StorageService};

    /// R2-like in-memory store: serves nothing through `fetch` (like R2), only
    /// through `download`.
    #[derive(Default)]
    struct MemStore {
        objects: Mutex<HashMap<String, (String, Vec<u8>)>>,
        fail_uploads: bool,
    }

    impl MemStore {
        fn with(key: &str, bytes: Vec<u8>) -> Self {
            let s = Self::default();
            s.objects
                .lock()
                .unwrap()
                .insert(key.into(), ("image/jpeg".into(), bytes));
            s
        }
        fn get(&self, key: &str) -> Option<(String, Vec<u8>)> {
            self.objects.lock().unwrap().get(key).cloned()
        }
        fn len(&self) -> usize {
            self.objects.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl StorageService for MemStore {
        async fn upload(&self, key: &str, ct: &str, bytes: Vec<u8>) -> Result<String, AppError> {
            if self.fail_uploads {
                return Err(AppError::Storage("down".into()));
            }
            self.objects
                .lock()
                .unwrap()
                .insert(key.into(), (ct.into(), bytes));
            Ok(key.into())
        }
        async fn presign_upload(&self, _: &str, _: &str) -> Result<PresignedUpload, AppError> {
            unreachable!()
        }
        fn get_url(&self, key: &str) -> String {
            format!("https://mem.test/{key}")
        }
        async fn delete(&self, key: &str) -> Result<(), AppError> {
            self.objects.lock().unwrap().remove(key);
            Ok(())
        }
        async fn download(&self, key: &str) -> Result<Option<Vec<u8>>, AppError> {
            Ok(self.get(key).map(|(_, b)| b))
        }
    }

    #[tokio::test]
    async fn generate_stores_both_variants_next_to_the_original() {
        let store = MemStore::with("posts/u/a.jpg", jpeg(1500, 1000));
        let keys = generate(&store, "posts/u/a.jpg").await.unwrap();
        assert_eq!(keys, variant_keys("posts/u/a.jpg"));
        let (ct, thumb) = store.get(&keys.thumb).unwrap();
        assert_eq!(ct, "image/jpeg");
        assert_eq!(dims(&thumb), (320, 213));
        let (ct, medium) = store.get(&keys.medium).unwrap();
        assert_eq!(ct, "image/jpeg");
        assert_eq!(dims(&medium), (1080, 720));
    }

    #[tokio::test]
    async fn generate_fails_cleanly_when_the_original_is_missing() {
        let store = MemStore::default();
        assert!(generate(&store, "posts/u/none.jpg").await.is_err());
        assert_eq!(store.len(), 0);
    }

    #[tokio::test]
    async fn generate_fails_cleanly_on_corrupt_bytes() {
        let store = MemStore::with("posts/u/bad.jpg", b"garbage".to_vec());
        assert!(generate(&store, "posts/u/bad.jpg").await.is_err());
        assert_eq!(store.len(), 1, "nothing but the original");
    }

    #[tokio::test]
    async fn generate_reports_storage_failures() {
        let store = MemStore {
            fail_uploads: true,
            ..MemStore::with("posts/u/a.jpg", jpeg(400, 400))
        };
        assert!(generate(&store, "posts/u/a.jpg").await.is_err());
    }

    // ---------------------------------------------------------- keys --

    #[test]
    fn variant_keys_sit_next_to_the_original() {
        let k = variant_keys("posts/u1/abc.png");
        assert_eq!(k.thumb, "posts/u1/abc_thumb.jpg");
        assert_eq!(k.medium, "posts/u1/abc_medium.jpg");
    }

    #[test]
    fn variant_keys_handle_keys_without_extension_and_dotted_dirs() {
        assert_eq!(variant_keys("posts/u1/abc").thumb, "posts/u1/abc_thumb.jpg");
        assert_eq!(
            variant_keys("posts/u.1/abc").medium,
            "posts/u.1/abc_medium.jpg"
        );
    }

    #[test]
    fn scaled_size_keeps_aspect_and_never_upscales() {
        assert_eq!(scaled_size(4000, 3000, 1080), (1080, 810));
        assert_eq!(scaled_size(4000, 3000, 320), (320, 240));
        assert_eq!(scaled_size(200, 100, 320), (200, 100));
        assert_eq!(scaled_size(1080, 1920, 1080), (1080, 1920));
        // Extreme panorama: height never rounds to zero.
        assert_eq!(scaled_size(10_000, 3, 320), (320, 1));
    }

    // -------------------------------------------------------- render --

    #[test]
    fn render_produces_320_and_1080_wide_jpegs() {
        let out = render(&jpeg(2000, 1500)).unwrap();
        assert_eq!(dims(&out.thumb), (320, 240));
        assert_eq!(dims(&out.medium), (1080, 810));
    }

    #[test]
    fn render_never_upscales_a_tiny_image() {
        let out = render(&jpeg(100, 50)).unwrap();
        assert_eq!(dims(&out.thumb), (100, 50));
        assert_eq!(dims(&out.medium), (100, 50));
    }

    #[test]
    fn render_between_sizes_only_shrinks_the_thumb() {
        let out = render(&jpeg(640, 640)).unwrap();
        assert_eq!(dims(&out.thumb), (320, 320));
        assert_eq!(dims(&out.medium), (640, 640));
    }

    #[test]
    fn render_rejects_corrupt_and_non_image_bytes() {
        assert!(render(b"").is_err());
        assert!(render(b"definitely not an image").is_err());
        let mut fake = b"\xFF\xD8\xFF\xE0".to_vec();
        fake.extend(std::iter::repeat_n(0xAB, 4096));
        assert!(render(&fake).is_err());
    }

    #[test]
    fn render_tolerates_a_truncated_jpeg() {
        // Decoding is lenient (missing rows come out grey, as browsers show
        // the original); it must never panic, and a result keeps the size.
        let mut truncated = jpeg(400, 300);
        truncated.truncate(truncated.len() / 3);
        if let Ok(out) = render(&truncated) {
            assert_eq!(dims(&out.thumb), (320, 240));
            assert_eq!(dims(&out.medium), (400, 300));
        }
    }

    #[test]
    fn render_applies_exif_rotation() {
        // Stored landscape 400x200, EXIF says "rotate 90° CW" → portrait.
        let raw: Vec<u8> = (0..400 * 200).flat_map(|_| [200u8, 30, 30]).collect();
        let mut bytes = Vec::new();
        let mut enc = jpeg_encoder::Encoder::new(&mut bytes, 90);
        enc.add_exif_metadata(&exif_orientation(6)).unwrap();
        enc.encode(&raw, 400, 200, jpeg_encoder::ColorType::Rgb)
            .unwrap();

        let out = render(&bytes).unwrap();
        assert_eq!(dims(&out.medium), (200, 400));
        assert_eq!(dims(&out.thumb), (200, 400));
    }

    #[test]
    fn render_converts_cmyk_jpeg_to_rgb() {
        // Pure cyan in CMYK (Adobe JPEGs store CMYK inverted; either way the
        // output must be a decodable 3-channel JPEG of the right size).
        let raw: Vec<u8> = (0..500 * 250).flat_map(|_| [255u8, 0, 0, 0]).collect();
        let mut bytes = Vec::new();
        jpeg_encoder::Encoder::new(&mut bytes, 90)
            .encode(&raw, 500, 250, jpeg_encoder::ColorType::Cmyk)
            .unwrap();

        let out = render(&bytes).unwrap();
        let medium = decode(&out.medium);
        assert_eq!((medium.width(), medium.height()), (500, 250));
        assert_eq!(medium.color().channel_count(), 3);
        assert_eq!(dims(&out.thumb), (320, 160));
    }

    #[test]
    fn render_flattens_png_alpha_onto_white() {
        // Fully transparent black pixels must come out white, not black.
        let img = RgbaImage::from_pixel(400, 400, Rgba([0, 0, 0, 0]));
        let out = render(&encode(&DynamicImage::ImageRgba8(img), ImageFormat::Png)).unwrap();
        let medium = decode(&out.medium).to_rgb8();
        let px = medium.get_pixel(200, 200);
        assert!(px.0.iter().all(|&c| c > 240), "expected white, got {px:?}");
        assert_eq!(dims(&out.thumb), (320, 320));
    }

    #[test]
    fn render_accepts_webp() {
        let img = RgbImage::from_pixel(700, 350, Rgb([10, 200, 10]));
        let out = render(&encode(&DynamicImage::ImageRgb8(img), ImageFormat::WebP)).unwrap();
        assert_eq!(dims(&out.thumb), (320, 160));
        assert_eq!(dims(&out.medium), (700, 350));
    }

    #[test]
    fn render_refuses_absurd_dimensions() {
        // A tiny PNG header claiming 100k x 100k pixels must not allocate it.
        let img = RgbImage::new(1, 1);
        let mut png = encode(&DynamicImage::ImageRgb8(img), ImageFormat::Png);
        png[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        png[20..24].copy_from_slice(&100_000u32.to_be_bytes());
        assert!(render(&png).is_err());
    }
}
