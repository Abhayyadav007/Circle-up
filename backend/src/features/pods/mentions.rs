//! `@username` mention parsing. Pure; the handler keeps only names that are
//! members of the pod.

/// Most mentions recorded per message; extra ones are ignored.
pub const MAX_MENTIONS: usize = 20;

/// Lower-cased, de-duplicated usernames mentioned in `body`, in order of first
/// appearance, at most [`MAX_MENTIONS`].
///
/// A mention is `@` + 3–30 of `[A-Za-z0-9_]`, where the `@` is at the start or
/// follows a non-word character (so `me@example.com` is not a mention) and the
/// name is not followed by more word characters (a 31-char run is ignored).
pub fn parse_mentions(body: &str) -> Vec<String> {
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let chars: Vec<char> = body.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() && out.len() < MAX_MENTIONS {
        if chars[i] != '@' || (i > 0 && is_word(chars[i - 1])) {
            i += 1;
            continue;
        }
        let start = i + 1;
        let mut end = start;
        while end < chars.len() && is_word(chars[end]) {
            end += 1;
        }
        // Not followed by a non-ASCII letter that would make it a longer word
        // (e.g. "@clé"), and of the right length.
        let glued = end < chars.len() && chars[end].is_alphanumeric();
        if !glued && (3..=30).contains(&(end - start)) {
            let name: String = chars[start..end].iter().collect::<String>().to_lowercase();
            if !out.contains(&name) {
                out.push(name);
            }
        }
        i = end.max(start);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_mentions_case_insensitively_without_duplicates() {
        assert_eq!(
            parse_mentions("hey @Ava and @ben_2, @ava again!"),
            vec!["ava".to_string(), "ben_2".to_string()]
        );
    }

    #[test]
    fn ignores_emails_short_long_and_bare_ats() {
        assert!(parse_mentions("mail me@example.com").is_empty());
        assert!(parse_mentions("@ab is too short").is_empty());
        assert!(parse_mentions(&format!("@{}", "a".repeat(31))).is_empty());
        assert_eq!(
            parse_mentions(&format!("@{}", "a".repeat(30))),
            vec!["a".repeat(30)]
        );
        assert!(parse_mentions("@ @@ @!").is_empty());
        assert!(parse_mentions("").is_empty());
    }

    #[test]
    fn handles_unicode_and_punctuation_boundaries() {
        assert_eq!(parse_mentions("(@cleo)"), vec!["cleo"]);
        assert!(
            parse_mentions("hello@cleo").is_empty(),
            "looks like an email"
        );
        assert_eq!(parse_mentions("héllo @cleo"), vec!["cleo"]);
        assert_eq!(parse_mentions("🎉@dev🎉"), vec!["dev"]);
        assert_eq!(parse_mentions("@@cleo"), vec!["cleo"]);
        // Names are ASCII; "@clé" is "cl" + é: too short, not a mention.
        assert!(parse_mentions("@clé").is_empty());
        assert_eq!(parse_mentions("@cleo's"), vec!["cleo"]);
    }

    #[test]
    fn caps_the_number_of_mentions() {
        let body: String = (0..50).map(|i| format!("@user_{i:03} ")).collect();
        let found = parse_mentions(&body);
        assert_eq!(found.len(), MAX_MENTIONS);
        assert_eq!(found[0], "user_000");
    }
}
