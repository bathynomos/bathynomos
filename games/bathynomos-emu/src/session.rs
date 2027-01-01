//! How a game went from its start to its end, for the journal: the pictures that the player
//! saw, and what they took from the processor and the GPU.

use std::fmt;
use std::time::{Duration, Instant};

/// How many times longer than the game asks a picture stays, from which the next one is late.
const LATE: f64 = 1.5;
/// A picture that stays this long is a stop that every player sees.
const STOP: Duration = Duration::from_millis(100);

/// Follows a game without keeping its frames: what it holds does not grow.
#[derive(Debug, Default)]
pub struct Session {
    /// When the latest picture was due, unless the game was paused since.
    latest: Option<Instant>,
    pictures: Times,
    late: u64,
    stops: u64,
    emulated: Times,
    drawn: Times,
}

impl Session {
    /// A new picture is due at `now`, in a game that shows `rate` of them a second.
    pub fn picture(&mut self, now: Instant, rate: f64) {
        if let Some(latest) = self.latest.replace(now) {
            let shown = now - latest;
            self.pictures.add(shown);
            self.late += u64::from(shown.as_secs_f64() * rate > LATE);
            self.stops += u64::from(shown >= STOP);
        }
    }

    /// The core ran for `time` to emulate a frame.
    pub fn emulated(&mut self, time: Duration) {
        self.emulated.add(time);
    }

    /// The GPU took `time` for a frame.
    pub fn drew(&mut self, time: Duration) {
        self.drawn.add(time);
    }

    /// The game is paused: the picture that stays is not late.
    pub fn paused(&mut self) {
        self.latest = None;
    }

    pub fn log(&self, options: &str) {
        tracing::info!(
            pictures = self.pictures.count,
            late = self.late,
            stops = self.stops,
            shown_ms = %self.pictures,
            emulated_ms = %self.emulated,
            drawn_ms = %self.drawn,
            options,
            "game played"
        );
    }
}

/// The width of a step of [`Times`], and how many there are.
const STEP: Duration = Duration::from_micros(250);
const STEPS: usize = 4000;

/// Times, counted by steps.
#[derive(Debug)]
struct Times {
    /// The last one also counts all that is longer.
    steps: Box<[u32]>,
    count: u64,
    longest: Duration,
}

impl Default for Times {
    fn default() -> Times {
        Times {
            steps: vec![0; STEPS].into(),
            count: 0,
            longest: Duration::ZERO,
        }
    }
}

impl Times {
    fn add(&mut self, time: Duration) {
        let step = (time.as_micros() / STEP.as_micros()).min(STEPS as u128 - 1) as usize;
        self.steps[step] += 1;
        self.count += 1;
        self.longest = self.longest.max(time);
    }

    /// The time that this part of them do not exceed, to a step.
    fn at(&self, part: f64) -> Duration {
        let wanted = (self.count as f64 * part).ceil() as u64;
        let mut seen = 0;
        for (step, &count) in (1..STEPS as u32).zip(&self.steps) {
            seen += u64::from(count);
            if seen >= wanted {
                return (STEP * step).min(self.longest);
            }
        }
        self.longest
    }
}

/// The median, the time that one in a hundred exceeds, and the longest.
impl fmt::Display for Times {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.count == 0 {
            return f.write_str("unknown");
        }
        let [median, slow, longest] =
            [self.at(0.5), self.at(0.99), self.longest].map(|time| time.as_secs_f64() * 1e3);
        write!(f, "{median:.1}/{slow:.1}/{longest:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(time: u64) -> Duration {
        Duration::from_millis(time)
    }

    #[test]
    fn a_time_is_told_by_its_median_its_slow_ones_and_its_longest() {
        let mut times = Times::default();
        assert_eq!(times.to_string(), "unknown");
        for _ in 0..97 {
            times.add(Duration::from_micros(4_050));
        }
        times.add(ms(30));
        times.add(ms(30));
        times.add(ms(2_000));
        assert_eq!(times.to_string(), "4.2/30.2/2000.0");
    }

    #[test]
    fn a_picture_is_late_after_one_that_stays_too_long() {
        let start = Instant::now();
        let mut session = Session::default();
        for at in [0, 33, 66, 133, 166, 366] {
            session.picture(start + ms(at), 30.0);
        }
        assert_eq!(
            (session.pictures.count, session.late, session.stops),
            (5, 2, 1)
        );
    }

    #[test]
    fn a_pause_makes_no_picture_late() {
        let start = Instant::now();
        let mut session = Session::default();
        session.picture(start, 60.0);
        session.paused();
        session.picture(start + ms(60_000), 60.0);
        session.picture(start + ms(60_016), 60.0);
        assert_eq!((session.pictures.count, session.late), (1, 0));
    }
}
