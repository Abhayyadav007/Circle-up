//! Input rules for pods. Pure and unit-tested; handlers call these before any
//! I/O so hostile input never reaches the database.

use crate::core::error::AppError;

pub const POD_NAME_MAX: usize = 50;
pub const POD_DESCRIPTION_MAX: usize = 500;
pub const CHANNEL_NAME_MAX: usize = 32;
pub const MESSAGE_MAX: usize = 4_000;
pub const NONCE_MAX: usize = 64;
pub const REASON_MAX: usize = 500;
/// Longest discover search string.
pub const QUERY_MAX: usize = 50;
/// Mute bounds, minutes: one minute to seven days.
pub const MUTE_MIN_MINUTES: i64 = 1;
pub const MUTE_MAX_MINUTES: i64 = 7 * 24 * 60;
pub const MAX_CHANNELS_PER_POD: i64 = 50;
pub const MAX_OWNED_PODS: i64 = 25;

/// The reaction set. Anything else is rejected.
pub const EMOJIS: [&str; 8] = ["👍", "❤️", "😂", "😮", "😢", "🎉", "🔥", "👀"];

/// Invite code alphabet: no 0/O/1/I/L to keep codes easy to read aloud.
const INVITE_ALPHABET: &[u8] = b"ABCDEFGHJKMNPQRSTUVWXYZ23456789";
pub const INVITE_LEN: usize = 10;

/// Trimmed pod name: 1–50 chars, no control characters.
pub fn pod_name(raw: &str) -> Result<String, AppError> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("name is required"));
    }
    if name.chars().any(char::is_control) {
        return Err(AppError::bad_request("name contains control characters"));
    }
    if name.chars().count() > POD_NAME_MAX {
        return Err(AppError::bad_request(format!(
            "name must be at most {POD_NAME_MAX} characters"
        )));
    }
    Ok(name.to_string())
}

/// Description: ≤ 500 chars after trimming, no control chars except newlines.
pub fn pod_description(raw: &str) -> Result<String, AppError> {
    let d = raw.trim();
    if d.chars().any(|c| c.is_control() && c != '\n') {
        return Err(AppError::bad_request(
            "description contains control characters",
        ));
    }
    if d.chars().count() > POD_DESCRIPTION_MAX {
        return Err(AppError::bad_request(format!(
            "description must be at most {POD_DESCRIPTION_MAX} characters"
        )));
    }
    Ok(d.to_string())
}

/// Channel name: lower-cased, whitespace runs → `-`, then 1–32 of `[a-z0-9-]`.
pub fn channel_name(raw: &str) -> Result<String, AppError> {
    let slug = raw
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    if slug.is_empty() {
        return Err(AppError::bad_request("channel name is required"));
    }
    if slug.len() > CHANNEL_NAME_MAX {
        return Err(AppError::bad_request(format!(
            "channel name must be at most {CHANNEL_NAME_MAX} characters"
        )));
    }
    if !slug
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(AppError::bad_request(
            "channel name may only use a-z, 0-9 and -",
        ));
    }
    Ok(slug)
}

/// Message body: must contain a non-whitespace character, ≤ 4000 chars, no
/// control characters except newline and tab. Kept as typed (not trimmed
/// inside), but leading/trailing whitespace is removed.
pub fn message_body(raw: &str) -> Result<String, AppError> {
    let invisible = |c: char| {
        c.is_whitespace() || matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}')
    };
    let body = raw.trim_matches(invisible);
    if body.is_empty() {
        return Err(AppError::bad_request("message cannot be empty"));
    }
    if body
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(AppError::bad_request("message contains control characters"));
    }
    if body.chars().count() > MESSAGE_MAX {
        return Err(AppError::bad_request(format!(
            "message must be at most {MESSAGE_MAX} characters"
        )));
    }
    Ok(body.to_string())
}

/// Optional client nonce for idempotent sends: 1–64 printable ASCII chars.
pub fn client_nonce(raw: Option<&str>) -> Result<Option<String>, AppError> {
    match raw {
        None => Ok(None),
        Some(n)
            if !n.is_empty() && n.len() <= NONCE_MAX && n.bytes().all(|b| b.is_ascii_graphic()) =>
        {
            Ok(Some(n.to_string()))
        }
        Some(_) => Err(AppError::bad_request(format!(
            "client_nonce must be 1-{NONCE_MAX} printable ASCII characters"
        ))),
    }
}

/// Ban reason: optional, ≤ 500 chars.
pub fn reason(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(r) = raw.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if r.chars().count() > REASON_MAX || r.chars().any(|c| c.is_control() && c != '\n') {
        return Err(AppError::bad_request(format!(
            "reason must be at most {REASON_MAX} characters of text"
        )));
    }
    Ok(Some(r.to_string()))
}

pub fn mute_minutes(minutes: i64) -> Result<i64, AppError> {
    if (MUTE_MIN_MINUTES..=MUTE_MAX_MINUTES).contains(&minutes) {
        Ok(minutes)
    } else {
        Err(AppError::bad_request(format!(
            "minutes must be between {MUTE_MIN_MINUTES} and {MUTE_MAX_MINUTES}"
        )))
    }
}

/// Discover search: trimmed, ≤ 50 chars; empty means "no filter".
pub fn search_query(raw: Option<&str>) -> Result<Option<String>, AppError> {
    let Some(q) = raw.map(str::trim).filter(|q| !q.is_empty()) else {
        return Ok(None);
    };
    if q.chars().count() > QUERY_MAX || q.chars().any(char::is_control) {
        return Err(AppError::bad_request(format!(
            "q must be at most {QUERY_MAX} characters"
        )));
    }
    Ok(Some(q.to_string()))
}

pub fn is_allowed_emoji(e: &str) -> bool {
    EMOJIS.contains(&e)
}

/// A fresh random invite code.
pub fn new_invite_code() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    (0..INVITE_LEN)
        .map(|_| INVITE_ALPHABET[rng.gen_range(0..INVITE_ALPHABET.len())] as char)
        .collect()
}

/// Normalize user input (trim, upper-case) and check the shape; `None` when it
/// cannot be a valid code (so the handler can answer 404 without a query).
pub fn invite_code(raw: &str) -> Option<String> {
    let code = raw.trim().to_ascii_uppercase();
    (code.len() == INVITE_LEN && code.bytes().all(|b| INVITE_ALPHABET.contains(&b))).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(r: Result<impl std::fmt::Debug, AppError>) -> bool {
        matches!(r, Err(AppError::BadRequest(_)))
    }

    #[test]
    fn pod_names_are_trimmed_and_bounded() {
        assert_eq!(pod_name("  Film Club  ").unwrap(), "Film Club");
        assert_eq!(pod_name("日本語のポッド 🎬").unwrap(), "日本語のポッド 🎬");
        assert!(bad(pod_name("")));
        assert!(bad(pod_name("   \t ")));
        assert!(bad(pod_name("bad\u{0007}bell")));
        assert!(bad(pod_name("two\nlines")));
        assert_eq!(
            pod_name(&"é".repeat(50)).unwrap().chars().count(),
            50,
            "chars, not bytes"
        );
        assert!(bad(pod_name(&"a".repeat(51))));
    }

    #[test]
    fn descriptions_allow_newlines_but_no_other_controls() {
        assert_eq!(
            pod_description("  line one\nline two ").unwrap(),
            "line one\nline two"
        );
        assert_eq!(pod_description("").unwrap(), "");
        assert!(bad(pod_description("nul\u{0000}")));
        assert!(pod_description(&"x".repeat(500)).is_ok());
        assert!(bad(pod_description(&"x".repeat(501))));
    }

    #[test]
    fn channel_names_are_slugged() {
        assert_eq!(channel_name("General Chat").unwrap(), "general-chat");
        assert_eq!(channel_name("  dev   ops ").unwrap(), "dev-ops");
        assert_eq!(channel_name("news-2026").unwrap(), "news-2026");
        assert!(bad(channel_name("")));
        assert!(bad(channel_name("   ")));
        assert!(bad(channel_name("emoji🎉")));
        assert!(bad(channel_name("under_score")));
        assert!(bad(channel_name("ünïcode")));
        assert!(channel_name(&"a".repeat(32)).is_ok());
        assert!(bad(channel_name(&"a".repeat(33))));
    }

    #[test]
    fn message_bodies_are_bounded_and_not_blank() {
        assert_eq!(message_body("  hi there \n").unwrap(), "hi there");
        assert_eq!(message_body("a\n\tb").unwrap(), "a\n\tb");
        assert_eq!(message_body("こんにちは 👋🏽").unwrap(), "こんにちは 👋🏽");
        assert!(bad(message_body("")));
        assert!(bad(message_body(" \n\t ")));
        assert!(
            bad(message_body("\u{200B}\u{FEFF}")),
            "invisible-only is blank"
        );
        assert!(bad(message_body("esc\u{001b}[31m")));
        assert!(
            message_body(&"🙂".repeat(4_000)).is_ok(),
            "4000 chars of 4 bytes each"
        );
        assert!(bad(message_body(&"a".repeat(4_001))));
    }

    #[test]
    fn nonces_reasons_mutes_and_queries() {
        assert_eq!(client_nonce(None).unwrap(), None);
        assert_eq!(
            client_nonce(Some("abc-123")).unwrap().as_deref(),
            Some("abc-123")
        );
        assert!(bad(client_nonce(Some(""))));
        assert!(bad(client_nonce(Some("has space"))));
        assert!(bad(client_nonce(Some(&"n".repeat(65)))));
        assert!(bad(client_nonce(Some("ünï"))));

        assert_eq!(reason(None).unwrap(), None);
        assert_eq!(
            reason(Some("  ")).unwrap(),
            None,
            "blank reason is no reason"
        );
        assert_eq!(reason(Some(" spam ")).unwrap().as_deref(), Some("spam"));
        assert!(bad(reason(Some(&"r".repeat(501)))));

        assert_eq!(mute_minutes(1).unwrap(), 1);
        assert_eq!(mute_minutes(10_080).unwrap(), 10_080);
        assert!(bad(mute_minutes(0)));
        assert!(bad(mute_minutes(-5)));
        assert!(bad(mute_minutes(10_081)));
        assert!(bad(mute_minutes(i64::MAX)));

        assert_eq!(search_query(None).unwrap(), None);
        assert_eq!(search_query(Some("  ")).unwrap(), None);
        assert_eq!(
            search_query(Some(" film ")).unwrap().as_deref(),
            Some("film")
        );
        assert!(bad(search_query(Some(&"q".repeat(51)))));
    }

    #[test]
    fn only_the_reaction_set_is_allowed() {
        for e in EMOJIS {
            assert!(is_allowed_emoji(e), "{e}");
        }
        for e in ["", "x", "👍👍", "💩", "❤", "<script>", "👍🏽"] {
            assert!(!is_allowed_emoji(e), "{e:?}");
        }
    }

    #[test]
    fn invite_codes_are_random_readable_and_normalized() {
        let a = new_invite_code();
        let b = new_invite_code();
        assert_ne!(a, b);
        assert_eq!(a.len(), INVITE_LEN);
        assert!(a.bytes().all(|c| INVITE_ALPHABET.contains(&c)), "{a}");
        assert_eq!(
            invite_code(&format!("  {}  ", a.to_lowercase())),
            Some(a.clone())
        );
        assert_eq!(invite_code(""), None);
        assert_eq!(invite_code("SHORT"), None);
        assert_eq!(invite_code("ABCDEFGHJ0"), None, "0 is not in the alphabet");
        assert_eq!(invite_code(&"A".repeat(500)), None);
        assert_eq!(invite_code("ABCDEFGHJ'"), None);
    }
}
