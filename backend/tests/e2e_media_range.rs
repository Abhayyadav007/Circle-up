//! `/media/*` local serving: HTTP Range (206/416), HEAD, ETag, If-Range,
//! If-None-Match, content types and caching, through the real router.
//!
//! Run with: `cargo test --test e2e_media_range`

mod common;

use axum::http::{header, Method, StatusCode};
use common::harness::{E2e, Raw};

/// 1000 deterministic bytes: byte i == i % 251.
fn body() -> Vec<u8> {
    (0..1000u32).map(|i| (i % 251) as u8).collect()
}

const KEY: &str = "posts/range-test/clip.ts";
const URI: &str = "/media/posts/range-test/clip.ts";

async fn setup() -> Option<E2e> {
    let media = common::media::MockMedia::locate()?;
    let e = E2e::new(media).await;
    e.storage.upload(KEY, "video/mp2t", body()).await.unwrap();
    Some(e)
}

macro_rules! setup {
    () => {
        match setup().await {
            Some(e) => e,
            None => {
                eprintln!("SKIPPED: ffmpeg not found");
                return;
            }
        }
    };
}

fn h<'a>(res: &'a Raw, name: header::HeaderName) -> &'a str {
    res.headers
        .get(&name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .to_str()
        .unwrap()
}

async fn get(e: &E2e, range: &str) -> Raw {
    e.request(Method::GET, URI, &[("range", range)]).await
}

#[tokio::test]
async fn full_get_advertises_ranges_etag_type_and_caching() {
    let e = setup!();
    let res = e.request(Method::GET, URI, &[]).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body, body());
    assert_eq!(h(&res, header::ACCEPT_RANGES), "bytes");
    assert_eq!(h(&res, header::CONTENT_LENGTH), "1000");
    assert_eq!(h(&res, header::CONTENT_TYPE), "video/mp2t");
    assert_eq!(
        h(&res, header::CACHE_CONTROL),
        "public, max-age=31536000, immutable"
    );
    let etag = h(&res, header::ETAG);
    assert!(etag.starts_with('"') && etag.ends_with('"'), "{etag}");
    e.finish().await;
}

#[tokio::test]
async fn single_range_returns_206_with_exact_bytes() {
    let e = setup!();
    let res = get(&e, "bytes=10-19").await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.body, body()[10..20]);
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes 10-19/1000");
    assert_eq!(h(&res, header::CONTENT_LENGTH), "10");
    assert_eq!(h(&res, header::CONTENT_TYPE), "video/mp2t");
    assert_eq!(h(&res, header::ACCEPT_RANGES), "bytes");
    e.finish().await;
}

#[tokio::test]
async fn open_suffix_and_clamped_ranges() {
    let e = setup!();
    let res = get(&e, "bytes=990-").await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.body, body()[990..]);
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes 990-999/1000");

    let res = get(&e, "bytes=-5").await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.body, body()[995..]);
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes 995-999/1000");

    let res = get(&e, "bytes=998-5000").await;
    assert_eq!(res.body, body()[998..]);
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes 998-999/1000");

    // The classic AVPlayer probe.
    let res = get(&e, "bytes=0-1").await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.body, body()[..2]);
    e.finish().await;
}

#[tokio::test]
async fn invalid_or_unsatisfiable_ranges_are_416() {
    let e = setup!();
    for range in [
        "bytes=1000-",
        "bytes=5000-6000",
        "bytes=-0",
        "bytes=9-3",
        "bytes=abc",
    ] {
        let res = get(&e, range).await;
        assert_eq!(res.status, StatusCode::RANGE_NOT_SATISFIABLE, "{range}");
        assert_eq!(h(&res, header::CONTENT_RANGE), "bytes */1000", "{range}");
        assert!(res.body.is_empty(), "{range}");
    }
    e.finish().await;
}

#[tokio::test]
async fn multi_range_and_other_units_get_the_full_body() {
    let e = setup!();
    for range in ["bytes=0-1,5-6", "items=0-1"] {
        let res = get(&e, range).await;
        assert_eq!(res.status, StatusCode::OK, "{range}");
        assert_eq!(res.body, body());
    }
    e.finish().await;
}

#[tokio::test]
async fn head_reports_length_without_a_body() {
    let e = setup!();
    let res = e.request(Method::HEAD, URI, &[]).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(h(&res, header::CONTENT_LENGTH), "1000");
    assert_eq!(h(&res, header::ACCEPT_RANGES), "bytes");
    assert!(res.body.is_empty());

    let res = e
        .request(Method::HEAD, URI, &[("range", "bytes=0-99")])
        .await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(h(&res, header::CONTENT_LENGTH), "100");
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes 0-99/1000");
    assert!(res.body.is_empty());
    e.finish().await;
}

#[tokio::test]
async fn if_range_and_if_none_match_use_the_etag() {
    let e = setup!();
    let etag = h(&e.request(Method::GET, URI, &[]).await, header::ETAG).to_string();

    let res = e
        .request(
            Method::GET,
            URI,
            &[("range", "bytes=0-9"), ("if-range", &etag)],
        )
        .await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);

    let res = e
        .request(
            Method::GET,
            URI,
            &[("range", "bytes=0-9"), ("if-range", "\"stale\"")],
        )
        .await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "changed representation -> full body"
    );
    assert_eq!(res.body, body());

    let res = e
        .request(
            Method::GET,
            URI,
            &[
                ("range", "bytes=0-9"),
                ("if-range", "Wed, 21 Oct 2015 07:28:00 GMT"),
            ],
        )
        .await;
    assert_eq!(
        res.status,
        StatusCode::OK,
        "date validators are not trusted"
    );

    let res = e
        .request(Method::GET, URI, &[("if-none-match", &etag)])
        .await;
    assert_eq!(res.status, StatusCode::NOT_MODIFIED);
    assert!(res.body.is_empty());
    assert_eq!(h(&res, header::ETAG), etag);
    e.finish().await;
}

#[tokio::test]
async fn empty_file_and_missing_file() {
    let e = setup!();
    e.storage
        .upload("posts/range-test/empty.ts", "video/mp2t", Vec::new())
        .await
        .unwrap();
    let res = e
        .request(Method::GET, "/media/posts/range-test/empty.ts", &[])
        .await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.body.is_empty());
    let res = e
        .request(
            Method::GET,
            "/media/posts/range-test/empty.ts",
            &[("range", "bytes=0-")],
        )
        .await;
    assert_eq!(res.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(h(&res, header::CONTENT_RANGE), "bytes */0");

    let res = get(&e, "bytes=0-1").await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT, "control");
    let res = e
        .request(
            Method::GET,
            "/media/posts/range-test/nope.ts",
            &[("range", "bytes=0-1")],
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    e.finish().await;
}

#[tokio::test]
async fn large_file_ranges_read_the_right_slice() {
    let e = setup!();
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 253) as u8).collect();
    e.storage
        .upload("posts/range-test/big.mp4", "video/mp4", big.clone())
        .await
        .unwrap();
    let res = e
        .request(
            Method::GET,
            "/media/posts/range-test/big.mp4",
            &[("range", "bytes=2000000-2000099")],
        )
        .await;
    assert_eq!(res.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(res.body, big[2_000_000..2_000_100]);
    assert_eq!(h(&res, header::CONTENT_TYPE), "video/mp4");
    e.finish().await;
}
