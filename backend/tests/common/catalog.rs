//! Deterministic mock content: personas, titles, captions, comments, and a
//! view schedule spread across days.
//!
//! Pure and `std`-only, so it is unit-testable without a database and shared
//! verbatim with the dev seeder (`src/bin/seed.rs` includes it with `#[path]`).

/// Every mock account's email ends with this; `seed --reset` deletes exactly
/// the users whose email matches it.
pub const MOCK_EMAIL_DOMAIN: &str = "mock.circleup.test";

/// Password of every mock account, so seeded users can sign in.
pub const MOCK_PASSWORD: &str = "mock-password-123";

pub fn mock_email(username: &str) -> String {
    format!("{username}@{MOCK_EMAIL_DOMAIN}")
}

pub fn is_mock_email(email: &str) -> bool {
    email
        .rsplit_once('@')
        .is_some_and(|(local, domain)| !local.is_empty() && domain == MOCK_EMAIL_DOMAIN)
}

/// SQL `LIKE` pattern matching exactly the mock emails.
pub fn mock_email_like() -> String {
    format!("%@{MOCK_EMAIL_DOMAIN}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Uploads reels, videos and posts.
    Creator,
    /// Watches, likes, comments and follows.
    Viewer,
}

#[derive(Debug, Clone, Copy)]
pub struct Persona {
    pub username: &'static str,
    pub display_name: &'static str,
    pub bio: &'static str,
    pub role: Role,
}

/// Mock people. Usernames are 3–30 chars, lowercase, unique, prefixed `mock_`.
pub const PERSONAS: [Persona; 8] = [
    Persona {
        username: "mock_ava",
        display_name: "Ava Lens",
        bio: "Street photography and 60-second city walks.",
        role: Role::Creator,
    },
    Persona {
        username: "mock_ben",
        display_name: "Ben Cooks",
        bio: "Fast recipes for slow evenings.",
        role: Role::Creator,
    },
    Persona {
        username: "mock_cleo",
        display_name: "Cleo Codes",
        bio: "Explaining software one whiteboard at a time.",
        role: Role::Creator,
    },
    Persona {
        username: "mock_dev",
        display_name: "Dev Rides",
        bio: "Cycling, maps and long weekends.",
        role: Role::Creator,
    },
    Persona {
        username: "mock_eli",
        display_name: "Eli",
        bio: "",
        role: Role::Viewer,
    },
    Persona {
        username: "mock_fay",
        display_name: "Fay",
        bio: "Here for the recipes.",
        role: Role::Viewer,
    },
    Persona {
        username: "mock_gus",
        display_name: "Gus",
        bio: "",
        role: Role::Viewer,
    },
    Persona {
        username: "mock_hana",
        display_name: "Hana",
        bio: "Lurker turned commenter.",
        role: Role::Viewer,
    },
];

pub fn creators() -> impl Iterator<Item = &'static Persona> {
    PERSONAS.iter().filter(|p| p.role == Role::Creator)
}

pub fn viewers() -> impl Iterator<Item = &'static Persona> {
    PERSONAS.iter().filter(|p| p.role == Role::Viewer)
}

pub const REEL_TITLES: [&str; 8] = [
    "Golden hour in 30 seconds",
    "One-pan pasta, sped up",
    "Rubber duck debugging",
    "Downhill, no brakes",
    "Rainy window loop",
    "Knife skills: onions",
    "Tabs vs spaces (a reel)",
    "Sunrise climb",
];

pub const VIDEO_TITLES: [&str; 8] = [
    "A full day shooting film in the old town",
    "Weeknight curry from scratch",
    "Rust ownership explained with sticky notes",
    "Bikepacking the coast: day one",
    "Editing my photos start to finish",
    "Five sauces every cook should know",
    "How a database index really works",
    "Fixing a flat on the trail",
];

pub const POST_CAPTIONS: [&str; 6] = [
    "Contact sheet from Saturday",
    "Mise en place",
    "Today's whiteboard",
    "Map of the next trip",
    "New lens day",
    "Leftovers, but make it nice",
];

pub const COMMENTS: [&str; 10] = [
    "This is great!",
    "How long did this take you?",
    "Saving this for later.",
    "The colours here are unreal.",
    "Could you do a part two?",
    "First time I've understood this.",
    "Where was this filmed?",
    "Love the pacing.",
    "Tried it tonight, worked perfectly.",
    "Subscribed.",
];

pub const REPLIES: [&str; 6] = [
    "Thank you!",
    "About two hours, mostly editing.",
    "Part two is coming next week.",
    "Agreed!",
    "Same here.",
    "Glad it helped.",
];

/// Pick from a non-empty list by any index (wraps around).
/// Live stream titles (≤ 100 chars).
pub const LIVE_TITLES: [&str; 5] = [
    "Sunday morning studio session",
    "Q&A: ask me anything",
    "Cooking dinner live",
    "Sunset walk by the river",
    "Editing my next video",
];

/// Live chat lines (≤ 500 chars).
pub const LIVE_CHAT: [&str; 8] = [
    "Hi from Lisbon! 👋",
    "First time catching you live",
    "What camera is this?",
    "The audio is great today",
    "Can you show that again?",
    "🔥🔥🔥",
    "Love this, thanks for streaming",
    "Will this be saved as a video?",
];

pub fn pick<T: Copy>(items: &[T], index: usize) -> T {
    items[index % items.len()]
}

/// Small deterministic PRNG (SplitMix64): same seed, same mock data.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Uniform in `lo..=hi` (`lo <= hi`).
    pub fn range(&mut self, lo: u32, hi: u32) -> u32 {
        assert!(lo <= hi, "empty range {lo}..={hi}");
        lo + (self.next_u64() % u64::from(hi - lo + 1)) as u32
    }

    /// True with probability `percent`/100.
    pub fn chance(&mut self, percent: u32) -> bool {
        self.range(1, 100) <= percent
    }
}

/// One mock view to insert: on the UTC calendar day `days_ago` days before
/// today (0 = today), `minute_of_day` minutes after its midnight, and how much
/// was watched. Inserters clamp today's views to "now" so none are in the
/// future (see [`planned_view_at_sql`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlannedView {
    pub days_ago: u32,
    pub minute_of_day: u32,
    pub watched_ms: i32,
}

/// SQL expression for a [`PlannedView`]'s timestamp, with `$days_ago` and
/// `$minute` as the given bind parameters: inside that UTC day, never later
/// than one second ago.
pub fn planned_view_at_sql(days_ago: &str, minute: &str) -> String {
    format!(
        "LEAST(now() - interval '1 second', \
               ((now() AT TIME ZONE 'UTC')::date - {days_ago}::int)::timestamp AT TIME ZONE 'UTC' \
               + make_interval(mins => {minute}::int))"
    )
}

/// A plausible view history for one video over the last `days` days: a few
/// views every day, more on recent days, with watch time up to `duration_ms`.
/// Deterministic for a given `seed`.
pub fn view_schedule(seed: u64, days: u32, duration_ms: i32) -> Vec<PlannedView> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    for days_ago in 0..days {
        // Recent days are busier: 1–3 views at the far end, up to 1–8 today.
        let boost = (days - days_ago) * 5 / days.max(1);
        let count = rng.range(1, 3 + boost);
        for _ in 0..count {
            let max_watch = duration_ms.max(1) as u32;
            out.push(PlannedView {
                days_ago,
                minute_of_day: rng.range(0, 1_439),
                watched_ms: rng.range(max_watch / 4, max_watch) as i32,
            });
        }
    }
    out
}
