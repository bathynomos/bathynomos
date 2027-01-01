//! A game played on a save that an earlier version wrote.

use anyhow::{Context as _, ensure};
use bathynomos_test_save::kept;
use rustix::process::Signal;

use super::harness::{Game, GameHost as _, Session, wait_until};

/// Which save a game is played on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// None: the game saves.
    First,
    /// The kept one, which the game must find.
    Kept,
}

/// Plays on a new console that has the kept save `name`. `play` starts the
/// game and checks what it shows; `saved` tells whether the console holds the
/// game's save, which must still be there once the game has ended.
pub fn read_kept_save(
    name: &str,
    play: impl Fn(&Session, Run) -> anyhow::Result<Game>,
    saved: impl Fn(&Session) -> bool,
) -> anyhow::Result<()> {
    let end = |session: &Session, run| -> anyhow::Result<()> {
        let mut game = play(session, run)?;
        wait_until(|| saved(session), "the save")
            .with_context(|| format!("log:\n{}", game.log()))?;
        game.signal(Signal::TERM)?;
        ensure!(game.exit_code()? == 0, "log:\n{}", game.log());
        ensure!(saved(session), "the save is gone after the game");
        Ok(())
    };
    if kept::writing() {
        let session = Session::start()?;
        end(&session, Run::First)?;
        kept::keep(name, &session.save_dir()?)?;
    }
    let session = Session::start()?;
    kept::restore(name, &session.save_dir()?)?;
    end(&session, Run::Kept)
}
