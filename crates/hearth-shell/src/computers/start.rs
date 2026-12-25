//! What comes before the engine of a game of a computer: the computer is awake, offers the game,
//! and has no other open.

use std::time::Instant;

use hearth_games::{ComputerExit, GameId};
use hearth_library::ComputerEntry;

use super::{ComputerFailure, ComputerId, Computers, Failure, StartFailure, StartStep};

impl Failure {
    /// Why a start fails. The computer was woken if it could be: when another answers in its
    /// place even so, it is no longer the one that was paired.
    fn of_start(self) -> StartFailure {
        StartFailure::Computer(match self {
            Self::Unreachable => ComputerFailure::Unreachable,
            Self::NotPaired | Self::OtherComputer => ComputerFailure::NotPaired,
            Self::WrongDigits | Self::Expired | Self::Other => ComputerFailure::Other,
        })
    }
}

impl StartFailure {
    /// Why the engine ended before its game showed. None when another game is open, which only
    /// the player can close.
    pub(crate) fn of_engine(exit: ComputerExit) -> Option<Self> {
        Some(match exit {
            ComputerExit::Unreachable | ComputerExit::ConnectionLost => {
                Self::Computer(ComputerFailure::Unreachable)
            }
            ComputerExit::NotPaired => Self::Computer(ComputerFailure::NotPaired),
            ComputerExit::CannotShow | ComputerExit::ClosedThere => Self::CannotShow,
            ComputerExit::OtherOpen => return None,
        })
    }
}

impl Computers {
    /// Makes the computer of `game` ready for its engine, and reports each step but the
    /// failure. `accepted` completes when the player accepts that the other game closes.
    pub(crate) async fn make_ready(
        &self,
        game: GameId,
        report: impl Fn(StartStep),
        accepted: impl AsyncFn(),
    ) -> Result<(), StartFailure> {
        report(StartStep::Asking);
        let ComputerEntry {
            computer, number, ..
        } = self.entry(game).await?;
        let mut open = self.answering(computer, &report).await?;
        if open == Some(number) {
            return Ok(());
        }
        let offers = self.offers(computer).await.map_err(Failure::of_start)?;
        // It may have followed what the computer offers now.
        let number = self.entry(game).await?.number;
        if !offers.iter().any(|offer| offer.number == number) {
            return Err(StartFailure::NotOffered);
        }
        while let Some(other) = open.filter(|&open| open != number) {
            let title = offers
                .iter()
                .find(|offer| offer.number == other)
                .map(|offer| offer.title.clone());
            report(StartStep::OtherOpen { title });
            accepted().await;
            report(StartStep::Asking);
            let directory = self.library.computer_dir(&computer);
            let closed = self.program.close(&directory, other).await;
            closed.map_err(Failure::of_start)?;
            // The player may have answered long after: one more can be open by now.
            let answer = self.open_game(computer, false).await;
            open = answer.map_err(Failure::of_start)?;
        }
        Ok(())
    }

    /// The game open on a computer, which is woken when it does not answer.
    async fn answering(
        &self,
        computer: ComputerId,
        report: &impl Fn(StartStep),
    ) -> Result<Option<u32>, StartFailure> {
        let failure = match self.open_game(computer, false).await {
            Ok(open) => return Ok(open),
            Err(failure) => failure,
        };
        let known = self
            .in_library(move |library| library.computer(&computer))
            .await
            .map_err(Failure::of_start)?;
        let can_be_woken = known.is_some_and(|known| known.can_be_woken);
        // Another that answers may have taken the address of this one, asleep.
        if !can_be_woken || !matches!(failure, Failure::Unreachable | Failure::OtherComputer) {
            return Err(failure.of_start());
        }
        report(StartStep::Waking {
            computer,
            since: Instant::now(),
        });
        self.open_game(computer, true)
            .await
            .map_err(Failure::of_start)
    }

    async fn entry(&self, game: GameId) -> Result<ComputerEntry, StartFailure> {
        self.in_library(move |library| {
            library
                .computer_game(&game)?
                .ok_or(hearth_library::Error::NotInLibrary)
        })
        .await
        .map_err(Failure::of_start)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use async_io::{Timer, block_on};
    use futures_util::future::{self, Either};

    use super::super::test_computer::{ADDRESS, TestResult, World};
    use super::*;

    /// A start, for which the player accepts everything.
    fn start(world: &World, game: GameId) -> (Vec<StartStep>, Result<(), StartFailure>) {
        let steps = RefCell::new(Vec::new());
        let report = |step| steps.borrow_mut().push(step);
        let ready = block_on(world.computers.make_ready(game, report, async || {}));
        (steps.into_inner(), ready)
    }

    fn other_open(title: Option<&str>) -> StartStep {
        StartStep::OtherOpen {
            title: title.map(str::to_owned),
        }
    }

    const UNREACHABLE: StartFailure = StartFailure::Computer(ComputerFailure::Unreachable);
    const NOT_PAIRED: StartFailure = StartFailure::Computer(ComputerFailure::NotPaired);

    #[test]
    fn a_computer_with_nothing_open_is_ready() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        assert_eq!(start(&world, game), (vec![StartStep::Asking], Ok(())));
        assert_eq!(world.asked()?, ["status", "games"]);
        Ok(())
    }

    #[test]
    fn a_game_already_open_there_is_gone_back_to() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("open", "2")?;
        assert_eq!(start(&world, game), (vec![StartStep::Asking], Ok(())));
        assert_eq!(world.asked()?, ["status"]);
        Ok(())
    }

    #[test]
    fn a_computer_asleep_is_woken() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?.id;
        let game = world.add(computer, 2, "Racer")?;
        world.tell("asleep", "")?;
        world.tell("can-wake", "")?;
        let (steps, ready) = start(&world, game);
        assert_eq!(ready, Ok(()));
        assert!(matches!(
            *steps,
            [StartStep::Asking, StartStep::Waking { computer: woken, .. }] if woken == computer
        ));
        Ok(())
    }

    #[test]
    fn a_computer_that_does_not_wake_is_unreachable() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("asleep", "")?;
        assert_eq!(start(&world, game).1, Err(UNREACHABLE));
        assert_eq!(world.asked()?, ["status", "wake"]);
        Ok(())
    }

    #[test]
    fn a_computer_without_a_hardware_address_is_not_woken() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(false)?.id, 2, "Racer")?;
        world.tell("asleep", "")?;
        assert_eq!(
            start(&world, game),
            (vec![StartStep::Asking], Err(UNREACHABLE))
        );
        assert_eq!(world.asked()?, ["status"]);
        Ok(())
    }

    #[test]
    fn a_computer_that_forgot_the_console_is_paired_again() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("fail-status", "4")?;
        assert_eq!(start(&world, game).1, Err(NOT_PAIRED));
        assert_eq!(world.asked()?, ["status"]);

        // Another has its address, and it is not found even once woken.
        world.tell("fail-status", "5")?;
        world.tell("fail-wake", "5")?;
        assert_eq!(start(&world, game).1, Err(NOT_PAIRED));
        assert_eq!(world.asked()?, ["status", "status", "wake"]);
        Ok(())
    }

    #[test]
    fn a_failure_of_the_program_wakes_nothing() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("fail-status", "1")?;
        let other = StartFailure::Computer(ComputerFailure::Other);
        assert_eq!(start(&world, game).1, Err(other));
        assert_eq!(world.asked()?, ["status"]);
        Ok(())
    }

    #[test]
    fn a_game_no_longer_offered_does_not_start() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 9, "Gone")?;
        // Even with another open, about which nothing is asked.
        world.tell("open", "2")?;
        assert_eq!(
            start(&world, game),
            (vec![StartStep::Asking], Err(StartFailure::NotOffered))
        );
        Ok(())
    }

    #[test]
    fn a_game_with_another_number_starts() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 9, "Racer")?;
        world.tell("open", "2")?;
        assert_eq!(start(&world, game), (vec![StartStep::Asking], Ok(())));
        assert_eq!(world.number(&game)?, 2);
        Ok(())
    }

    #[test]
    fn another_game_closes_once_the_player_accepts() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("open", "3")?;
        let expected = vec![
            StartStep::Asking,
            other_open(Some("Puzzle")),
            StartStep::Asking,
        ];
        assert_eq!(start(&world, game), (expected, Ok(())));
        assert_eq!(world.asked()?, ["status", "games", "close", "status"]);
        Ok(())
    }

    #[test]
    fn one_more_that_opens_meanwhile_is_asked_about_too() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("open", "3")?;
        world.tell("opens-next", "77")?;
        let expected = vec![
            StartStep::Asking,
            other_open(Some("Puzzle")),
            StartStep::Asking,
            // One that the computer does not list.
            other_open(None),
            StartStep::Asking,
        ];
        assert_eq!(start(&world, game), (expected, Ok(())));
        Ok(())
    }

    #[test]
    fn a_game_that_cannot_be_closed_fails_the_start() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("open", "3")?;
        world.tell("fail-close", "3")?;
        assert_eq!(start(&world, game).1, Err(UNREACHABLE));
        Ok(())
    }

    #[test]
    fn nothing_closes_before_the_player_accepts() -> TestResult {
        let world = World::new()?;
        let game = world.add(world.pair(true)?.id, 2, "Racer")?;
        world.tell("open", "3")?;
        let (asked, waits) = async_channel::unbounded();
        let report = |step| {
            let _ = asked.try_send(step);
        };
        let start = world
            .computers
            .make_ready(game, report, async || future::pending().await);
        let given_up = async {
            while waits.recv().await != Ok(other_open(Some("Puzzle"))) {}
            Timer::after(std::time::Duration::from_millis(50)).await;
        };
        let ended = block_on(future::select(Box::pin(start), Box::pin(given_up)));
        assert!(matches!(ended, Either::Right(_)));
        assert_eq!(world.asked()?, ["status", "games"]);
        Ok(())
    }

    #[test]
    fn the_engine_finds_a_computer_at_its_new_address() -> TestResult {
        let world = World::new()?;
        let computer = world.pair(true)?;
        assert_eq!(computer.address, ADDRESS.parse()?);
        let game = world.add(computer.id, 2, "Racer")?;
        world.tell("address", "192.0.2.99:47984")?;
        assert_eq!(start(&world, game).1, Ok(()));
        let now = world.library.computer(&computer.id)?.ok_or("gone")?;
        assert_eq!(now.address, "192.0.2.99:47984".parse()?);
        Ok(())
    }

    #[test]
    fn an_engine_that_ends_before_its_game_shows_says_why() {
        use ComputerExit::{
            CannotShow, ClosedThere, ConnectionLost, NotPaired, OtherOpen, Unreachable,
        };
        for (exit, failure) in [
            (Unreachable, Some(UNREACHABLE)),
            (NotPaired, Some(NOT_PAIRED)),
            (CannotShow, Some(StartFailure::CannotShow)),
            (ConnectionLost, Some(UNREACHABLE)),
            (ClosedThere, Some(StartFailure::CannotShow)),
            (OtherOpen, None),
        ] {
            assert_eq!(StartFailure::of_engine(exit), failure, "{exit:?}");
        }
    }
}
