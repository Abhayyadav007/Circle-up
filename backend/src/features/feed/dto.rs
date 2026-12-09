//! Wire contract for `feed`. `/feed/explore` returns `posts::dto::PostView`;
//! `/feed` returns [`FeedItem`] cards: posts, reels and long videos mixed.
//!
//! Every card has a `kind`: `"post"` cards are exactly the old `PostView` plus
//! `kind`, so post-only clients keep working; `"reel"` / `"video"` cards are
//! `videos::dto::VideoDto` (which already carries its own `kind`).

use serde::Serialize;
use uuid::Uuid;

pub use crate::features::posts::dto::PostView;
use crate::features::videos::dto::VideoDto;

/// One card in the mixed home feed.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum FeedItem {
    Post(PostCard),
    Video(VideoDto),
}

/// A post card: the full `PostView` with `kind: "post"` beside it.
#[derive(Debug, Serialize)]
pub struct PostCard {
    pub kind: &'static str,
    #[serde(flatten)]
    pub post: PostView,
}

impl FeedItem {
    pub fn post(post: PostView) -> Self {
        FeedItem::Post(PostCard { kind: "post", post })
    }
}

/// Reorder `items` to match `ids`, dropping ids with no item (e.g. deleted
/// between the page query and the hydrate query).
pub fn order_by_ids<T>(ids: &[Uuid], items: Vec<T>, id_of: impl Fn(&T) -> Uuid) -> Vec<T> {
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    ids.iter()
        .filter_map(|id| {
            slots
                .iter_mut()
                .find(|s| s.as_ref().is_some_and(|t| id_of(t) == *id))
                .and_then(Option::take)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::posts::dto::PostAuthor;
    use crate::features::videos::dto::{VideoAuthor, VideoDto};
    use chrono::{TimeZone, Utc};
    use uuid::Uuid;

    fn post() -> PostView {
        PostView {
            id: Uuid::from_u128(1),
            caption: "hi".into(),
            image_url: "https://cdn/p.jpg".into(),
            image_variants: None,
            created_at: Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap(),
            author: PostAuthor {
                id: Uuid::from_u128(9),
                username: "a".into(),
                display_name: None,
                avatar_url: None,
            },
            like_count: 0,
            comment_count: 0,
            liked_by_me: false,
        }
    }

    fn video(kind: &str) -> VideoDto {
        VideoDto {
            id: Uuid::from_u128(2),
            author: VideoAuthor {
                id: Uuid::from_u128(9),
                username: "a".into(),
                display_name: None,
                avatar_url: None,
            },
            kind: kind.into(),
            title: "t".into(),
            description: String::new(),
            status: "ready".into(),
            visibility: "public".into(),
            thumbnail_url: None,
            hls_url: None,
            duration_ms: None,
            width: None,
            height: None,
            published_at: Some(Utc.with_ymd_and_hms(2026, 1, 2, 0, 0, 0).unwrap()),
            like_count: 0,
            comment_count: 0,
            view_count: 0,
            viewer_has_liked: false,
        }
    }

    #[test]
    fn post_card_is_the_old_post_plus_kind() {
        let json = serde_json::to_value(FeedItem::post(post())).unwrap();
        let mut old = serde_json::to_value(post()).unwrap();
        old["kind"] = "post".into();
        assert_eq!(json, old);
    }

    #[test]
    fn video_card_keeps_its_own_kind_once() {
        let text = serde_json::to_string(&FeedItem::Video(video("reel"))).unwrap();
        assert_eq!(text.matches("\"kind\"").count(), 1, "{text}");
        let json: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(json["kind"], "reel");
    }

    #[test]
    fn order_by_ids_follows_the_ref_order_and_drops_missing() {
        let ids = [Uuid::from_u128(3), Uuid::from_u128(1), Uuid::from_u128(2)];
        let items = vec![(Uuid::from_u128(1), "a"), (Uuid::from_u128(3), "c")];
        let out = order_by_ids(&ids, items, |(id, _)| *id);
        assert_eq!(
            out,
            vec![(Uuid::from_u128(3), "c"), (Uuid::from_u128(1), "a")]
        );
    }
}
