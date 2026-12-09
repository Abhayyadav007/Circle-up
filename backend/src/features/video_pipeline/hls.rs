//! Pure HLS packaging rules (no I/O): output frame rate, GOP length, H.264
//! level, the `CODECS` string, bandwidth measured from real segments, and the
//! master playlist.
//!
//! The targets follow Apple's HLS authoring specification, which iOS
//! `AVPlayer` is strictest about: fMP4 (CMAF) segments, a closed GOP of fixed
//! length so every segment opens on an IDR frame, constant frame rate, and a
//! master playlist that declares `CODECS`, `RESOLUTION`, `FRAME-RATE`,
//! `BANDWIDTH` (peak) and `AVERAGE-BANDWIDTH`.

/// A frame rate as an exact rational, e.g. `30000/1001` for NTSC 29.97.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrameRate {
    pub num: u32,
    pub den: u32,
}

impl FrameRate {
    /// Parse ffprobe's `avg_frame_rate` / `r_frame_rate` (`"num/den"`).
    /// `None` for `0/0` and anything unusable.
    pub fn parse(s: &str) -> Option<Self> {
        let (num, den) = s.trim().split_once('/')?;
        let (num, den) = (num.parse::<u32>().ok()?, den.parse::<u32>().ok()?);
        (num > 0 && den > 0).then_some(Self { num, den })
    }

    pub fn as_f64(self) -> f64 {
        f64::from(self.num) / f64::from(self.den)
    }

    /// The value for ffmpeg's `-r`.
    pub fn to_ffmpeg(self) -> String {
        format!("{}/{}", self.num, self.den)
    }

    /// The value for a playlist's `FRAME-RATE` attribute (three decimals).
    pub fn attribute(self) -> String {
        format!("{:.3}", self.as_f64())
    }
}

const fn fr(num: u32, den: u32) -> FrameRate {
    FrameRate { num, den }
}

/// Rates players and encoders know well; sources near one are snapped to it.
const STANDARD_RATES: [FrameRate; 8] = [
    fr(24_000, 1_001),
    fr(24, 1),
    fr(25, 1),
    fr(30_000, 1_001),
    fr(30, 1),
    fr(50, 1),
    fr(60_000, 1_001),
    fr(60, 1),
];
/// Relative distance within which a source rate snaps to a standard one.
const SNAP_TOLERANCE: f64 = 0.015;
const MAX_RATE: FrameRate = fr(60, 1);
const DEFAULT_RATE: FrameRate = fr(30, 1);

/// The constant frame rate to encode at. Phone recordings are variable frame
/// rate; HLS players want constant, so the source's average rate is snapped to
/// the nearest standard rate, capped at 60, and unknown becomes 30.
pub fn output_frame_rate(source: Option<FrameRate>) -> FrameRate {
    let Some(source) = source else {
        return DEFAULT_RATE;
    };
    let f = source.as_f64();
    if f > MAX_RATE.as_f64() * (1.0 + SNAP_TOLERANCE) {
        return MAX_RATE;
    }
    let nearest = STANDARD_RATES
        .iter()
        .copied()
        .min_by(|a, b| {
            (a.as_f64() - f)
                .abs()
                .partial_cmp(&(b.as_f64() - f).abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(DEFAULT_RATE);
    if ((nearest.as_f64() - f) / nearest.as_f64()).abs() <= SNAP_TOLERANCE {
        nearest
    } else {
        fr((f.round() as u32).max(1), 1)
    }
}

/// Frames per GOP so that exactly one keyframe opens every segment.
pub fn gop_frames(rate: FrameRate, segment_secs: u32) -> u32 {
    ((rate.as_f64() * f64::from(segment_secs)).round() as u32).max(1)
}

/// `(level_idc, max frame size in macroblocks, max macroblocks per second)`
/// from the H.264 spec, Table A-1, from level 3.0 (every iOS device) upward.
const LEVELS: [(u8, u64, f64); 7] = [
    (30, 1_620, 40_500.0),
    (31, 3_600, 108_000.0),
    (32, 5_120, 216_000.0),
    (40, 8_192, 245_760.0),
    (42, 8_704, 522_240.0),
    (50, 22_080, 589_824.0),
    (51, 36_864, 983_040.0),
];

/// Smallest H.264 level (as `level_idc`, e.g. 31 for 3.1) that allows a
/// `width`x`height` picture at `rate`.
pub fn h264_level(width: i32, height: i32, rate: FrameRate) -> u8 {
    let mbs = |px: i32| (px.max(1) as u64).div_ceil(16);
    let frame = mbs(width) * mbs(height);
    let per_sec = frame as f64 * rate.as_f64();
    LEVELS
        .iter()
        .find(|(_, max_fs, max_mbps)| frame <= *max_fs && per_sec <= *max_mbps)
        .map_or(51, |(level, _, _)| *level)
}

/// RFC 6381 `CODECS` value: H.264 High profile (`64`), no constraint flags,
/// the given level, plus AAC-LC when there is sound.
pub fn codecs(level: u8, has_audio: bool) -> String {
    let video = format!("avc1.6400{level:02x}");
    if has_audio {
        format!("{video},mp4a.40.2")
    } else {
        video
    }
}

/// The parts of a media playlist the packager needs.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaPlaylist {
    /// `#EXT-X-MAP` URI (fMP4 init segment).
    pub init: Option<String>,
    /// `(duration seconds, uri)` per segment, in order.
    pub segments: Vec<(f64, String)>,
}

impl MediaPlaylist {
    pub fn parse(text: &str) -> Self {
        let mut init = None;
        let mut segments = Vec::new();
        let mut pending: Option<f64> = None;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
                init = rest
                    .split_once("URI=\"")
                    .and_then(|(_, v)| v.split_once('"'))
                    .map(|(uri, _)| uri.to_string());
            } else if let Some(rest) = line.strip_prefix("#EXTINF:") {
                pending = rest.split(',').next().and_then(|d| d.trim().parse().ok());
            } else if !line.starts_with('#') {
                if let Some(duration) = pending.take() {
                    segments.push((duration, line.to_string()));
                }
            }
        }
        Self { init, segments }
    }
}

/// Segments shorter than this do not set the peak bitrate.
const MIN_PEAK_SEGMENT_SECS: f64 = 1.0;

/// Bits per second of a rendition, measured from its segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bandwidth {
    /// Highest single-segment bitrate (`BANDWIDTH`).
    pub peak: u64,
    /// Whole-rendition bitrate (`AVERAGE-BANDWIDTH`).
    pub average: u64,
}

impl Bandwidth {
    /// From `(duration seconds, size bytes)` per segment; rounds up, never 0.
    pub fn measure(segments: &[(f64, u64)]) -> Self {
        let valid = segments.iter().filter(|(d, _)| *d > 0.0);
        let bits = |bytes: u64| bytes as f64 * 8.0;
        let peak_of = |min_secs: f64| {
            valid
                .clone()
                .filter(|(d, _)| *d >= min_secs)
                .map(|(d, b)| bits(*b) / d)
                .fold(0.0_f64, f64::max)
        };
        // A short tail segment (a clip a frame past the grid) has a
        // meaningless instantaneous rate; only count it if nothing is longer.
        let peak = match peak_of(MIN_PEAK_SEGMENT_SECS) {
            p if p > 0.0 => p,
            _ => peak_of(0.0),
        };
        let (secs, bytes) = valid.fold((0.0, 0u64), |(s, b), (d, n)| (s + d, b + n));
        let average = if secs > 0.0 { bits(bytes) / secs } else { 0.0 };
        let average = (average.ceil() as u64).max(1);
        Self {
            peak: (peak.ceil() as u64).max(average),
            average,
        }
    }
}

/// One `#EXT-X-STREAM-INF` entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub uri: String,
    pub width: i32,
    pub height: i32,
    pub bandwidth: Bandwidth,
    pub codecs: String,
    pub frame_rate: FrameRate,
}

/// The HLS master playlist. Version 7 because the renditions are fMP4.
pub fn master_playlist(variants: &[Variant]) -> String {
    let mut out = String::from("#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n");
    for v in variants {
        out.push_str(&format!(
            "#EXT-X-STREAM-INF:BANDWIDTH={},AVERAGE-BANDWIDTH={},CODECS=\"{}\",\
             RESOLUTION={}x{},FRAME-RATE={}\n{}\n",
            v.bandwidth.peak,
            v.bandwidth.average,
            v.codecs,
            v.width,
            v.height,
            v.frame_rate.attribute(),
            v.uri
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const NTSC_30: FrameRate = FrameRate {
        num: 30_000,
        den: 1_001,
    };

    #[test]
    fn frame_rate_parses_ffprobe_rationals() {
        assert_eq!(FrameRate::parse("30000/1001"), Some(NTSC_30));
        assert_eq!(
            FrameRate::parse("25/1"),
            Some(FrameRate { num: 25, den: 1 })
        );
        assert_eq!(FrameRate::parse("0/0"), None);
        assert_eq!(FrameRate::parse("30/0"), None);
        assert_eq!(FrameRate::parse("abc"), None);
        assert_eq!(FrameRate::parse(""), None);
    }

    #[test]
    fn output_frame_rate_snaps_to_standard_rates() {
        let fps = |s: &str| output_frame_rate(FrameRate::parse(s));
        assert_eq!(fps("30000/1001"), NTSC_30);
        assert_eq!(fps("24/1"), FrameRate { num: 24, den: 1 });
        assert_eq!(fps("25/1"), FrameRate { num: 25, den: 1 });
        assert_eq!(
            fps("60000/1001"),
            FrameRate {
                num: 60_000,
                den: 1_001
            }
        );
        // Phone recordings are variable frame rate; their average lands near 30.
        assert_eq!(fps("17982/600"), NTSC_30);
        assert_eq!(fps("3011/100"), FrameRate { num: 30, den: 1 });
    }

    #[test]
    fn output_frame_rate_caps_high_rates_and_defaults_unknown() {
        let fps = |s: &str| output_frame_rate(FrameRate::parse(s));
        assert_eq!(fps("120/1"), FrameRate { num: 60, den: 1 });
        assert_eq!(fps("240/1"), FrameRate { num: 60, den: 1 });
        assert_eq!(output_frame_rate(None), FrameRate { num: 30, den: 1 });
    }

    #[test]
    fn output_frame_rate_keeps_low_rates_as_whole_numbers() {
        let fps = |s: &str| output_frame_rate(FrameRate::parse(s));
        assert_eq!(fps("15/1"), FrameRate { num: 15, den: 1 });
        assert_eq!(fps("1/1"), FrameRate { num: 1, den: 1 });
        assert_eq!(fps("1/3"), FrameRate { num: 1, den: 1 });
    }

    #[test]
    fn frame_rate_renders_for_ffmpeg_and_playlists() {
        assert_eq!(NTSC_30.to_ffmpeg(), "30000/1001");
        assert_eq!(NTSC_30.attribute(), "29.970");
        assert_eq!(FrameRate { num: 24, den: 1 }.attribute(), "24.000");
    }

    #[test]
    fn gop_is_one_segment_long() {
        assert_eq!(gop_frames(FrameRate { num: 30, den: 1 }, 4), 120);
        assert_eq!(gop_frames(FrameRate { num: 24, den: 1 }, 4), 96);
        assert_eq!(gop_frames(NTSC_30, 4), 120);
        assert_eq!(gop_frames(FrameRate { num: 1, den: 1 }, 4), 4);
    }

    #[test]
    fn h264_level_is_the_smallest_that_fits_size_and_rate() {
        let at = |w, h, fps: u32| h264_level(w, h, FrameRate { num: fps, den: 1 });
        assert_eq!(at(426, 240, 30), 30);
        assert_eq!(at(640, 360, 30), 30);
        assert_eq!(at(1280, 720, 30), 31);
        assert_eq!(at(1280, 720, 60), 32);
        assert_eq!(at(1920, 1080, 30), 40);
        assert_eq!(at(1080, 1920, 30), 40);
        assert_eq!(at(1920, 1080, 60), 42);
    }

    #[test]
    fn codecs_names_high_profile_level_and_aac_lc() {
        assert_eq!(codecs(31, true), "avc1.64001f,mp4a.40.2");
        assert_eq!(codecs(30, false), "avc1.64001e");
        assert_eq!(codecs(42, true), "avc1.64002a,mp4a.40.2");
    }

    #[test]
    fn media_playlist_lists_init_and_segments() {
        let text = "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-TARGETDURATION:4\n\
                    #EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:4.000000,\nseg_000.m4s\n\
                    #EXTINF:2.5,\nseg_001.m4s\n#EXT-X-ENDLIST\n";
        let playlist = MediaPlaylist::parse(text);
        assert_eq!(playlist.init.as_deref(), Some("init.mp4"));
        assert_eq!(
            playlist.segments,
            vec![
                (4.0, "seg_000.m4s".to_string()),
                (2.5, "seg_001.m4s".to_string())
            ]
        );
    }

    #[test]
    fn bandwidth_is_peak_and_average_segment_bitrate() {
        // 4 s of 400 kB = 800 kbit/s; 2 s of 300 kB = 1200 kbit/s.
        let bw = Bandwidth::measure(&[(4.0, 400_000), (2.0, 300_000)]);
        assert_eq!(bw.peak, 1_200_000);
        assert_eq!(bw.average, 933_334, "700 kB * 8 / 6 s, rounded up");
    }

    #[test]
    fn bandwidth_peak_ignores_a_one_frame_tail_segment() {
        // A clip a frame longer than the grid ends in a 1-frame segment whose
        // instantaneous rate says nothing about the stream.
        let bw = Bandwidth::measure(&[(4.0, 204_822), (0.041_667, 10_362)]);
        assert_eq!(bw.average, 425_932);
        assert_eq!(bw.peak, 425_932, "never below the average (spec invariant)");
        let bw = Bandwidth::measure(&[(4.0, 204_822), (4.0, 300_000), (0.041_667, 10_362)]);
        assert_eq!(bw.peak, 600_000);
        // ...unless every segment is that short.
        assert_eq!(Bandwidth::measure(&[(0.5, 1_000)]).peak, 16_000);
    }

    #[test]
    fn bandwidth_ignores_empty_segments_and_never_reports_zero() {
        assert_eq!(
            Bandwidth::measure(&[(4.0, 400_000), (0.0, 10)]).peak,
            800_000
        );
        let none = Bandwidth::measure(&[]);
        assert!(none.peak >= 1 && none.average >= 1);
    }

    #[test]
    fn master_playlist_declares_every_attribute_avplayer_wants() {
        let variants = [
            Variant {
                uri: "360p/index.m3u8".into(),
                width: 640,
                height: 360,
                bandwidth: Bandwidth {
                    peak: 900_000,
                    average: 700_000,
                },
                codecs: codecs(30, true),
                frame_rate: FrameRate { num: 30, den: 1 },
            },
            Variant {
                uri: "720p/index.m3u8".into(),
                width: 1280,
                height: 720,
                bandwidth: Bandwidth {
                    peak: 3_000_000,
                    average: 2_100_000,
                },
                codecs: codecs(31, true),
                frame_rate: FrameRate { num: 30, den: 1 },
            },
        ];
        assert_eq!(
            master_playlist(&variants),
            "#EXTM3U\n#EXT-X-VERSION:7\n#EXT-X-INDEPENDENT-SEGMENTS\n\
             #EXT-X-STREAM-INF:BANDWIDTH=900000,AVERAGE-BANDWIDTH=700000,\
             CODECS=\"avc1.64001e,mp4a.40.2\",RESOLUTION=640x360,FRAME-RATE=30.000\n\
             360p/index.m3u8\n\
             #EXT-X-STREAM-INF:BANDWIDTH=3000000,AVERAGE-BANDWIDTH=2100000,\
             CODECS=\"avc1.64001f,mp4a.40.2\",RESOLUTION=1280x720,FRAME-RATE=30.000\n\
             720p/index.m3u8\n"
        );
    }
}
