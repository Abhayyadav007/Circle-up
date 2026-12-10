//! Pure HLS playlist rendering for a live stream.

/// Segments listed in the live playlist (older ones fall out of the window).
pub const WINDOW: usize = 6;
/// Fixed `EXT-X-TARGETDURATION` (seconds); chunks longer than this are refused.
pub const TARGET_SECS: u32 = 6;

/// One stored segment, as far as the playlist cares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaylistSegment {
    pub seq: i32,
    pub duration_ms: i32,
}

/// File name of segment `seq` inside `live/{id}/`.
pub fn segment_file(seq: i32) -> String {
    format!("seg_{seq:05}.ts")
}

/// Sliding-window live playlist over `segments` (ascending `seq`, starting at
/// 0, no gaps). Every chunk is an independent recording, so each segment after
/// the first is preceded by `#EXT-X-DISCONTINUITY`. `ended` adds ENDLIST.
pub fn live_playlist(segments: &[PlaylistSegment], ended: bool) -> String {
    let window = &segments[segments.len().saturating_sub(WINDOW)..];
    let first = window.first().map_or(0, |s| s.seq);
    // Tags sat before segments 1..first, which have left the window.
    let removed_discontinuities = (first - 1).max(0);
    let mut out = format!(
        "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:{TARGET_SECS}\n\
         #EXT-X-MEDIA-SEQUENCE:{first}\n#EXT-X-DISCONTINUITY-SEQUENCE:{removed_discontinuities}\n"
    );
    for s in window {
        if s.seq > 0 {
            out.push_str("#EXT-X-DISCONTINUITY\n");
        }
        out.push_str(&format!(
            "#EXTINF:{:.3},\n{}\n",
            f64::from(s.duration_ms) / 1000.0,
            segment_file(s.seq)
        ));
    }
    if ended {
        out.push_str("#EXT-X-ENDLIST\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(seq: i32, ms: i32) -> PlaylistSegment {
        PlaylistSegment {
            seq,
            duration_ms: ms,
        }
    }

    #[test]
    fn first_segment_has_no_discontinuity() {
        let text = live_playlist(&[seg(0, 4000)], false);
        assert_eq!(
            text,
            "#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:6\n\
             #EXT-X-MEDIA-SEQUENCE:0\n#EXT-X-DISCONTINUITY-SEQUENCE:0\n\
             #EXTINF:4.000,\nseg_00000.ts\n"
        );
    }

    #[test]
    fn every_later_segment_is_preceded_by_a_discontinuity() {
        let text = live_playlist(&[seg(0, 4000), seg(1, 3960)], false);
        assert!(text.ends_with(
            "#EXTINF:4.000,\nseg_00000.ts\n#EXT-X-DISCONTINUITY\n#EXTINF:3.960,\nseg_00001.ts\n"
        ), "{text}");
    }

    #[test]
    fn window_keeps_the_last_six_and_counts_removed_discontinuities() {
        let all: Vec<_> = (0..10).map(|s| seg(s, 4000)).collect();
        let text = live_playlist(&all, false);
        assert!(text.contains("#EXT-X-MEDIA-SEQUENCE:4\n"), "{text}");
        // Segments 0..=3 left the window; tags sat before 1, 2 and 3.
        assert!(text.contains("#EXT-X-DISCONTINUITY-SEQUENCE:3\n"), "{text}");
        assert!(!text.contains("seg_00003.ts") && text.contains("seg_00004.ts"));
        assert_eq!(text.matches("#EXTINF").count(), WINDOW);
        // The first listed segment (4) still carries its own discontinuity.
        assert!(
            text.contains("#EXT-X-DISCONTINUITY\n#EXTINF:4.000,\nseg_00004.ts"),
            "{text}"
        );
    }

    #[test]
    fn ended_playlist_appends_endlist() {
        let text = live_playlist(&[seg(0, 4000)], true);
        assert!(text.ends_with("seg_00000.ts\n#EXT-X-ENDLIST\n"), "{text}");
    }

    #[test]
    fn segment_file_names_are_zero_padded() {
        assert_eq!(segment_file(7), "seg_00007.ts");
        assert_eq!(segment_file(123_456), "seg_123456.ts");
    }
}
