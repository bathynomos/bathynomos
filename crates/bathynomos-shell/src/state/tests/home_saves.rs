//! The save that a game goes on from, with several consoles.

use super::my_devices::home as shared;
use super::*;
use crate::home_devices::{Command, HomeSave, News, Report, SaveId, SaveState};
use crate::state::DialogButton;
use crate::state::home_saves::SAVE_ANSWER_WAIT_MS;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const HANDHELD: &str = "Handheld";

/// A console that shares with others.
fn sharing() -> Result<Console, InvalidGameId> {
    let mut console = Console::new(3)?;
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    Ok(console)
}

fn player_id() -> ProfileId {
    profile(0).id
}

fn asked(console: &Console, game: usize) -> Option<Effect> {
    let id = console.shell.library().get(game)?.id;
    Some(Effect::HomeDevices(Command::PrepareSave(player_id(), id)))
}

fn save(console: &Console, game: usize, state: SaveState) -> Option<Input> {
    let id = console.shell.library().get(game)?.id;
    let report = Report::Save(player_id(), id, state);
    Some(Input::HomeDevices(report))
}

fn saves(count: u8) -> Vec<HomeSave> {
    (0..count)
        .map(|number| HomeSave {
            id: SaveId([number; 16]),
            console: (number > 0).then(|| format!("{HANDHELD} {number}")),
            written: SystemTime::UNIX_EPOCH,
            played: Duration::from_secs(60),
            is_deletion: false,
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
    assert_eq!(
        console.wait(SPINNER_AFTER_MS + SAVE_ANSWER_WAIT_MS),
        [Effect::MapNotices]
    );
    let told = NoticeKind::SaveOnItsWay(HANDHELD.to_owned());
    assert_eq!(console.notices(), [(told, 0)]);
    assert!(console.shell.starts_without_save());
    assert_eq!(
        reports(&mut console, 0, SaveState::Ready)?,
        [Effect::StartGame { game: 0 }, Effect::UnmapNotices]
    );
    assert_eq!(console.notices(), []);
    Ok(())
}

#[test]
fn a_launch_that_goes_on_leaves_the_news_of_its_game() -> TestResult {
    let mut console = launching()?;
    let game = game(0)?.id;
    reports(&mut console, 0, SaveState::Arriving(HANDHELD.to_owned()))?;
    console.wait(SPINNER_AFTER_MS + SAVE_ANSWER_WAIT_MS);
    let news = News::NoRoomForSave(game);
    console.input(Input::HomeDevices(Report::News(news.clone())));
    let started = reports(&mut console, 0, SaveState::Ready)?;
    assert!(started.contains(&Effect::StartGame { game: 0 }));
    assert_eq!(console.notices(), [(NoticeKind::HomeDevices(news), 0)]);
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
    assert_eq!(console.shell.saves_to_choose(), saves(3));
    let question = dialog(&console).ok_or("no question")?;
    assert_eq!(question.confirm.buttons().len(), 3);
    assert_eq!(question.focus, DialogButton::Row(0));
    console.settle();
    console.presses(Action::Down, 3);
    let id = console.shell.library().get(0).ok_or("no game")?.id;
    assert_eq!(
        console.press(Action::Accept),
        [Effect::HomeDevices(Command::ChooseSave(
            player_id(),
            id,
            SaveId([2; 16])
        ))]
    );
    let started = reports(&mut console, 0, SaveState::Ready)?;
    assert_eq!(started, [Effect::StartGame { game: 0 }]);
    Ok(())
}

#[test]
fn a_deletion_on_another_console_can_be_chosen_as_such() -> TestResult {
    let mut console = launching()?;
    let mut choices = saves(2);
    choices[1].is_deletion = true;
    reports(&mut console, 0, SaveState::Differ(choices))?;
    let shown = crate::saves_view::SaveView::to_choose(&console.shell);
    let deletions: Vec<_> = shown.iter().map(|save| save.is_deletion()).collect();
    assert_eq!(deletions, [false, true]);
    Ok(())
}

#[test]
fn a_save_that_was_chosen_is_waited_for() -> TestResult {
    let mut console = launching()?;
    reports(&mut console, 0, SaveState::Differ(saves(2)))?;
    console.settle();
    console.press(Action::Down);
    console.press(Action::Accept);
    let effects = console.wait(10 * SAVE_ANSWER_WAIT_MS);
    assert!(!effects.contains(&Effect::StartGame { game: 0 }));
    let started = reports(&mut console, 0, SaveState::Ready)?;
    assert_eq!(started, [Effect::StartGame { game: 0 }]);
    Ok(())
}

#[test]
fn a_press_begun_before_the_hint_shows_does_not_play_without_the_save() -> TestResult {
    let mut console = launching()?;
    console.wait(SPINNER_AFTER_MS);
    reports(&mut console, 0, SaveState::Arriving(HANDHELD.to_owned()))?;
    assert!(console.shell.starts_without_save());
    assert_eq!(console.press(Action::Accept), []);
    console.settle();
    let effects = console.press(Action::Accept);
    assert!(effects.contains(&Effect::StartGame { game: 0 }));
    Ok(())
}

#[test]
fn a_game_whose_drive_went_while_its_save_came_does_not_start() -> TestResult {
    let mut console = with_a_drive()?;
    console.connect_drive(true)?;
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    console.focus_in_library(ON_DRIVE);
    console.settle();
    console.press(Action::Accept);
    reports(
        &mut console,
        ON_DRIVE,
        SaveState::Arriving(HANDHELD.to_owned()),
    )?;
    console.wait(SPINNER_AFTER_MS);
    console.disconnect_drive();
    let effects = reports(&mut console, ON_DRIVE, SaveState::Ready)?;
    assert!(!effects.contains(&Effect::StartGame { game: ON_DRIVE }));
    assert_eq!(*console.screen(), home());
    assert_eq!(
        console.notices(),
        [(NoticeKind::ConnectDrive("Backup".into()), ON_DRIVE)]
    );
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
    let report = Report::WentFurther(player_id(), id, Some(HANDHELD.to_owned()));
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
    assert_eq!(
        console.press(Action::Accept),
        [Effect::StopGame],
        "whatever becomes of the save here"
    );
    let effects = console.end(Exit::Normal);
    let asked = asked(&console, 0).ok_or("no game")?;
    assert!(effects.contains(&asked), "{effects:?}");
    Ok(())
}

#[test]
fn a_game_saved_here_since_goes_on_without_a_question() -> TestResult {
    let mut console = gone_further()?;
    let id = console.shell.library().get(0).ok_or("no game")?.id;
    let report = Report::WentFurther(player_id(), id, None);
    console.input(Input::HomeDevices(report));
    assert_eq!(dialog(&console), None);
    console.settle();
    assert_eq!(
        console.press(Action::Accept),
        [Effect::ShowGame {
            instance: UNIT.into()
        }]
    );
    Ok(())
}

#[test]
fn a_command_that_nothing_carries_out_is_answered() -> TestResult {
    let game = game(0)?.id;
    let starts = Command::PrepareSave(player_id(), game);
    let ready = Report::Save(player_id(), game, SaveState::Ready);
    assert_eq!(starts.undone(), Some(ready));
    let returns = Command::ReturnToSave(player_id(), game, 1);
    let told = Report::News(News::NotReturned(game));
    assert_eq!(returns.undone(), Some(told));
    assert_eq!(Command::StopLooking.undone(), None);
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
