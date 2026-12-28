//! What comes over a game: a sleep and a shutdown, which wait until it has
//! written its save and runs no more, and a crash of its own, which leads back
//! to home with a notice.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::SystemTime;

use anyhow::{Context, Result, bail, ensure};
use bathynomos_test_inputplumber::FakeInputPlumber;

use super::layout::{DANGER, Home};
use super::logind::FakeLogind;
use super::{
    CONTROLLER, Captures, Console, FRENCH, GAME_MODE, MOVING, SHELL_MODE, STILL, Session, TIMEOUT,
    first_boot, fixture, press, qml_warnings, read_log, wait_until,
};

/// The files that `bathynomos-emu` writes the battery memory of a game to, in turn.
const SLOTS: [&str; 2] = ["save.0", "save.1"];

const GAME_UNITS: &str = "bathynomos-game-*.service";

/// Plays a game through a sleep and to its crash, then again into a shutdown;
/// returns what the checks found.
pub fn capture_all(
    session: &Session,
    plumber: &FakeInputPlumber,
    data: &Path,
    catalog: &Path,
    engines: &Path,
) -> Result<Vec<String>> {
    first_boot::complete(data)?;
    session.localed.set_locale(FRENCH)?;
    let saves = data.join("saves");
    let logind = FakeLogind::start(session.bus.address(), "no")?;
    let Console {
        compositor,
        mut shell,
        control,
        notify: _notify,
        shell_log,
    } = session.start(data, catalog, engines)?;
    let mut captures = Captures {
        session,
        shell: &mut shell,
        control: &control,
        last: None,
    };
    captures.take(
        "home",
        STILL,
        &|frame| Home::new(frame).shows_home(frame),
        "home",
    )?;
    play(&mut captures, plumber, &saves, "")?;

    let inhibitor = logind.inhibitor(TIMEOUT)?;
    ensure!(inhibitor.is_held(), "nothing holds a sleep back");
    let before = last_save(&saves)?;
    logind.sleep()?;
    inhibitor.wait_release(TIMEOUT)?;
    let state = freezers()?;
    ensure!(
        state == "frozen",
        "the console sleeps with a game {state:?}"
    );
    ensure!(
        last_save(&saves)? > before,
        "the console sleeps before the game is saved"
    );

    logind.wake()?;
    let inhibitor = logind.inhibitor(TIMEOUT).context("after the wake")?;
    goes_on(&mut captures, "woken")?;

    systemctl(&["kill", "--signal=SIGKILL", GAME_UNITS])?;
    captures.take(
        "crashed",
        STILL,
        &|frame| Home::new(frame).shows_notice(frame, DANGER),
        "the notice of a game that crashed",
    )?;
    plumber.wait_mode(CONTROLLER, SHELL_MODE)?;
    play(&mut captures, plumber, &saves, "-again")?;

    ensure!(inhibitor.is_held(), "nothing holds a shutdown back");
    let before = last_save(&saves)?;
    logind.shut_down()?;
    inhibitor.wait_release(TIMEOUT)?;
    // systemd unloads a unit that has ended soon after, not at once.
    wait_until(|| Ok(freezers()?.is_empty()), "the end of the game's unit")?;
    ensure!(
        last_save(&saves)? > before,
        "the console stops before the game is saved"
    );
    if let Some(status) = shell.0.try_wait()? {
        bail!("the shell exited with {status}; see its log");
    }
    drop(shell);
    drop(compositor);
    Ok(qml_warnings(&read_log(&shell_log)?))
}

/// Opens the first game of home, and waits for the first save that it writes under
/// `saves` by itself: the next one of that kind is seconds away. The names of the
/// captures end with `suffix`.
fn play(
    captures: &mut Captures,
    plumber: &FakeInputPlumber,
    saves: &Path,
    suffix: &str,
) -> Result<()> {
    let before = last_save(saves)?;
    press(plumber, "ui_accept")?;
    captures.take(
        &format!("who-plays{suffix}"),
        STILL,
        &|frame| {
            Home::new(frame)
                .check_who_plays(frame, fixture::PROFILES.len(), 0)
                .is_empty()
        },
        "Who's playing?",
    )?;
    press(plumber, "ui_accept")?;
    captures.take(
        &format!("game{suffix}"),
        MOVING,
        &|frame| Home::new(frame).shows_the_game(frame),
        "the game",
    )?;
    plumber.wait_mode(CONTROLLER, GAME_MODE)?;
    wait_until(|| Ok(last_save(saves)? > before), "a save of the game")?;
    // Its memory holds something new once it has run a frame since.
    goes_on(captures, &format!("saved{suffix}"))
}

/// Waits until the game shows a new picture from now on. The names of the captures
/// end with `suffix`.
fn goes_on(captures: &mut Captures, suffix: &str) -> Result<()> {
    for screen in ["game", "game-on"] {
        captures.take(
            &format!("{screen}-{suffix}"),
            MOVING,
            &|frame| Home::new(frame).shows_the_game(frame),
            "the game to go on",
        )?;
    }
    Ok(())
}

/// The states of the freezers of the units of games, one a line.
fn freezers() -> Result<String> {
    let states = systemctl(&["show", "--property=FreezerState", "--value", GAME_UNITS])?;
    Ok(states.trim().to_owned())
}

fn systemctl(arguments: &[&str]) -> Result<String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(arguments)
        .output()
        .context("cannot run systemctl")?;
    ensure!(
        output.status.success(),
        "systemctl {arguments:?}: {}",
        output.status
    );
    Ok(String::from_utf8(output.stdout)?)
}

/// When the battery memory of a game under `dir` was last written.
fn last_save(dir: &Path) -> Result<Option<SystemTime>> {
    let mut last = None;
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            last = last.max(last_save(&entry.path())?);
        } else if SLOTS.iter().any(|slot| entry.file_name() == *slot) {
            last = last.max(Some(entry.metadata()?.modified()?));
        }
    }
    Ok(last)
}
