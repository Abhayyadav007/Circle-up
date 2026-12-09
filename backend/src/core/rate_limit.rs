//! In-process sliding-window rate limiter.
//!
//! Per instance: with several API instances each enforces its own window, so
//! the effective limit is approximate. Good enough for spam protection; move
//! to Redis alongside the realtime hub when scaling out.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Keys tracked before idle ones are swept, bounding memory.
const SWEEP_AT: usize = 10_000;

pub struct RateLimiter<K> {
    max: usize,
    window: Duration,
    hits: Mutex<HashMap<K, VecDeque<Instant>>>,
}

impl<K: Hash + Eq + Clone> RateLimiter<K> {
    /// Allow at most `max` hits per `window` for each key.
    pub fn new(max: u32, window: Duration) -> Self {
        Self {
            max: max.max(1) as usize,
            window,
            hits: Mutex::new(HashMap::new()),
        }
    }

    /// Record a hit for `key` now. `Err(retry_after)` when over the limit
    /// (the rejected hit is not recorded).
    pub fn check(&self, key: &K) -> Result<(), Duration> {
        self.check_at(key, Instant::now())
    }

    /// [`RateLimiter::check`] at an explicit instant (tests).
    pub fn check_at(&self, key: &K, now: Instant) -> Result<(), Duration> {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let window = self.window;
        let expired = |t: &Instant| now.saturating_duration_since(*t) >= window;
        if hits.len() >= SWEEP_AT {
            hits.retain(|_, q| q.back().is_some_and(|t| !expired(t)));
        }
        let q = hits.entry(key.clone()).or_default();
        while q.front().is_some_and(expired) {
            q.pop_front();
        }
        if q.len() >= self.max {
            let oldest = *q.front().expect("non-empty when over the limit");
            return Err(window.saturating_sub(now.saturating_duration_since(oldest)));
        }
        q.push_back(now);
        Ok(())
    }

    /// Keys currently tracked.
    pub fn tracked(&self) -> usize {
        self.hits.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_up_to_max_per_window_then_reports_retry_after() {
        let rl = RateLimiter::new(3, Duration::from_secs(10));
        let t0 = Instant::now();
        for i in 0..3 {
            assert!(rl.check_at(&"k", t0 + Duration::from_secs(i)).is_ok());
        }
        let retry = rl.check_at(&"k", t0 + Duration::from_secs(4)).unwrap_err();
        assert_eq!(
            retry,
            Duration::from_secs(6),
            "oldest hit leaves the window at t0+10"
        );
        // Rejected hits do not extend the window.
        assert!(rl.check_at(&"k", t0 + Duration::from_secs(10)).is_ok());
    }

    #[test]
    fn keys_are_independent() {
        let rl = RateLimiter::new(1, Duration::from_secs(60));
        let t0 = Instant::now();
        assert!(rl.check_at(&("u1", "c1"), t0).is_ok());
        assert!(rl.check_at(&("u1", "c2"), t0).is_ok());
        assert!(rl.check_at(&("u2", "c1"), t0).is_ok());
        assert!(rl.check_at(&("u1", "c1"), t0).is_err());
    }

    #[test]
    fn idle_keys_are_swept_to_bound_memory() {
        let rl = RateLimiter::new(1, Duration::from_millis(1));
        let t0 = Instant::now();
        for i in 0..(SWEEP_AT + 5) {
            rl.check_at(&i, t0).unwrap();
        }
        let later = t0 + Duration::from_secs(1);
        rl.check_at(&usize::MAX, later).unwrap();
        assert!(
            rl.tracked() < SWEEP_AT,
            "expired keys removed: {}",
            rl.tracked()
        );
    }

    #[test]
    fn zero_max_is_treated_as_one() {
        let rl = RateLimiter::new(0, Duration::from_secs(1));
        let t0 = Instant::now();
        assert!(rl.check_at(&1, t0).is_ok());
        assert!(rl.check_at(&1, t0).is_err());
    }
}
