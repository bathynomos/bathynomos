//! A console that asks who plays as it starts: the question, its answer, and the home of the
//! player chosen, where a game then starts without asking.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result, bail};
use bathynomos_test_inputplumber::FakeInputPlumber;

use super::layout::Home;
use super::{
    CONTROLLER, Captures, Console, ENGLISH, MOVING, SHELL_MODE, STILL, Session, first_boot,
    fixture, press, qml_warnings, read_log,
};

/// Answers for the second profile, then starts a game; returns what the checks found.
pub fn capture_all(
    session: &Session,
    plumber: &FakeInputPlumber,
    data: &Path,
    catalog: &Path,
    engines: &Path,
) -> Result<Vec<String>> {
    first_boot::complete(data)?;
    // The question is there without any setting.
    fs::remove_file(data.join("settings.toml")).context("cannot remove the settings")?;
    session.localed.set_locale(ENGLISH)?;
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
    let profiles = fixture::PROFILES.len();
    captures.take(
        "who-plays",
        STILL,
        &|frame| {
            Home::new(frame)
                .check_who_plays_at_start(frame, profiles, 0)
                .is_empty()
        },
        "the question as the console starts",
    )?;
    plumber.wait_mode(CONTROLLER, SHELL_MODE)?;
    press(plumber, "ui_right")?;
    captures.take(
        "who-plays-other",
        STILL,
        &|frame| {
            Home::new(frame)
                .check_who_plays_at_start(frame, profiles, 1)
                .is_empty()
        },
        "another profile in the question",
    )?;
    press(plumber, "ui_accept")?;
    captures.take(
        "home",
        STILL,
        &|frame| Home::new(frame).shows_home(frame),
        "the home of the player chosen",
    )?;
    press(plumber, "ui_accept")?;
    captures.take(
        "game",
        MOVING,
        &|frame| Home::new(frame).shows_the_game(frame),
        "the game",
    )?;
    if let Some(status) = shell.0.try_wait()? {
        bail!("the shell exited with {status}; see its log");
    }
    drop(shell);
    drop(compositor);
    Ok(qml_warnings(&read_log(&shell_log)?))
}
