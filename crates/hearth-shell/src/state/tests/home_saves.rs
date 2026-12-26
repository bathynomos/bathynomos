//! The save that a game goes on from, with several consoles.

use super::my_devices::home as shared;
use super::*;
use crate::home_devices::{Command, HomeSave, News, Report, SaveId, SaveState};
use crate::state::home_saves::SAVE_ANSWER_WAIT_MS;
use crate::state::{DialogButton, SavesToChoose};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const HANDHELD: &str = "Handheld";

/// A console that shares with others.
fn sharing() -> Result<Console, InvalidGameId> {
    let mut console = Console::new(3)?;
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    Ok(console)
}

fn player(console: &Console) -> Option<ProfileId> {
    console.shell.profiles().current()
}

fn asked(console: &Console, game: usize) -> Option<Effect> {
    let id = console.shell.library().get(game)?.id;
    Some(Effect::HomeDevices(Command::PrepareSave(
        player(console)?,
        id,
    )))
}

fn save(console: &Console, game: usize, state: SaveState) -> Option<Input> {
    let id = console.shell.library().get(game)?.id;
    let report = Report::Save(player(console)?, id, state);
    Some(Input::HomeDevices(report))
}

fn saves(count: u8) -> Vec<HomeSave> {
    (0..count)
        .map(|number| HomeSave {
            id: SaveId([number; 32]),
            console: (number > 0).then(|| format!("{HANDHELD} {number}")),
            written: SystemTime::UNIX_EPOCH,
            played: Duration::from_secs(60),
        })
        .collect()
}

fn dialog(console: &Console) -> Option<Dialog> {
    match console.screen() {
        Screen::Home { dialog, .. } => *dialog,
        _ => None,
    }
}

/// The first game launches, and its save is asked for.
fn launching() -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = sharing()?;
    let effects = console.press(Action::Accept);
    assert_eq!(Some(effects), asked(&console, 0).map(|effect| vec![effect]));
    assert_eq!(console.shell.session_game(), None);
    Ok(console)
}

fn reports(
    console: &mut Console,
    game: usize,
    state: SaveState,
) -> Result<Vec<Effect>, Box<dyn std::error::Error>> {
    let report = save(console, game, state).ok_or("no such game")?;
    Ok(console.input(report))
}

#[test]
fn a_game_starts_once_its_save_is_ready() -> TestResult {
    let mut console = launching()?;
    let started = reports(&mut console, 0, SaveState::Ready)?;
    assert_eq!(started, [Effect::StartGame { game: 0 }]);
    assert_eq!(reports(&mut console, 0, SaveState::Ready)?, [], "only once");
    Ok(())
}

#[test]
fn a_console_that_shares_with_none_starts_games_at_once() -> TestResult {
    let mut console = Console::new(3)?;
    assert_eq!(
        console.press(Action::Accept),
        [Effect::StartGame { game: 0 }]
    );
    Ok(())
}

#[test]
fn a_game_starts_without_an_answer_about_its_save() -> TestResult {
    let mut console = launching()?;
    assert_eq!(console.wait(SAVE_ANSWER_WAIT_MS - 1), []);
    assert_eq!(console.wait(1), [Effect::StartGame { game: 0 }]);
    Ok(())
}

#[test]
fn a_launch_waits_for_a_save_on_its_way() -> TestResult {
    let mut console = launching()?;
    let arriving = || SaveState::Arriving(HANDHELD.to_owned());
    assert_eq!(reports(&mut console, 0, arriving())?, []);
    assert_eq!(console.notices(), [], "it may be there before the spinner");
    assert!(!console.shell.starts_without_save());
    let after_the_wait = SPINNER_AFTER_MS + SAVE_ANSWER_WAIT_MS;
    assert_eq!(console.wait(after_the_wait), [Effect::MapNotices]);
    let told = NoticeKind::SaveOnItsWay(HANDHELD.to_owned());
    assert_eq!(console.notices(), [(told, 0)]);
    assert!(console.shell.starts_without_save());
    let started = reports(&mut console, 0, SaveState::Ready)?;
    let start = Effect::StartGame { game: 0 };
    assert_eq!(started, [start, Effect::UnmapNotices]);
    Ok(())
}

#[test]
fn the_player_plays_without_the_save_or_gives_up() -> TestResult {
    for (action, effects) in [
        (
            Action::Accept,
            vec![Effect::StartGame { game: 0 }, Effect::UnmapNotices],
        ),
        (Action::Back, vec![Effect::UnmapNotices]),
    ] {
        let mut console = launching()?;
        reports(&mut console, 0, SaveState::Arriving(HANDHELD.to_owned()))?;
        console.wait(SPINNER_AFTER_MS);
        assert_eq!(console.press(action), effects);
        assert_eq!(console.notices(), []);
        assert_eq!(reports(&mut console, 0, SaveState::Ready)?, []);
    }
    Ok(())
}

#[test]
fn a_launch_asks_which_of_all_the_saves_to_continue() -> TestResult {
    let mut console = launching()?;
    assert_eq!(reports(&mut console, 0, SaveState::Differ(saves(3)))?, []);
    assert_eq!(
        console.shell.saves_to_choose(),
        Some(&SavesToChoose::Home(saves(3)))
    );
    let question = dialog(&console).ok_or("no question")?;
    assert_eq!(question.confirm.buttons().len(), 3);
    assert_eq!(question.focus, DialogButton::Save(0));
    console.settle();
    console.presses(Action::Down, 3);
    let id = console.shell.library().get(0).ok_or("no game")?.id;
    assert_eq!(
        console.press(Action::Accept),
        [Effect::HomeDevices(Command::ChooseSave(
            player(&console).ok_or("no player")?,
            id,
            SaveId([2; 32])
        ))]
    );
    let started = reports(&mut console, 0, SaveState::Ready)?;
    assert_eq!(started, [Effect::StartGame { game: 0 }]);
    Ok(())
}

#[test]
fn a_question_left_leaves_the_saves() -> TestResult {
    let mut console = launching()?;
    reports(&mut console, 0, SaveState::Differ(saves(2)))?;
    console.settle();
    assert_eq!(console.press(Action::Back), []);
    assert_eq!(dialog(&console), None);
    let effects = console.press(Action::Accept);
    assert_eq!(
        Some(effects),
        asked(&console, 0).map(|effect| vec![effect]),
        "the next launch asks again"
    );
    Ok(())
}

/// The first game is suspended, and its player went on with it elsewhere.
fn gone_further() -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = Console::new(20)?;
    console.suspend(0, UNIT);
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    let id = console.shell.library().get(0).ok_or("no game")?.id;
    let player = player(&console).ok_or("no player")?;
    let report = Report::WentFurther(player, id, HANDHELD.to_owned());
    assert_eq!(console.input(Input::HomeDevices(report)), []);
    console.settle();
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.shell.further_console(), Some(HANDHELD));
    console.settle();
    Ok(console)
}

#[test]
fn a_game_that_went_further_elsewhere_goes_on_here() -> TestResult {
    let mut console = gone_further()?;
    assert_eq!(
        console.press(Action::Accept),
        [Effect::ShowGame {
            instance: UNIT.into()
        }]
    );
    assert_eq!(console.shell.further_console(), None, "asked once");
    Ok(())
}

#[test]
fn a_game_that_went_further_elsewhere_starts_again_from_there() -> TestResult {
    let mut console = gone_further()?;
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), [Effect::StopGame]);
    let effects = console.end(Exit::Normal);
    let asked = asked(&console, 0).ok_or("no game")?;
    assert!(effects.contains(&asked), "{effects:?}");
    Ok(())
}

#[test]
fn a_game_that_went_further_can_wait() -> TestResult {
    let mut console = gone_further()?;
    assert_eq!(console.press(Action::Back), []);
    assert_eq!(console.shell.suspended_game(), Some(0));
    assert_eq!(console.press(Action::Accept), []);
    assert!(dialog(&console).is_some(), "it asks again");
    Ok(())
}

#[test]
fn a_save_without_room_is_told() -> TestResult {
    let mut console = sharing()?;
    let id = console.shell.library().get(1).ok_or("no game")?.id;
    let news = News::NoRoomForSave(id);
    console.input(Input::HomeDevices(Report::News(news.clone())));
    assert_eq!(console.notices(), [(NoticeKind::HomeDevices(news), 1)]);
    Ok(())
}
