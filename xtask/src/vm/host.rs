//! When the host stood still. A hosted runner is a virtual machine too, which can stop for
//! seconds: the guest stops with it, and a program in it misses its watchdog through no fault of
//! its own.

use std::fmt;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

const INTERVAL: Duration = Duration::from_millis(200);
/// A thread that wakes this late was held up with all the others, not by them.
const SHORTEST_STOP: Duration = Duration::from_secs(1);

/// A time during which the host ran nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Stop {
    /// How long after the start of the guest it ended.
    until_ms: u64,
    length_ms: u64,
}

impl Stop {
    /// Between two looks at the clock, `INTERVAL` apart on a host that runs.
    fn between(before: Duration, now: Duration) -> Option<Self> {
        let length = now.saturating_sub(before).saturating_sub(INTERVAL);
        (length >= SHORTEST_STOP).then(|| Self {
            until_ms: millis(now),
            length_ms: millis(length),
        })
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the host stood still for {} ms, until {} ms after the start of the guest",
            self.length_ms, self.until_ms
        )
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Looks at the clock until it is asked for what it saw.
pub struct Watch {
    over: Sender<()>,
    stops: JoinHandle<Vec<Stop>>,
}

impl Watch {
    pub fn start() -> Self {
        let (over, is_over) = mpsc::channel();
        let stops = thread::spawn(move || {
            let start = Instant::now();
            let mut before = Duration::ZERO;
            let mut stops = Vec::new();
            while is_over.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                let now = start.elapsed();
                stops.extend(Stop::between(before, now));
                before = now;
            }
            stops
        });
        Self { over, stops }
    }

    pub fn stops(self) -> Vec<Stop> {
        drop(self.over);
        self.stops.join().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_late_look_is_a_stop() {
        let at = Duration::from_millis;
        assert_eq!(Stop::between(at(1000), at(1200)), None);
        assert_eq!(Stop::between(at(1000), at(2100)), None);
        assert_eq!(
            Stop::between(at(1000), at(5200)),
            Some(Stop {
                until_ms: 5200,
                length_ms: 4000,
            })
        );
    }
}
