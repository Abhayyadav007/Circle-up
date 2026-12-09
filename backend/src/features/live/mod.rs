//! `live` slice: phone-only live streaming. The phone uploads ~4 s chunks; the
//! server converts each to an MPEG-TS segment, keeps a sliding-window HLS
//! playlist under `live/{id}/`, serves chat over REST polling, counts viewers
//! from heartbeats, and turns the recording into a VOD video on end.
//! See `README.md` and `docs/superpowers/specs/2026-12-10-live-design.md`.

pub mod playlist;
pub mod rules;
