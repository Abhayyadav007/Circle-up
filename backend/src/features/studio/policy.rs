//! Pure rules for Studio queries: range and filter parsing, settings checks.
//! No I/O, so they are unit-tested directly.

use crate::core::error::AppError;

const VISIBILITIES: [&str; 3] = ["public", "unlisted", "private"];
const BIO_MAX_CHARS: usize = 500;
const DISPLAY_NAME_MAX_CHARS: usize = 50;
const KEY_MAX_CHARS: usize = 512;

/// `?range=` for analytics: the last N days, today included.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalyticsRange {
    Days7,
    Days28,
    Days90,
}

impl AnalyticsRange {
    pub fn parse(raw: Option<&str>) -> Result<Self, AppError> {
        match raw {
            None | Some("28d") => Ok(Self::Days28),
            Some("7d") => Ok(Self::Days7),
            Some("90d") => Ok(Self::Days90),
            Some(_) => Err(AppError::bad_request("range must be one of 7d, 28d, 90d")),
        }
    }

    pub fn days(self) -> i32 {
        match self {
            Self::Days7 => 7,
            Self::Days28 => 28,
            Self::Days90 => 90,
        }
    }
}

/// `?kind=&visibility=` for the Content list. Posts have no visibility, so a
/// visibility filter leaves them out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContentFilter {
    kind: Option<&'static str>,
    visibility: Option<&'static str>,
}

impl ContentFilter {
    pub fn parse(kind: Option<&str>, visibility: Option<&str>) -> Result<Self, AppError> {
        let kind = kind
            .map(|k| {
                ["reel", "video", "post"]
                    .into_iter()
                    .find(|&v| v == k)
                    .ok_or_else(|| AppError::bad_request("kind must be one of reel, video, post"))
            })
            .transpose()?;
        let visibility = visibility.map(parse_visibility).transpose()?;
        Ok(Self { kind, visibility })
    }

    pub fn includes_posts(&self) -> bool {
        self.visibility.is_none() && matches!(self.kind, None | Some("post"))
    }

    /// Video kinds to list; empty when only posts are wanted.
    pub fn video_kinds(&self) -> Vec<&'static str> {
        match self.kind {
            None => vec!["reel", "video"],
            Some("post") => vec![],
            Some(k) => vec![k],
        }
    }

    pub fn visibility(&self) -> Option<&'static str> {
        self.visibility
    }
}

fn parse_visibility(raw: &str) -> Result<&'static str, AppError> {
    VISIBILITIES
        .into_iter()
        .find(|&v| v == raw)
        .ok_or_else(|| AppError::bad_request("visibility must be one of public, unlisted, private"))
}

/// Check a settings patch. `keys` are the avatar/banner object keys being set
/// (`None` = clearing). Keys must be relative object keys, never URLs.
pub fn validate_settings(
    display_name: Option<&str>,
    bio: Option<&str>,
    default_visibility: Option<&str>,
    keys: &[Option<&str>],
) -> Result<(), AppError> {
    if display_name.is_some_and(|d| d.chars().count() > DISPLAY_NAME_MAX_CHARS) {
        return Err(AppError::bad_request(
            "display_name must be 50 characters or fewer",
        ));
    }
    if bio.is_some_and(|b| b.chars().count() > BIO_MAX_CHARS) {
        return Err(AppError::bad_request("bio must be 500 characters or fewer"));
    }
    if let Some(v) = default_visibility {
        parse_visibility(v)?;
    }
    for key in keys.iter().flatten() {
        let bad = key.is_empty()
            || key.len() > KEY_MAX_CHARS
            || key.starts_with('/')
            || key.contains("://")
            || key.split('/').any(|seg| seg == ".." || seg.is_empty());
        if bad {
            return Err(AppError::bad_request(
                "avatar_key/banner_key must be an object key",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analytics_range_parses_supported_ranges() {
        assert_eq!(AnalyticsRange::parse(Some("7d")).unwrap().days(), 7);
        assert_eq!(AnalyticsRange::parse(Some("28d")).unwrap().days(), 28);
        assert_eq!(AnalyticsRange::parse(Some("90d")).unwrap().days(), 90);
    }

    #[test]
    fn analytics_range_defaults_to_28_days() {
        assert_eq!(AnalyticsRange::parse(None).unwrap().days(), 28);
    }

    #[test]
    fn analytics_range_rejects_anything_else() {
        for bad in ["", "30d", "7", "1y", "-7d"] {
            assert!(AnalyticsRange::parse(Some(bad)).is_err(), "{bad}");
        }
    }

    #[test]
    fn content_filter_without_params_lists_everything() {
        let f = ContentFilter::parse(None, None).unwrap();
        assert!(f.includes_posts());
        assert_eq!(f.video_kinds(), vec!["reel", "video"]);
        assert_eq!(f.visibility(), None);
    }

    #[test]
    fn content_filter_by_video_kind_excludes_posts() {
        let f = ContentFilter::parse(Some("reel"), None).unwrap();
        assert!(!f.includes_posts());
        assert_eq!(f.video_kinds(), vec!["reel"]);
    }

    #[test]
    fn content_filter_by_post_kind_excludes_videos() {
        let f = ContentFilter::parse(Some("post"), None).unwrap();
        assert!(f.includes_posts());
        assert!(f.video_kinds().is_empty());
    }

    #[test]
    fn content_filter_by_visibility_excludes_posts_which_have_none() {
        let f = ContentFilter::parse(None, Some("private")).unwrap();
        assert!(!f.includes_posts());
        assert_eq!(f.visibility(), Some("private"));
    }

    #[test]
    fn content_filter_rejects_unknown_values() {
        assert!(ContentFilter::parse(Some("live"), None).is_err());
        assert!(ContentFilter::parse(None, Some("secret")).is_err());
    }

    #[test]
    fn settings_accept_valid_values() {
        assert!(validate_settings(
            Some("Abhay"),
            Some("hi"),
            Some("unlisted"),
            &[Some("a/b.jpg")]
        )
        .is_ok());
        assert!(validate_settings(None, None, None, &[None]).is_ok());
    }

    #[test]
    fn settings_reject_bad_default_visibility() {
        assert!(validate_settings(None, None, Some("friends"), &[]).is_err());
    }

    #[test]
    fn settings_reject_overlong_bio_and_display_name() {
        assert!(validate_settings(None, Some(&"x".repeat(501)), None, &[]).is_err());
        assert!(validate_settings(Some(&"x".repeat(51)), None, None, &[]).is_err());
    }

    #[test]
    fn settings_reject_malformed_object_keys() {
        for bad in [
            "",
            "https://evil.test/a.jpg",
            "../etc/passwd",
            "/abs/key.jpg",
        ] {
            assert!(
                validate_settings(None, None, None, &[Some(bad)]).is_err(),
                "{bad}"
            );
        }
    }
}
