//! What tells whether a game keeps up: the frames it was late for, and the time that the
//! GPU, or else the processor, took for them.

use std::collections::HashMap;
use std::fs;
use std::time::{Duration, Instant};

use bathynomos_engine::levels::{Scale, Stretch};

use crate::pacing::LOCK_TOLERANCE;

/// Play left out when a game starts, and when it comes back or is drawn at another level: the
/// caches are cold, and the clocks of the GPU have not risen.
const START: Duration = Duration::from_secs(10);
const RETURN: Duration = Duration::from_secs(2);
/// The play that is judged as one.
const STRETCH: Duration = Duration::from_secs(15);
/// The part of its frames that a stretch may miss: single ones, for a shader compiled or a
/// file read, do not tell of the size of the picture.
const MISSED: f64 = 0.05;
/// The play in which a game is found to be badly late, and the part of its frames that it then
/// misses.
const MOMENT: Duration = Duration::from_secs(3);
const BADLY_MISSED: f64 = 0.4;
/// The part of the game's time from which the GPU, or the busiest thread of the processor, is
/// what is late. The host and the compositor draw with the GPU too.
const GPU_BUSY: f64 = 0.75;
const THREAD_BUSY: f64 = 0.9;
/// The part of the frames that the GPU draws no slower than its usual slow one: a game that
/// draws every other frame, or every third, is judged by those it draws.
const USUAL: f64 = 0.75;
/// Time without a frame, nor any that the GPU was drawing, after which the play before tells
/// nothing of the play after: a display that changes, a file that is long to read.
const HELD_BACK: Duration = Duration::from_secs(2);
/// The part of a frame that the next level may take, foreseen from the number of its pixels.
const ROOM: f64 = 0.6;
/// The part of the frames, the lightest ones, that must have that room.
const NEARLY_ALL: f64 = 0.95;
/// The part of a frame that the busiest thread, and the GPU, may take of a game for which
/// little power is tried.
const LIGHT: f64 = 0.5;
/// Frames shown late within a moment after which little power is not enough. A file that is
/// long to read makes one late.
const LATE_FRAMES: u32 = 5;
/// The stretches before little power is tried again. Each failure doubles them, up to a limit.
const WAIT: u32 = 8;
const LONGEST_WAIT: u32 = 128;

/// What play showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Stretch(Stretch),
    /// The game is far behind, because of the GPU.
    BadlyLate,
}

/// Whether little power is enough for the game. It is tried when play shows room for it, and
/// given up at the first sign that it is not.
#[derive(Debug)]
struct Ease {
    light: bool,
    /// The stretches left before it is tried.
    wait: u32,
    /// Those to wait for after the next failure.
    next_wait: u32,
}

impl Ease {
    fn new() -> Ease {
        Ease {
            light: false,
            wait: 0,
            next_wait: WAIT,
        }
    }

    /// A stretch was played, with room for less power or not.
    fn played(&mut self, has_room: bool) {
        if self.wait > 0 {
            self.wait -= 1;
        } else if has_room {
            self.light = true;
        }
    }

    fn failed(&mut self) {
        self.light = false;
        self.wait = self.next_wait;
        self.next_wait = (self.next_wait * 2).min(LONGEST_WAIT);
    }
}

/// Follows the frames of a game as they are played.
#[derive(Debug)]
pub struct Meter {
    /// How long the game shows a frame.
    period: Duration,
    /// How many times more pixels the next level has, if there is one.
    growth: Option<f64>,
    /// Play to leave out, and when it began.
    left_out: Duration,
    since: Option<Instant>,
    /// The console does work of its own, which can make the game late.
    console_busy: bool,
    /// When the game last ran frames, and how many of them the display shows in a second.
    latest: Option<Instant>,
    /// The time that the GPU told of since.
    drawn: Duration,
    rate: Option<f64>,
    stretch: Span,
    moment: Span,
    /// Frames shown late in the moment.
    late: u32,
    ease: Ease,
}

impl Meter {
    /// Follows a game that is drawn at the level `scale`, below `next`.
    pub fn new(period: Duration, scale: Scale, next: Option<Scale>) -> Meter {
        Meter {
            period,
            growth: next.map(|next| (f64::from(next) / f64::from(scale)).powi(2)),
            left_out: START,
            since: None,
            console_busy: false,
            latest: None,
            drawn: Duration::ZERO,
            rate: None,
            stretch: Span::default(),
            moment: Span::default(),
            late: 0,
            ease: Ease::new(),
        }
    }

    pub fn set_period(&mut self, period: Duration) {
        self.period = period;
        self.begin_again();
    }

    /// The game comes back from a pause.
    pub fn resumed(&mut self) {
        self.begin_again();
    }

    /// Whether little power is enough for the game, as far as play tells.
    pub fn is_light(&self) -> bool {
        self.ease.light
    }

    pub fn console_busy(&self) -> bool {
        self.console_busy
    }

    /// Whether the console does work of its own from now on: that play is left out.
    pub fn set_console_busy(&mut self, busy: bool) {
        if self.console_busy != busy {
            self.console_busy = busy;
            // The work of the console takes power too.
            self.ease.light = false;
            self.begin_again();
        }
    }

    /// The game is drawn at the level `scale` from now on, below `next`.
    pub fn changed(&mut self, scale: Scale, next: Scale) {
        self.growth = Some((f64::from(next) / f64::from(scale)).powi(2));
        self.begin_again();
    }

    fn begin_again(&mut self) {
        self.left_out = self.left_out.max(RETURN);
        self.since = None;
        self.latest = None;
        self.stretch = Span::default();
        self.moment = Span::default();
        self.late = 0;
    }

    /// The GPU took `time` for a frame.
    pub fn drew(&mut self, time: Duration) {
        if self.console_busy {
            return;
        }
        self.drawn += time;
        self.stretch.drawn.push(time);
        self.moment.drawn.push(time);
    }

    /// The game ran `played` frames at `now` to show the last of them. In time, it shows `rate`
    /// of them a second. Returns what that showed, once enough was played.
    pub fn frames(&mut self, played: u64, rate: f64, now: Instant) -> Option<Seen> {
        if self.console_busy {
            return None;
        }
        let drawn = std::mem::take(&mut self.drawn);
        let same_rate = self.rate.replace(rate) == Some(rate);
        if !self.left_out.is_zero() {
            if now - *self.since.get_or_insert(now) >= self.left_out {
                self.left_out = Duration::ZERO;
                self.measure_from(now);
            }
            return None;
        }
        let since_latest = now - self.latest.replace(now).unwrap_or(now);
        let held_back = since_latest.saturating_sub(drawn) >= HELD_BACK;
        if !same_rate || held_back {
            self.measure_from(now);
            return None;
        }
        if self.is_shown_late(played, rate, since_latest) {
            self.late += 1;
            if self.ease.light && self.late >= LATE_FRAMES {
                self.give_power_back();
                return None;
            }
        }
        let elapsed = self.stretch.frames(played, now);
        if self.moment.frames(played, now) >= MOMENT {
            let moment = std::mem::replace(&mut self.moment, Span::without_threads(now));
            self.late = 0;
            if moment.missed(rate, now) >= BADLY_MISSED && moment.is_beyond_the_gpu(self.period) {
                return Some(Seen::BadlyLate);
            }
        }
        if elapsed < STRETCH {
            return None;
        }
        let stretch = std::mem::replace(&mut self.stretch, Span::since(now));
        let has_room = stretch.has_room_for_less(self.period, rate, now);
        let judged = self.judge(stretch, rate, now);
        if self.ease.light {
            if matches!(judged, Stretch::Late | Stretch::GpuLate) {
                self.give_power_back();
                return None;
            }
            return Some(Seen::Stretch(judged));
        }
        self.ease.played(has_room);
        if self.ease.light {
            self.moment = Span::without_threads(now);
            self.late = 0;
        }
        Some(Seen::Stretch(judged))
    }

    /// Little power is not enough. What was late for want of it tells nothing of the game.
    fn give_power_back(&mut self) {
        self.ease.failed();
        self.begin_again();
    }

    fn measure_from(&mut self, now: Instant) {
        self.latest = Some(now);
        self.stretch = Span::since(now);
        self.moment = Span::without_threads(now);
        self.late = 0;
    }

    /// Whether the last of `played` frames, run `since_latest` after the host last looked, comes
    /// late: it skips one that the display could have shown, or the host was held back.
    fn is_shown_late(&self, played: u64, rate: f64, since_latest: Duration) -> bool {
        let for_each_shown = 1.0 / (self.period.as_secs_f64() * rate);
        let (in_time, gap) = if for_each_shown <= 1.0 + LOCK_TOLERANCE {
            // A faster display shows a frame for one refresh more or less than another.
            (1, 2.0 + LOCK_TOLERANCE)
        } else {
            // A slower one shows a frame at each refresh, after one game frame more or less.
            ((for_each_shown + LOCK_TOLERANCE) as u64 + 1, 1.5)
        };
        played > in_time || since_latest.as_secs_f64() * rate > gap
    }

    fn judge(&self, stretch: Span, rate: f64, now: Instant) -> Stretch {
        if stretch.missed(rate, now) > MISSED {
            return if stretch.is_gpu_late(self.period, now) {
                Stretch::GpuLate
            } else {
                Stretch::Late
            };
        }
        let foreseen = self
            .growth
            .zip(stretch.frame_slower_than(NEARLY_ALL))
            .map(|(growth, heavy)| heavy.as_secs_f64() * growth);
        if foreseen.is_some_and(|time| time <= self.period.as_secs_f64() * ROOM) {
            Stretch::Spare
        } else {
            Stretch::Steady
        }
    }
}

/// A span of play.
#[derive(Debug, Default)]
struct Span {
    since: Option<Instant>,
    /// Its frames: those emulated, and those shown.
    played: u64,
    shown: u64,
    /// The time the GPU took for each frame that it told of.
    drawn: Vec<Duration>,
    threads: Option<Threads>,
}

impl Span {
    fn since(now: Instant) -> Span {
        Span {
            threads: Threads::read(now),
            ..Span::without_threads(now)
        }
    }

    fn without_threads(now: Instant) -> Span {
        Span {
            since: Some(now),
            ..Span::default()
        }
    }

    /// Adds `played` frames run at `now` to show the last of them. Returns how long the span
    /// has lasted.
    fn frames(&mut self, played: u64, now: Instant) -> Duration {
        self.played += played;
        self.shown += u64::from(played > 0);
        self.lasted(now)
    }

    fn lasted(&self, now: Instant) -> Duration {
        self.since.map_or(Duration::ZERO, |since| now - since)
    }

    /// The part of its frames that were not shown, of a game that shows `rate` a second.
    fn missed(&self, rate: f64, now: Instant) -> f64 {
        1.0 - self.shown as f64 / (self.lasted(now).as_secs_f64() * rate)
    }

    /// Whether a game that shows each frame for `period`, and `rate` of them a second, would
    /// have kept up with much less power.
    fn has_room_for_less(&self, period: Duration, rate: f64, now: Instant) -> bool {
        let busiest = self
            .threads
            .as_ref()
            .and_then(|threads| threads.busiest_until(&Threads::read(now)?));
        self.missed(rate, now) <= MISSED
            && busiest.is_some_and(|busiest| busiest <= LIGHT)
            && self
                .frame_slower_than(NEARLY_ALL)
                .is_none_or(|heavy| heavy <= period.mul_f64(LIGHT))
    }

    /// Whether the GPU told of most frames. One whose clock counts nothing for most of them
    /// tells of none; a game may leave the GPU nothing to do every other frame.
    fn is_timed(&self) -> bool {
        let counted = self.drawn.iter().filter(|time| !time.is_zero()).count();
        self.drawn.len() as u64 * 2 >= self.played && counted as u64 * 4 >= self.played.max(1)
    }

    /// What the GPU takes for a frame on average, if it can tell.
    fn mean_frame(&self) -> Option<Duration> {
        let total: Duration = self.drawn.iter().sum();
        self.is_timed()
            .then(|| total.div_f64(self.drawn.len() as f64))
    }

    /// Whether the GPU takes longer for the frames than a game has that shows each for
    /// `period`, whatever else is late.
    fn is_beyond_the_gpu(&self, period: Duration) -> bool {
        self.mean_frame().is_some_and(|mean| mean >= period)
    }

    /// Whether the GPU is what made the span late, for a game that shows each frame for
    /// `period`. One that tells no time is when no thread is busy.
    fn is_gpu_late(&self, period: Duration, now: Instant) -> bool {
        if let Some(usual) = self.frame_slower_than(USUAL).max(self.mean_frame()) {
            return usual >= period.mul_f64(GPU_BUSY);
        }
        self.threads
            .as_ref()
            .and_then(|threads| threads.busiest_until(&Threads::read(now)?))
            .is_some_and(|busiest| busiest < THREAD_BUSY)
    }

    /// What the GPU takes for the frame slower than this part of them, if it can tell.
    fn frame_slower_than(&self, part: f64) -> Option<Duration> {
        if !self.is_timed() {
            return None;
        }
        let mut drawn = self.drawn.clone();
        drawn.sort_unstable();
        let index = (drawn.len() as f64 * part) as usize;
        drawn.get(index).or(drawn.last()).copied()
    }
}

/// The time that the processor gave each thread of the process, at an instant.
#[derive(Debug)]
struct Threads {
    at: Instant,
    ran: HashMap<String, Duration>,
}

impl Threads {
    fn read(at: Instant) -> Option<Threads> {
        let ran = fs::read_dir("/proc/self/task")
            .ok()?
            .filter_map(|thread| {
                let thread = thread.ok()?;
                // A thread that ended is left out. The first number is the time it ran.
                let times = fs::read_to_string(thread.path().join("schedstat")).ok()?;
                let nanoseconds = times.split_ascii_whitespace().next()?.parse().ok()?;
                let id = thread.file_name().into_string().ok()?;
                Some((id, Duration::from_nanos(nanoseconds)))
            })
            .collect::<HashMap<_, _>>();
        (!ran.is_empty()).then_some(Threads { at, ran })
    }

    /// The part of the time until `later` that the thread that ran the most ran.
    fn busiest_until(&self, later: &Threads) -> Option<f64> {
        let elapsed = later.at.duration_since(self.at).as_secs_f64();
        later
            .ran
            .iter()
            .map(|(id, ran)| ran.saturating_sub(self.ran.get(id).copied().unwrap_or_default()))
            .max()
            .map(|ran| ran.as_secs_f64() / elapsed)
            .filter(|part| part.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERIOD: Duration = Duration::from_micros(16_667);
    /// What the GPU of these games takes in milliseconds, or `None` for one that cannot tell.
    type Gpu = Option<f64>;

    fn stretch(seen: Option<Seen>) -> Option<Stretch> {
        match seen {
            Some(Seen::Stretch(stretch)) => Some(stretch),
            Some(Seen::BadlyLate) | None => None,
        }
    }

    /// Plays `seconds` of a game at level 2 of 3, which misses `missed` of the 60 frames of each
    /// second, and returns the stretches.
    fn play(seconds: u32, missed: u64, gpu: impl Fn(u32) -> Gpu) -> Vec<Stretch> {
        let mut meter = Meter::new(PERIOD, 2, Some(3));
        let start = Instant::now();
        (0..seconds * 60)
            .filter_map(|frame| {
                if let Some(time) = gpu(frame) {
                    meter.drew(Duration::from_secs_f64(time / 1000.0));
                }
                let played = u64::from(u64::from(frame % 60) >= missed);
                stretch(meter.frames(played, 60.0, start + PERIOD * frame))
            })
            .collect()
    }

    #[test]
    fn the_start_is_left_out_and_the_rest_judged_in_stretches() {
        assert_eq!(play(24, 0, |_| Some(1.0)), []);
        assert_eq!(play(56, 0, |_| Some(1.0)), [Stretch::Spare; 3]);
    }

    /// From two to three times the console's size takes 2.25 times the pixels, so 4.4 ms
    /// become 60 % of a frame.
    #[test]
    fn there_is_time_to_spare_when_the_next_level_would_fit() {
        assert_eq!(play(26, 0, |_| Some(4.4)), [Stretch::Spare]);
        assert_eq!(play(26, 0, |_| Some(4.5)), [Stretch::Steady]);
        // A game that draws every other frame is judged by those it draws.
        let halved = |frame| Some(if frame % 2 == 0 { 0.1 } else { 5.0 });
        assert_eq!(play(26, 0, halved), [Stretch::Steady]);
        assert_eq!(play(26, 0, |_| None), [Stretch::Steady]);
        let mut last = Meter::new(PERIOD, 3, None);
        let start = Instant::now();
        let stretches: Vec<Stretch> = (0..26 * 60)
            .filter_map(|frame| {
                last.drew(Duration::from_millis(1));
                stretch(last.frames(1, 60.0, start + PERIOD * frame))
            })
            .collect();
        assert_eq!(stretches, [Stretch::Steady]);
    }

    #[test]
    fn play_while_the_console_works_is_left_out() {
        let mut meter = Meter::new(PERIOD, 1, None);
        let start = Instant::now();
        let mut play = |seconds: std::ops::Range<u32>, busy| -> Vec<Stretch> {
            meter.set_console_busy(busy);
            (seconds.start * 60..seconds.end * 60)
                .filter_map(|frame| {
                    let played = u64::from(!busy || frame % 2 == 0);
                    stretch(meter.frames(played, 60.0, start + PERIOD * frame))
                })
                .collect()
        };
        assert_eq!(play(0..20, false), []);
        assert_eq!(play(20..80, true), []);
        assert_eq!(play(80..98, false), [Stretch::Steady]);
    }

    /// A game at 60 frames a second, and the instant that its play has come to.
    struct Played {
        meter: Meter,
        now: Instant,
    }

    impl Played {
        fn new() -> Played {
            Played {
                meter: Meter::new(PERIOD, 1, None),
                now: Instant::now(),
            }
        }

        /// Plays `seconds` more, of which one frame in `every` skips the one before it.
        fn play(&mut self, seconds: u32, every: Option<u32>) -> Vec<Stretch> {
            (0..seconds * 60)
                .filter_map(|frame| {
                    self.now += PERIOD;
                    let (skipped, skips) = every.map_or((false, false), |every| {
                        (frame % every == 0, frame % every == 1)
                    });
                    if skipped {
                        return None;
                    }
                    stretch(self.meter.frames(1 + u64::from(skips), 60.0, self.now))
                })
                .collect()
        }
    }

    #[test]
    fn little_power_is_tried_once_play_shows_room_for_it() {
        let mut game = Played::new();
        game.play(24, None);
        assert!(!game.meter.is_light());
        game.play(2, None);
        assert!(game.meter.is_light());

        let mut heavy = Meter::new(PERIOD, 1, None);
        let start = Instant::now();
        for frame in 0..60 * 60 {
            heavy.drew(PERIOD.mul_f64(0.6));
            heavy.frames(1, 60.0, start + PERIOD * frame);
        }
        assert!(!heavy.is_light());
    }

    #[test]
    fn little_power_that_makes_a_game_late_is_given_up_at_once_and_tried_again_later() {
        let mut game = Played::new();
        game.play(26, None);
        // What was late is not held against the game.
        assert_eq!(game.play(1, Some(6)), []);
        assert!(!game.meter.is_light());
        assert_eq!(game.play(125, None), [Stretch::Steady; 8]);
        assert!(!game.meter.is_light());
        game.play(15, None);
        assert!(game.meter.is_light());
        game.play(1, Some(6));
        game.play(245, None);
        assert!(!game.meter.is_light());
        game.play(15, None);
        assert!(game.meter.is_light());
    }

    #[test]
    fn a_long_read_does_not_end_little_power() {
        let mut game = Played::new();
        game.play(26, None);
        game.now += Duration::from_millis(500);
        game.play(10, None);
        game.now += Duration::from_secs(5);
        game.play(10, None);
        assert!(game.meter.is_light());
    }

    #[test]
    fn what_was_late_before_little_power_does_not_end_it() {
        let mut game = Played::new();
        game.play(24, None);
        // Four late frames, in the last of the moments before it is tried.
        game.play(1, Some(15));
        game.play(1, None);
        assert!(game.meter.is_light());
        game.play(1, Some(60));
        assert!(game.meter.is_light());
    }

    #[test]
    fn a_slow_display_that_misses_refreshes_ends_little_power() {
        for hz in [24, 25, 30] {
            let mut meter = Meter::new(Duration::from_secs_f64(1.0 / 59.83), 1, None);
            let start = Instant::now();
            let mut play = |refreshes: std::ops::Range<u32>, skipped: Option<u32>| {
                for refresh in refreshes {
                    if skipped.is_none_or(|every| refresh % every != 0) {
                        let now = start + Duration::from_secs(1) / hz * refresh;
                        meter.frames(2, f64::from(hz), now);
                    }
                }
                meter.is_light()
            };
            assert!(play(0..hz * 30, None), "{hz} Hz");
            assert!(!play(hz * 30..hz * 35, Some(10)), "{hz} Hz");
        }
    }

    #[test]
    fn a_console_that_works_gets_its_power_back() {
        let mut game = Played::new();
        game.play(26, None);
        game.meter.set_console_busy(true);
        assert!(!game.meter.is_light());
    }

    /// A game of 60 frames a second on a display of 50 Hz runs two for some refreshes, and one
    /// of 50 on a display of 60 Hz none.
    #[test]
    fn a_display_of_another_rate_makes_no_frame_late() {
        for (fps, hz) in [
            (60.0, 50),
            (50.0, 60),
            (59.83, 30),
            (60.1, 30),
            (59.83, 24),
            (119.7, 60),
            (30.0, 60),
        ] {
            let mut meter = Meter::new(Duration::from_secs_f64(1.0 / fps), 1, None);
            let start = Instant::now();
            let mut emulated = 0;
            let mut was_light = false;
            for refresh in 0..hz * 120 {
                // Each refresh is told of up to 0.4 ms late.
                let late = f64::from(refresh * 7 % 5) * 1e-4;
                let elapsed = f64::from(refresh) / f64::from(hz) + late;
                let due = (elapsed * fps) as u64;
                let now = start + Duration::from_secs_f64(elapsed);
                meter.frames(due - emulated, fps.min(f64::from(hz)), now);
                emulated = due;
                assert!(meter.is_light() || !was_light, "{fps} on {hz} Hz");
                was_light = meter.is_light();
            }
            assert!(was_light, "{fps} on {hz} Hz");
        }
    }

    #[test]
    fn late_frames_are_the_gpu_s_only_when_it_is_busy() {
        assert_eq!(play(26, 20, |_| Some(15.0)), [Stretch::GpuLate]);
        assert_eq!(play(26, 20, |_| Some(5.0)), [Stretch::Late]);
        // Two frames of sixty are shaders compiled and files read.
        assert_eq!(play(26, 2, |_| Some(15.0)), [Stretch::Steady]);
        assert_eq!(play(26, 4, |_| Some(15.0)), [Stretch::GpuLate]);
    }

    #[test]
    fn a_game_that_draws_every_other_frame_is_late_by_those_it_draws() {
        let halved = |frame| Some(if frame % 2 == 0 { 0.1 } else { 24.0 });
        assert_eq!(play(26, 20, halved), [Stretch::GpuLate]);
    }

    #[test]
    fn a_gpu_that_cannot_tell_is_late_when_no_thread_is_busy() {
        let thread = |id: &str, ran| (id.to_owned(), Duration::from_millis(ran));
        let at = Instant::now();
        let before = Threads {
            at,
            ran: HashMap::from([thread("1", 500), thread("2", 9_000)]),
        };
        let after = Threads {
            at: at + Duration::from_secs(1),
            ran: HashMap::from([thread("1", 1_450), thread("2", 9_100), thread("3", 200)]),
        };
        assert_eq!(before.busiest_until(&after), Some(0.95));
        // The play below is over before a thread of this process could run for its time.
        assert_eq!(play(26, 20, |_| None), [Stretch::GpuLate]);
        // One whose clock counts nothing is no faster.
        assert_eq!(play(26, 20, |_| Some(0.0)), [Stretch::GpuLate]);
        assert_eq!(play(26, 0, |_| Some(0.0)), [Stretch::Steady]);
    }

    #[test]
    fn a_pause_starts_the_stretch_again() {
        let mut meter = Meter::new(PERIOD, 1, Some(2));
        let start = Instant::now();
        let mut stretches = 0;
        for second in 0..120 {
            if second % 14 == 0 {
                meter.resumed();
            }
            let now = start + Duration::from_secs(second);
            stretches += stretch(meter.frames(1, 60.0, now)).iter().count();
        }
        assert_eq!(stretches, 0);
    }

    /// A game so slow that most of its frames are given up is judged as soon as another.
    #[test]
    fn a_stretch_lasts_as_long_for_the_slowest_game() {
        for frame in [Duration::from_millis(250), Duration::from_millis(1300)] {
            let mut meter = Meter::new(PERIOD, 2, Some(3));
            let start = Instant::now();
            let frames = Duration::from_secs(29).div_duration_f64(frame) as u32;
            let stretches: Vec<Stretch> = (0..frames)
                .filter_map(|count| {
                    meter.drew(frame);
                    stretch(meter.frames(1, 60.0, start + frame * count))
                })
                .collect();
            assert_eq!(stretches, [Stretch::GpuLate], "{frame:?}");
        }
    }

    /// Plays twenty seconds of a game that shows `rate` frames a second, for which the GPU takes
    /// `gpu` milliseconds, and tells whether it was found badly late.
    fn is_badly_late(rate: f64, gpu: f64) -> bool {
        let mut meter = Meter::new(PERIOD, 2, Some(3));
        let start = Instant::now();
        (0..(20.0 * rate) as u32).any(|frame| {
            meter.drew(Duration::from_secs_f64(gpu / 1000.0));
            let now = start + Duration::from_secs_f64(f64::from(frame) / rate);
            meter.frames(1, 60.0, now) == Some(Seen::BadlyLate)
        })
    }

    #[test]
    fn a_game_far_behind_for_the_gpu_is_found_at_once() {
        assert!(is_badly_late(0.4, 2500.0));
        assert!(is_badly_late(4.0, 250.0));
        assert!(is_badly_late(30.0, 30.0));
        assert!(!is_badly_late(45.0, 22.0));
        assert!(!is_badly_late(30.0, 5.0));
        assert!(!is_badly_late(60.0, 15.0));
        // Something else holds it at half its speed: the GPU would draw it all.
        assert!(!is_badly_late(30.0, 13.0));
        // Its clock counts nothing.
        assert!(!is_badly_late(4.0, 0.0));
    }

    #[test]
    fn a_game_is_not_found_badly_late_as_it_starts_or_comes_back() {
        let mut meter = Meter::new(PERIOD, 2, Some(3));
        let start = Instant::now();
        let mut found = Vec::new();
        for tenth in 0..200 {
            if tenth == 120 {
                meter.resumed();
            }
            meter.drew(Duration::from_millis(100));
            let now = start + Duration::from_millis(100) * tenth;
            if meter.frames(1, 60.0, now) == Some(Seen::BadlyLate) {
                found.push(tenth);
            }
        }
        // Three seconds after the two that follow the return.
        assert_eq!(found, [170]);
    }

    #[test]
    fn a_stretch_begins_again_after_the_game_was_held_back() {
        let mut meter = Meter::new(PERIOD, 1, Some(2));
        let start = Instant::now();
        let mut held = Duration::ZERO;
        let stretches = (0..60 * 60)
            .filter(|frame| {
                if frame % (12 * 60) == 0 {
                    held += Duration::from_millis(2500);
                }
                meter
                    .frames(1, 60.0, start + held + PERIOD * *frame)
                    .is_some()
            })
            .count();
        assert_eq!(stretches, 0);
    }
}
