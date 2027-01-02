//! The refreshes of an output that no display paces, virtual or remote.

use std::time::{Duration, Instant};

/// Its refresh rate, in mHz.
pub const REFRESH_MHZ: i32 = 60_000;

/// The first refresh after `now` of an output that began to refresh at `since`.
pub fn next_refresh(since: Instant, now: Instant) -> Instant {
    let rate = u128::from(REFRESH_MHZ.unsigned_abs());
    let refresh = now.duration_since(since).as_micros() * rate / 1_000_000_000 + 1;
    let after = (refresh * 1_000_000_000).div_ceil(rate);
    since + Duration::from_micros(u64::try_from(after).unwrap_or(u64::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_display_refreshes_at_its_rate_whenever_a_frame_comes() {
        let since = Instant::now();
        let at = |micros| next_refresh(since, since + Duration::from_micros(micros)) - since;
        assert_eq!(at(0), Duration::from_micros(16_667));
        assert_eq!(at(16_666), Duration::from_micros(16_667));
        assert_eq!(at(16_667), Duration::from_micros(33_334));
        // An hour of frames, each asked for as the last is shown.
        let mut now = since;
        for _ in 0..60 * 3600 {
            now = next_refresh(since, now);
        }
        assert_eq!(now - since, Duration::from_secs(3600));
    }
}
