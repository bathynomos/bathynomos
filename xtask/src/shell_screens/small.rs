//! The panel of a small handheld, which has layouts of its own (templates.md, "Small
//! screens"): home, the page of a game, Settings, the library, Profiles and
//! quick access. Their texts are measured by `text_fits`; here, each page comes, for
//! its picture, with its hints where the others have them.

use std::path::Path;

use anyhow::{Result, bail};
use bathynomos_test_inputplumber::FakeInputPlumber;

use super::layout::{Home, ROW_SLOTS, SETTINGS_SECTIONS, STORAGE_SECTION};
use super::{
    CONTROLLER, Captures, Console, ENGLISH, SHELL_MODE, STILL, Session, first_boot, fixture, press,
    qml_warnings, read_log,
};

/// The library with more games than the recent row holds.
pub const GAMES: usize = fixture::TITLES.len();

/// Goes through the pages; returns what the checks found.
pub fn capture_all(
    session: &Session,
    plumber: &FakeInputPlumber,
    data: &Path,
    catalog: &Path,
    engines: &Path,
) -> Result<Vec<String>> {
    first_boot::complete(data)?;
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
    let mut page = |screen: &str| {
        captures
            .take(
                screen,
                STILL,
                &|frame| Home::new(frame).shows_hint(frame),
                screen,
            )
            .map(drop)
    };
    let presses = |actions: &[&str]| actions.iter().try_for_each(|action| press(plumber, action));

    page("home")?;
    plumber.wait_mode(CONTROLLER, SHELL_MODE)?;
    press(plumber, "ui_right")?;
    page("home-cover")?;
    press(plumber, "ui_option")?;
    page("page")?;
    presses(&["ui_back", "ui_down"])?;
    page("home-system")?;
    presses(&["ui_right", "ui_right", "ui_accept"])?;
    page("settings")?;
    for section in 1..SETTINGS_SECTIONS {
        press(plumber, "ui_r1")?;
        page(&format!("settings-{section}"))?;
        if section == STORAGE_SECTION {
            press(plumber, "ui_accept")?;
            page("settings-games")?;
            press(plumber, "ui_back")?;
        }
    }
    presses(&["ui_back", "ui_up"])?;
    for _ in 0..ROW_SLOTS {
        press(plumber, "ui_right")?;
    }
    page("home-library")?;
    press(plumber, "ui_accept")?;
    page("library")?;
    presses(&["ui_back", "ui_up", "ui_accept"])?;
    page("profiles")?;
    press(plumber, "ui_action")?;
    page("profile")?;
    press(plumber, "ui_accept")?;
    page("keyboard")?;
    presses(&["ui_back", "ui_back"])?;
    for _ in fixture::PROFILES {
        press(plumber, "ui_right")?;
    }
    press(plumber, "ui_accept")?;
    page("profile-pictures")?;
    press(plumber, "ui_quick")?;
    page("quick-access")?;

    if let Some(status) = shell.0.try_wait()? {
        bail!("the shell exited with {status}; see its log");
    }
    drop(shell);
    drop(compositor);
    Ok(qml_warnings(&read_log(&shell_log)?))
}
