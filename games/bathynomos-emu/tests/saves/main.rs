//! Level 2 scenarios of a launch on a save directory that holds a save the
//! game host cannot use: the real host, with the level 2 test core, on the
//! real headless compositor.

#[path = "../support/mod.rs"]
mod support;
#[path = "../level2/test_core.rs"]
#[allow(
    dead_code,
    reason = "the level 2 target launches games in more ways than this one"
)]
mod test_core;

use std::fs;
use std::sync::Mutex;

use anyhow::ensure;
use rustix::process::Signal;

use crate::support::harness::{GameHost as _, Session};
use crate::test_core::TestGames as _;

/// One session at a time, as in the level 2 target.
static SERIAL: Mutex<()> = Mutex::new(());

/// A whole container of a version this host does not know.
fn newer_container() -> Vec<u8> {
    let mut bytes = b"BATHYSAV".to_vec();
    bytes.extend_from_slice(&u32::MAX.to_le_bytes());
    bytes.extend_from_slice(b"what a later version keeps");
    bytes.extend_from_slice(&crc32fast::hash(&bytes).to_le_bytes());
    bytes
}

#[test]
fn a_save_of_a_later_version_stops_the_launch_before_the_core_with_status_8() -> anyhow::Result<()>
{
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = Session::start()?;
    let save = session.save_dir()?.join("save.0");
    fs::write(&save, newer_container())?;
    let mut game = session.launch()?;
    ensure!(game.exit_code()? == 8, "log:\n{}", game.log());
    ensure!(!game.log().contains("core loaded"), "log:\n{}", game.log());
    ensure!(fs::read(&save)? == newer_container());
    Ok(())
}

#[test]
fn a_file_of_the_core_that_cannot_be_read_stops_the_launch_before_the_core_with_status_8()
-> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = Session::start()?;
    let core = session.save_dir()?.join("core");
    fs::create_dir(&core)?;
    // Opening a link to itself fails, for root too.
    std::os::unix::fs::symlink("card", core.join("card"))?;
    let mut game = session.launch()?;
    ensure!(game.exit_code()? == 8, "log:\n{}", game.log());
    ensure!(!game.log().contains("core loaded"), "log:\n{}", game.log());
    Ok(())
}

#[test]
fn a_game_whose_saves_are_damaged_starts_and_keeps_them_aside() -> anyhow::Result<()> {
    let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let session = Session::start()?;
    let saves = session.save_dir()?;
    for slot in ["save.0", "save.1"] {
        fs::write(saves.join(slot), format!("damaged {slot}"))?;
    }
    let mut game = session.launch()?;
    game.wait_notification("READY=1")?;
    game.signal(Signal::TERM)?;
    ensure!(game.exit_code()? == 0, "log:\n{}", game.log());
    for slot in ["save.0", "save.1"] {
        let kept = fs::read_to_string(saves.join(format!("{slot}.damaged-0")))?;
        ensure!(kept == format!("damaged {slot}"), "{kept}");
    }
    Ok(())
}
