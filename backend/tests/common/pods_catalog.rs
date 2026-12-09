//! Deterministic mock content for pods: communities, channels and chat lines.
//!
//! Pure and `std`-only, shared verbatim with the dev seeder
//! (`src/bin/seed.rs` includes it with `#[path]`), like `catalog.rs`.

#[derive(Debug, Clone, Copy)]
pub struct MockChannel {
    pub name: &'static str,
    /// `text` or `announcement`.
    pub kind: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct MockPod {
    pub name: &'static str,
    pub description: &'static str,
    /// `public` or `private`.
    pub visibility: &'static str,
    /// Index into `catalog::PERSONAS` of the owner (a creator).
    pub owner: usize,
    /// Indexes into `catalog::PERSONAS` made admins.
    pub admins: &'static [usize],
    pub channels: &'static [MockChannel],
}

const fn text(name: &'static str) -> MockChannel {
    MockChannel { name, kind: "text" }
}

const fn announcement(name: &'static str) -> MockChannel {
    MockChannel {
        name,
        kind: "announcement",
    }
}

/// The first channel of every pod is `general` (the API creates it).
pub const PODS: [MockPod; 4] = [
    MockPod {
        name: "Street Photo Club",
        description: "Share your best frames from the street. Weekly themes in #announcements.",
        visibility: "public",
        owner: 0,
        admins: &[4],
        channels: &[
            text("general"),
            announcement("announcements"),
            text("gear-talk"),
        ],
    },
    MockPod {
        name: "Weeknight Cooks",
        description: "Quick recipes, swaps and kitchen disasters.",
        visibility: "public",
        owner: 1,
        admins: &[],
        channels: &[text("general"), text("recipes")],
    },
    MockPod {
        name: "Rustaceans Study Group",
        description: "Working through the book together, one chapter a week.",
        visibility: "public",
        owner: 2,
        admins: &[3],
        channels: &[text("general"), announcement("schedule"), text("help")],
    },
    MockPod {
        name: "Ride Crew (private)",
        description: "Planning weekend rides. Invite only.",
        visibility: "private",
        owner: 3,
        admins: &[],
        channels: &[text("general"), text("routes")],
    },
];

/// Chat lines; `{name}` is replaced with a member's username to make mentions.
pub const MESSAGES: [&str; 16] = [
    "Morning everyone!",
    "Has anyone tried the new route by the river?",
    "@{name} that shot from yesterday was amazing",
    "Posting the weekly theme tonight.",
    "I'm in for Saturday.",
    "Does anyone have a spare 50mm?",
    "Ha, that happened to me too 😂",
    "Thanks for the tip, @{name}!",
    "Here's what I made with the leftovers.",
    "What time are we meeting?",
    "Can someone explain lifetimes like I'm five?",
    "Welcome to the pod 👋",
    "Reminder: be kind, stay on topic.",
    "Just finished chapter 4!",
    "Rain forecast, moving it to Sunday.",
    "🔥🔥🔥",
];

/// Reactions used by the mock data (a subset of the allowed set).
pub const REACTIONS: [&str; 4] = ["👍", "❤️", "😂", "🔥"];

/// A message line with `{name}` filled in.
pub fn render_message(index: usize, mention: &str) -> String {
    MESSAGES[index % MESSAGES.len()].replace("{name}", mention)
}
