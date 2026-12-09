//! End-to-end Studio numbers over a `MockWorld` with 28 days of views, plus
//! the zero-state creator.
//!
//! Run with: `cargo test --test e2e_studio`

mod common;

use axum::http::StatusCode;
use common::harness::E2e;
use common::world::MockWorld;
use serde_json::Value;

fn sum(series: &Value, field: &str) -> i64 {
    series
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p[field].as_i64().unwrap())
        .sum()
}

#[tokio::test]
async fn zero_state_creator_sees_zeros_not_errors() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let nobody = e.signup(&E2e::username("new")).await;

    let dash = e.get_ok("/api/v1/studio/dashboard", nobody.auth()).await;
    assert_eq!(dash["subscribers"], 0, "{dash}");
    for field in ["views", "watch_time_ms", "videos", "posts"] {
        assert_eq!(dash["totals"][field], 0, "{field}: {dash}");
    }
    assert_eq!(dash["recent_content"], Value::Array(vec![]));
    assert_eq!(dash["latest_comments"], Value::Array(vec![]));

    for range in ["7d", "28d", "90d"] {
        let a = e
            .get_ok(
                &format!("/api/v1/studio/analytics?range={range}"),
                nobody.auth(),
            )
            .await;
        let days: usize = range.trim_end_matches('d').parse().unwrap();
        assert_eq!(a["series"].as_array().unwrap().len(), days);
        assert!(a["series"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["views"] == 0 && p["watch_time_ms"] == 0));
        assert_eq!(a["totals"]["views"], 0);
        assert_eq!(a["top_content"], Value::Array(vec![]));
        // No NaN / null sneaks into the numbers.
        assert!(!a.to_string().contains("null"), "{a}");
    }
    let content = e.get_ok("/api/v1/studio/content", nobody.auth()).await;
    assert_eq!(content["items"], Value::Array(vec![]));
    assert!(content["next_cursor"].is_null());
    let comments = e.get_ok("/api/v1/studio/comments", nobody.auth()).await;
    assert_eq!(comments["items"], Value::Array(vec![]));
    let channel = e
        .get_ok(
            &format!("/api/v1/profiles/{}/videos", nobody.username),
            None,
        )
        .await;
    assert_eq!(channel["items"], Value::Array(vec![]));
    e.finish().await;
}

#[tokio::test]
async fn analytics_reflect_28_days_of_views_exactly() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;

    for days in [7u32, 28, 90] {
        let a = e
            .get_ok(
                &format!("/api/v1/studio/analytics?range={days}d"),
                w.ava.auth(),
            )
            .await;
        let expected = w.video_views_within(days) + w.reel_views_within(days);
        assert_eq!(a["totals"]["views"], expected, "{days}d totals");
        assert_eq!(
            sum(&a["series"], "views"),
            expected,
            "{days}d series sums to total"
        );
        assert_eq!(
            a["totals"]["watch_time_ms"],
            w.watch_ms_within(days),
            "{days}d watch"
        );
        assert_eq!(sum(&a["series"], "watch_time_ms"), w.watch_ms_within(days));
        assert_eq!(a["totals"]["subscribers_gained"], 2);
        // Ranked by views: whichever public video is busier in the range.
        let (video, reel) = (w.video_views_within(days), w.reel_views_within(days));
        assert_eq!(a["top_content"][0]["views"], video.max(reel), "{days}d");
        if video != reel {
            let top = if video > reel {
                w.ava_video
            } else {
                w.ava_reel
            };
            assert_eq!(a["top_content"][0]["id"], top.to_string(), "{days}d");
        }
    }

    // The 40-day-old views appear only in the 90-day range, on their day.
    let a90 = e
        .get_ok("/api/v1/studio/analytics?range=90d", w.ava.auth())
        .await;
    let series = a90["series"].as_array().unwrap();
    assert_eq!(series.len(), 90);
    let day40 = &series[90 - 1 - 40];
    assert_eq!(day40["views"], w.old_views.0);
    // Dates are consecutive, oldest first, ending today (UTC).
    let today = chrono::Utc::now().date_naive().to_string();
    assert_eq!(series.last().unwrap()["date"], today);

    let dash = e.get_ok("/api/v1/studio/dashboard", w.ava.auth()).await;
    assert_eq!(dash["subscribers"], 2);
    assert_eq!(
        dash["totals"]["views"],
        w.video_views_within(90) + w.reel_views_within(90)
    );
    assert_eq!(
        dash["last_28_days"]["views"],
        w.video_views_within(28) + w.reel_views_within(28)
    );
    assert_eq!(dash["totals"]["videos"], 4);
    assert_eq!(dash["totals"]["posts"], 1);

    // Per-video counters agree with Studio Content.
    let content = e.get_ok("/api/v1/studio/content", w.ava.auth()).await;
    let row = |id: uuid::Uuid| {
        content["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["id"] == id.to_string())
            .cloned()
            .unwrap()
    };
    assert_eq!(row(w.ava_video)["view_count"], w.video_views_within(90));
    assert_eq!(row(w.ava_video)["like_count"], 4);
    assert_eq!(row(w.ava_video)["comment_count"], 3);
    assert_eq!(row(w.ava_reel)["comment_count"], 1);
    let post = row(w.ava_post);
    assert_eq!(post["kind"], "post");
    assert!(post["view_count"].is_null(), "posts have no view tracking");
    assert_eq!(post["can_edit"], false);
    assert_eq!(post["can_delete"], true);

    // Studio comments: across own content, newest first, replies included.
    let comments = e.get_ok("/api/v1/studio/comments", w.ava.auth()).await;
    let items = comments["items"].as_array().unwrap();
    assert_eq!(items.len(), 4, "{comments}");
    let nested = items
        .iter()
        .find(|c| c["id"] == w.reply_to_reply["id"])
        .unwrap();
    assert_eq!(nested["parent_id"], w.thread.to_string());
    assert_eq!(nested["target"]["id"], w.ava_video.to_string());
    let (s, _) = e
        .get("/api/v1/studio/analytics?range=1y", w.ava.auth())
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    e.finish().await;
}

#[tokio::test]
async fn public_view_counts_match_studio_and_ignore_dedupe_repeats() {
    let media = require_ffmpeg!();
    let e = E2e::new(media).await;
    let w = MockWorld::build(&e).await;
    let before = e
        .get_ok(&format!("/api/v1/videos/{}", w.ava_video), None)
        .await["view_count"]
        .as_i64()
        .unwrap();
    assert_eq!(before, w.video_views_within(90));
    // The same viewers again inside the window: no new views.
    assert!(!e.view(Some(&w.v1), w.ava_video, 4_000).await);
    assert!(!e.view(Some(&w.v2), w.ava_video, 4_000).await);
    // A new signed-in viewer counts once.
    assert!(e.view(Some(&w.v3), w.ava_video, 100).await);
    assert!(!e.view(Some(&w.v3), w.ava_video, 200).await);
    let after = e
        .get_ok(&format!("/api/v1/videos/{}", w.ava_video), None)
        .await["view_count"]
        .as_i64()
        .unwrap();
    assert_eq!(after, before + 1);
    e.finish().await;
}
