//! What to do when a link to the computer opens, fails or breaks.

use std::time::{Duration, Instant};

use crate::exit::Exit;
use crate::source::{End, Opening, Reason};

/// Time a link has to come back, after which the player is home.
const PATIENCE: Duration = Duration::from_secs(10);
/// Time a game has to show its first picture. Sunshine takes thirty seconds at most to start
/// one, and a unit that is not ready is stopped after a minute.
const START_PATIENCE: Duration = Duration::from_secs(50);
/// Time between two attempts.
const RETRY: Duration = Duration::from_millis(500);

/// What a link is opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    Start,
    /// The player is back from home.
    Return,
    /// The one before broke.
    Repair,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// There is nothing to do until something else happens.
    Wait,
    Open(Opening),
    Exit(Exit),
}

pub struct Connection {
    purpose: Purpose,
    /// Until the game is shown for the first time: when that has to be.
    starting: Option<Instant>,
    /// How the link is asked for.
    opening: Opening,
    /// The link shows the game.
    shown: bool,
    retry: Option<Instant>,
    deadline: Option<Instant>,
    /// How the engine ends at the deadline.
    give_up: Exit,
}

impl Connection {
    /// For the first link, opened `now` with [`Opening::Start`].
    pub fn start(now: Instant) -> Self {
        Self {
            purpose: Purpose::Start,
            starting: Some(now + START_PATIENCE),
            opening: Opening::Start,
            shown: false,
            retry: None,
            deadline: Some(now + START_PATIENCE),
            give_up: Exit::NotShown,
        }
    }

    /// The game is left: nothing is tried until [`Self::resume`].
    pub fn pause(&mut self) {
        self.shown = false;
        self.retry = None;
        self.deadline = None;
    }

    pub fn resume(&mut self, now: Instant) -> Step {
        self.reopen(Purpose::Return, Exit::Unreachable, now);
        if let Some(deadline) = self.starting {
            // It was left before the computer had started it for sure.
            self.opening = Opening::Start;
            self.deadline = Some(deadline);
            self.give_up = Exit::NotShown;
        }
        Step::Open(self.opening)
    }

    /// The link has to be opened again for a picture that the console decodes. The game is open.
    pub fn replace(&mut self, now: Instant) -> Step {
        if self.shown {
            return self.reopen(Purpose::Repair, Exit::Lost, now);
        }
        // It is still opened for what the one before was, by the same deadline.
        self.retry = None;
        self.opening = Opening::Return;
        Step::Open(self.opening)
    }

    fn reopen(&mut self, purpose: Purpose, give_up: Exit, now: Instant) -> Step {
        self.purpose = purpose;
        self.shown = false;
        self.retry = None;
        self.deadline = Some(now + PATIENCE);
        self.give_up = give_up;
        self.opening = Opening::Return;
        Step::Open(self.opening)
    }

    /// The link shows a picture. Returns whether it is the first since one broke.
    pub fn shown(&mut self) -> bool {
        self.deadline = None;
        self.starting = None;
        !std::mem::replace(&mut self.shown, true) && self.purpose == Purpose::Repair
    }

    /// The link did not open.
    pub fn failed(&mut self, reason: Reason, now: Instant) -> Step {
        match (reason, self.purpose) {
            (Reason::NotPaired, _) => Step::Exit(Exit::NotPaired),
            (Reason::OtherGame, _) => Step::Exit(Exit::OtherGame),
            (Reason::Unreachable, Purpose::Start) => Step::Exit(Exit::Unreachable),
            (Reason::NotShown | Reason::NothingOpen, Purpose::Start) => Step::Exit(Exit::NotShown),
            (Reason::NothingOpen, Purpose::Return) => Step::Exit(Exit::ClosedMeanwhile),
            // It ended while the link was broken.
            (Reason::NothingOpen, Purpose::Repair) => Step::Exit(Exit::Ended),
            (Reason::Unreachable, Purpose::Return) => self.try_again(Exit::Unreachable, now),
            // Asking again would run what the computer runs before the game once more.
            (Reason::NotShown, Purpose::Return) if self.starting.is_some() => {
                Step::Exit(Exit::NotShown)
            }
            (Reason::NotShown, Purpose::Return) => self.try_again(Exit::NotShown, now),
            (Reason::Unreachable | Reason::NotShown, Purpose::Repair) => {
                self.try_again(Exit::Lost, now)
            }
        }
    }

    fn try_again(&mut self, give_up: Exit, now: Instant) -> Step {
        self.give_up = give_up;
        self.retry = Some(now + RETRY);
        Step::Wait
    }

    /// The link ended by itself.
    pub fn ended(&mut self, end: End, now: Instant) -> Step {
        match (end, self.purpose) {
            _ if self.starting.is_some() => Step::Exit(Exit::NotShown),
            (End::Closed, _) => Step::Exit(Exit::Ended),
            _ if self.shown => self.reopen(Purpose::Repair, Exit::Lost, now),
            _ => self.failed(Reason::NotShown, now),
        }
    }

    /// When [`Self::woken`] has something to do.
    pub fn wake(&self) -> Option<Instant> {
        self.retry.into_iter().chain(self.deadline).min()
    }

    pub fn woken(&mut self, now: Instant) -> Step {
        if self.deadline.is_some_and(|deadline| deadline <= now) {
            return Step::Exit(self.give_up);
        }
        match self.retry {
            Some(retry) if retry <= now => {
                self.retry = None;
                Step::Open(self.opening)
            }
            _ => Step::Wait,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AGAIN: Step = Step::Open(Opening::Return);

    fn playing(now: Instant) -> Connection {
        let mut connection = Connection::start(now);
        connection.shown();
        connection
    }

    #[test]
    fn a_start_that_fails_says_why_at_once() {
        let now = Instant::now();
        for (reason, exit) in [
            (Reason::Unreachable, Exit::Unreachable),
            (Reason::NotPaired, Exit::NotPaired),
            (Reason::NotShown, Exit::NotShown),
            (Reason::OtherGame, Exit::OtherGame),
        ] {
            let step = Connection::start(now).failed(reason, now);
            assert_eq!(step, Step::Exit(exit), "{reason:?}");
        }
    }

    #[test]
    fn a_game_that_never_shows_did_not_start() {
        let now = Instant::now();
        for end in [End::Closed, End::NoPicture, End::Broken(-100)] {
            let step = Connection::start(now).ended(end, now);
            assert_eq!(step, Step::Exit(Exit::NotShown), "{end:?}");
        }
        let mut connection = Connection::start(now);
        assert_eq!(connection.wake(), Some(now + START_PATIENCE));
        let step = connection.woken(now + START_PATIENCE);
        assert_eq!(step, Step::Exit(Exit::NotShown));
    }

    #[test]
    fn a_game_that_ends_ends_the_engine() {
        let now = Instant::now();
        let step = playing(now).ended(End::Closed, now);
        assert_eq!(step, Step::Exit(Exit::Ended));
    }

    #[test]
    fn a_link_that_breaks_is_opened_again_for_ten_seconds() {
        let start = Instant::now();
        let mut connection = playing(start);
        assert_eq!(connection.wake(), None);
        assert_eq!(connection.ended(End::Broken(-1), start), AGAIN);
        let mut now = start;
        let mut attempts = 0;
        loop {
            assert_eq!(connection.failed(Reason::Unreachable, now), Step::Wait);
            now = connection.wake().unwrap_or(now);
            match connection.woken(now) {
                Step::Open(Opening::Return) => attempts += 1,
                step => {
                    assert_eq!(step, Step::Exit(Exit::Lost));
                    break;
                }
            }
        }
        assert_eq!(now, start + PATIENCE);
        assert_eq!(attempts, 19);
    }

    #[test]
    fn a_link_that_is_back_has_all_the_time_again() {
        let start = Instant::now();
        let mut connection = playing(start);
        connection.ended(End::Broken(-1), start);
        connection.shown();
        assert_eq!(connection.wake(), None);
        let later = start + PATIENCE * 2;
        assert_eq!(connection.ended(End::Broken(-1), later), AGAIN);
        assert_eq!(connection.wake(), Some(later + PATIENCE));
    }

    #[test]
    fn a_link_that_opens_without_a_picture_is_not_back() {
        let start = Instant::now();
        let mut connection = playing(start);
        connection.ended(End::Broken(-1), start);
        assert_eq!(connection.ended(End::Broken(-1), start), Step::Wait);
        assert_eq!(connection.wake(), Some(start + RETRY));
        let step = connection.woken(start + PATIENCE);
        assert_eq!(step, Step::Exit(Exit::Lost));
    }

    #[test]
    fn a_link_that_is_replaced_keeps_what_it_is_for() {
        let start = Instant::now();
        let mut connection = Connection::start(start);
        assert_eq!(connection.replace(start), AGAIN);
        assert_eq!(connection.wake(), Some(start + START_PATIENCE));
        assert!(!connection.shown(), "nothing broke");

        assert_eq!(connection.replace(start), AGAIN);
        assert_eq!(connection.wake(), Some(start + PATIENCE));
        assert_eq!(connection.failed(Reason::Unreachable, start), Step::Wait);
        let step = connection.woken(start + PATIENCE);
        assert_eq!(step, Step::Exit(Exit::Lost));
    }

    #[test]
    fn a_game_that_was_left_before_it_showed_is_started_again() {
        let start = Instant::now();
        let mut connection = Connection::start(start);
        connection.pause();
        let back = start + PATIENCE;
        assert_eq!(connection.resume(back), Step::Open(Opening::Start));
        // The computer may still be busy with the first request.
        assert_eq!(connection.failed(Reason::Unreachable, back), Step::Wait);
        let step = connection.woken(back + RETRY);
        assert_eq!(step, Step::Open(Opening::Start));
        // The unit has no more time than it had.
        assert_eq!(connection.wake(), Some(start + START_PATIENCE));
        let step = connection.failed(Reason::NotShown, back);
        assert_eq!(step, Step::Exit(Exit::NotShown));
    }

    #[test]
    fn a_game_that_ended_while_the_link_was_broken_has_ended() {
        let now = Instant::now();
        let mut connection = playing(now);
        connection.ended(End::Broken(-1), now);
        let step = connection.failed(Reason::NothingOpen, now);
        assert_eq!(step, Step::Exit(Exit::Ended));
    }

    #[test]
    fn a_return_finds_the_game_or_says_what_became_of_it() {
        let now = Instant::now();
        for (reason, exit) in [
            (Reason::NothingOpen, Exit::ClosedMeanwhile),
            (Reason::OtherGame, Exit::OtherGame),
        ] {
            let mut connection = playing(now);
            connection.pause();
            assert_eq!(connection.wake(), None);
            assert_eq!(connection.resume(now), AGAIN);
            assert_eq!(connection.failed(reason, now), Step::Exit(exit));
        }
        for (reason, exit) in [
            (Reason::Unreachable, Exit::Unreachable),
            (Reason::NotShown, Exit::NotShown),
        ] {
            let mut connection = playing(now);
            connection.pause();
            connection.resume(now);
            assert_eq!(connection.failed(reason, now), Step::Wait);
            let step = connection.woken(now + PATIENCE);
            assert_eq!(step, Step::Exit(exit));
        }
    }
}
