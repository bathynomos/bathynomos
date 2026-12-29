//! What a power cut would leave of the saves: the order in which the game host has the
//! storage keep them (ADR 0013). The files alone do not show it, since the kernel gives back
//! what it has yet to write.

use anyhow::{Context as _, ensure};

use crate::support::harness::{Game, GameHost as _, Session, wait_until};
use crate::test_core::{TestGames as _, build_library};
use crate::{SAVE_FRAME, SERIAL, frame_count, shows_the_game};

/// The steps so far, with the names of the files in `saves`; `of_the_core` tells those for
/// the core's own files from the others, which another thread takes.
fn steps(game: &Game, saves: &str, of_the_core: bool) -> Vec<String> {
    game.log()
        .lines()
        .filter(|line| line.starts_with("synced ") || line.starts_with("renamed "))
        .map(|line| line.replace(&format!("{saves}/"), "").replace(saves, "."))
        .filter(|step| step.starts_with("synced core") == of_the_core)
        .collect()
}

#[test]
fn a_save_reaches_the_storage_before_it_takes_its_name_and_both_before_a_pause()
-> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut session = Session::start()?;
    session.preload(build_library("durability")?);
    let saves = session.save_dir()?;
    let saves = saves.to_str().context("the save directory is not UTF-8")?;
    let game = session.launch()?;
    let client = game.connect()?;
    ensure!(steps(&game, saves, false) == ["synced ."], "{}", game.log());

    session.capture_until(|frame| shows_the_game(frame) && frame_count(frame) > SAVE_FRAME + 4)?;
    wait_until(
        || steps(&game, saves, true) == ["synced core/core.sav", "synced core"],
        "the core's save to reach the storage",
    )
    .with_context(|| game.log())?;
    client.pause()?;
    let steps = steps(&game, saves, false);
    let (first, saved) = steps.split_first().context("no step")?;
    ensure!(first == "synced .", "{}", game.log());
    ensure!(!saved.is_empty(), "nothing saved at the pause");
    // A slow machine leaves the host the time to save on its own before the pause.
    for (save, steps) in saved.chunks(3).enumerate() {
        let slot = format!("save.{}", save % 2);
        ensure!(
            steps
                == [
                    format!("synced {slot}.new"),
                    format!("renamed {slot}.new {slot}"),
                    "synced .".to_owned()
                ],
            "{}",
            game.log()
        );
    }
    Ok(())
}
