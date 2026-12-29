//! One clock for everything the engine reports.

use std::sync::OnceLock;
use std::time::Instant;

/// Nanoseconds since the first call, never 0.
pub fn now_ns() -> u64 {
    at_ns(Instant::now())
}

pub fn at_ns(t: Instant) -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    t.saturating_duration_since(*START.get_or_init(Instant::now)).as_nanos() as u64 + 1
}
