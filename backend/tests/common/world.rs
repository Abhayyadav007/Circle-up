//! `MockWorld`: a small, fully populated Circleup built through the real API
//! and the real transcoding worker, with expected numbers recorded alongside
//! so tests can assert exact counts.
//!
//! Shape:
//! * creators `ava` and `ben`, viewers `v1`, `v2`, `v3` (all signed up via API);
//! * `ava`: a public reel, a public long video, an unlisted long video (tiny
//!   144p source), a private reel, and an image post; `ben`: a public reel;
//! * all five transcoded to HLS by the worker;
//! * `v1` and `v2` follow `ava`;
//! * likes, a comment thread with a reply and a reply-to-reply, a reel comment;
//! * live views through the API (one deduped) plus 28 days of backdated views
//!   and a few 40-day-old views (inside 90d, outside 28d).

use serde_json::Value;
use uuid::Uuid;

use super::catalog::{self, PlannedView};
use super::harness::{E2e, Session};
use super::media::Asset;
use circleup_backend::features::video_pipeline::worker::JobOutcome;

pub struct MockWorld {
    pub ava: Session,
    pub ben: Session,
    pub v1: Session,
    pub v2: Session,
    pub v3: Session,

    pub ava_reel: Uuid,
    pub ava_video: Uuid,
    pub ava_unlisted: Uuid,
    pub ava_private_reel: Uuid,
    pub ava_post: Uuid,
    pub ben_reel: Uuid,

    /// Top-level comment by `v1` on `ava_video`.
    pub thread: Uuid,
    /// `ava`'s reply to `thread`.
    pub ava_reply: Uuid,
    /// `v2`'s reply to `ava_reply` (flattened onto `thread`).
    pub reply_to_reply: Value,
    /// `v3`'s comment on `ava_reel`.
    pub reel_comment: Uuid,

    /// Backdated views inserted per video (last 28 days).
    pub history_video: Vec<PlannedView>,
    pub history_reel: Vec<PlannedView>,
    /// Views 40 days ago on `ava_video` (count, watched ms each).
    pub old_views: (i64, i32),
    /// Live views counted through the API on `ava_video` today.
    pub live_views_video: i64,
    pub live_watch_ms_video: i64,
}

pub const OLD_VIEWS: i64 = 3;
pub const OLD_VIEW_MS: i32 = 1_500;

impl MockWorld {
    pub async fn build(e: &E2e) -> MockWorld {
        let ava = e.signup(&E2e::username("ava")).await;
        let ben = e.signup(&E2e::username("ben")).await;
        let v1 = e.signup(&E2e::username("v1")).await;
        let v2 = e.signup(&E2e::username("v2")).await;
        let v3 = e.signup(&E2e::username("v3")).await;

        let ava_reel = e
            .upload(
                &ava,
                "reel",
                catalog::REEL_TITLES[0],
                Asset::Reel { variant: 0 },
                None,
            )
            .await;
        let ava_video = e
            .upload(
                &ava,
                "video",
                catalog::VIDEO_TITLES[0],
                Asset::LongVideo { variant: 0 },
                None,
            )
            .await;
        let ava_unlisted = e
            .upload(
                &ava,
                "video",
                "Unlisted behind the scenes",
                Asset::Tiny,
                Some("unlisted"),
            )
            .await;
        let ava_private_reel = e
            .upload(
                &ava,
                "reel",
                "Private draft reel",
                Asset::Reel { variant: 1 },
                Some("private"),
            )
            .await;
        let ben_reel = e
            .upload(
                &ben,
                "reel",
                catalog::REEL_TITLES[1],
                Asset::Reel { variant: 2 },
                None,
            )
            .await;
        let ava_post = e.create_post(&ava, catalog::POST_CAPTIONS[0], 0).await;

        let outcomes = e.drain_jobs().await;
        let ready = outcomes
            .iter()
            .filter(|o| matches!(o, JobOutcome::Ready { .. }))
            .count();
        assert_eq!(ready, 5, "every mock video transcodes: {outcomes:?}");

        for fan in [&v1, &v2] {
            let (status, body) = e
                .call(
                    axum::http::Method::PUT,
                    &format!("/api/v1/profiles/{}/follow", ava.username),
                    fan.auth(),
                    None,
                )
                .await;
            assert!(status.is_success(), "follow: {body}");
        }

        for liker in [&v1, &v2, &v3, &ben] {
            assert!(e.like_video(liker, ava_video).await.is_success());
        }
        assert!(e.like_video(&v1, ava_reel).await.is_success());

        let thread = e.comment_video(&v1, ava_video, catalog::COMMENTS[1]).await;
        let ava_reply: Uuid = e.reply(&ava, thread, catalog::REPLIES[1]).await["id"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let reply_to_reply = e.reply(&v2, ava_reply, catalog::REPLIES[3]).await;
        let reel_comment = e.comment_video(&v3, ava_reel, catalog::COMMENTS[3]).await;

        // Live views today: v1, v2 and one anonymous viewer count; v1's second
        // report inside the dedupe window only extends its watch time.
        assert!(e.view(Some(&v1), ava_video, 1_000).await);
        assert!(e.view(Some(&v2), ava_video, 2_000).await);
        assert!(e.view(None, ava_video, 500).await);
        assert!(!e.view(Some(&v1), ava_video, 3_000).await);
        let live_views_video = 3;

        let video_ms = 4_000;
        let reel_ms = 3_000;
        let history_video = catalog::view_schedule(11, 28, video_ms);
        let history_reel = catalog::view_schedule(22, 28, reel_ms);
        let viewers = [v1.id, v2.id, v3.id];
        for (i, view) in history_video.iter().enumerate() {
            // Mix signed-in and anonymous historic viewers. Today's history is
            // anonymous so it never falls inside a real viewer's dedupe window.
            let viewer = (view.days_ago > 0 && i % 4 != 3).then(|| viewers[i % viewers.len()]);
            e.backdated_view(ava_video, viewer, *view).await;
        }
        for view in &history_reel {
            e.backdated_view(ava_reel, None, *view).await;
        }
        for minute in 0..OLD_VIEWS {
            e.backdated_view(
                ava_video,
                None,
                PlannedView {
                    days_ago: 40,
                    minute_of_day: 600 + minute as u32,
                    watched_ms: OLD_VIEW_MS,
                },
            )
            .await;
        }

        // The live watch time of `ava_video`: v1's view was raised to 3000.
        let live_watch_ms_video = 3_000 + 2_000 + 500;

        MockWorld {
            ava,
            ben,
            v1,
            v2,
            v3,
            ava_reel,
            ava_video,
            ava_unlisted,
            ava_private_reel,
            ava_post,
            ben_reel,
            thread,
            ava_reply,
            reply_to_reply,
            reel_comment,
            history_video,
            history_reel,
            old_views: (OLD_VIEWS, OLD_VIEW_MS),
            live_views_video,
            live_watch_ms_video,
        }
    }

    /// Every public, ready video in the world.
    pub fn public_ids(&self) -> [Uuid; 3] {
        [self.ava_reel, self.ava_video, self.ben_reel]
    }

    /// Videos that must never appear in any listing.
    pub fn unlisted_ids(&self) -> [Uuid; 2] {
        [self.ava_unlisted, self.ava_private_reel]
    }

    /// Views on `ava_video` within the last `days` days (live + history).
    pub fn video_views_within(&self, days: u32) -> i64 {
        let history = self
            .history_video
            .iter()
            .filter(|v| v.days_ago < days)
            .count() as i64;
        let old = if 40 < days { self.old_views.0 } else { 0 };
        self.live_views_video + history + old
    }

    pub fn reel_views_within(&self, days: u32) -> i64 {
        self.history_reel
            .iter()
            .filter(|v| v.days_ago < days)
            .count() as i64
    }

    pub fn watch_ms_within(&self, days: u32) -> i64 {
        let sum = |h: &[PlannedView]| {
            h.iter()
                .filter(|v| v.days_ago < days)
                .map(|v| i64::from(v.watched_ms))
                .sum::<i64>()
        };
        let old = if 40 < days {
            self.old_views.0 * i64::from(self.old_views.1)
        } else {
            0
        };
        self.live_watch_ms_video + sum(&self.history_video) + sum(&self.history_reel) + old
    }
}
