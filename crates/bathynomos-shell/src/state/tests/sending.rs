//! The games that go from a console to another.

use super::my_devices::{DECK, SERVER, home as shared};
use super::*;
use crate::home_devices::{Command, DeviceId, Friend, Home, ProposedGame, Report, Seen, VersionId};
use crate::state::DialogButton;
use crate::state::notices::FAILURE_MS;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const FRIEND: DeviceId = DeviceId([3; 32]);

fn home_with(handheld: Seen, friend: Option<Seen>) -> Home {
    let mut home = shared();
    home.devices[0].seen = handheld;
    home.friends = friend
        .map(|seen| Friend {
            id: FRIEND,
            name: "Robin's console".to_owned(),
            seen,
        })
        .into_iter()
        .collect();
    home
}

fn proposed(from: DeviceId, number: u8) -> Result<ProposedGame, InvalidGameId> {
    Ok(ProposedGame {
        from,
        console: "Handheld".to_owned(),
        game: format!("{:064x}", 1000 + u32::from(number)).parse()?,
        version: VersionId([number; 32]),
        title: format!("Game {number}"),
        cover: None,
        size: 1_000_000,
    })
}

fn answer(game: &ProposedGame, takes: bool) -> Effect {
    Effect::HomeDevices(Command::AnswerProposed {
        from: game.from,
        game: game.game,
        version: game.version,
        takes,
    })
}

impl Console {
    fn home_is(&mut self, home: Home) {
        self.input(Input::HomeDevices(Report::Home(Box::new(home))));
    }

    /// On "Send" of the page of the first game, with the consoles of `home`.
    fn on_send(home: Home) -> Result<Self, Box<dyn std::error::Error>> {
        let mut console = Self::new(3)?;
        console.home_is(home);
        console.press(Action::Option);
        console.focus_option(GameOption::Send);
        Ok(console)
    }

    fn sends(&self, to: DeviceId) -> Result<[Effect; 1], &'static str> {
        let game = self.shell.library().get(0).ok_or("no game")?.id;
        Ok([Effect::HomeDevices(Command::SendGame(game, to))])
    }

    fn are_proposed(&mut self, games: &[ProposedGame]) {
        self.input(Input::HomeDevices(Report::Proposed(games.to_vec())));
    }

    /// What the notices about this console say.
    fn told_of(&self, id: DeviceId) -> Vec<NoticeKind> {
        let notices = self.shell.notices().iter();
        let about = notices.filter(|notice| notice.subject == Subject::HomeDevice(id));
        about.map(|notice| notice.kind.clone()).collect()
    }

    fn open_dialog(&self) -> Option<Dialog> {
        match self.screen() {
            Screen::Home { dialog, .. } => *dialog,
            _ => None,
        }
    }
}

#[test]
fn a_game_is_sent_while_there_is_another_console() -> TestResult {
    let mut console = Console::new(3)?;
    console.press(Action::Option);
    let shows = |console: &Console| console.shell.option_entries().contains(&GameOption::Send);
    assert!(!shows(&console));
    let mut home = home_with(Seen::Now, None);
    console.home_is(home.clone());
    assert!(shows(&console));
    home.devices.retain(|device| device.id == SERVER);
    console.home_is(home);
    assert!(!shows(&console), "a server has no player to take it");
    Ok(())
}

#[test]
fn a_game_goes_to_the_only_other_console_at_once() -> TestResult {
    let mut console = Console::on_send(home_with(Seen::Now, None))?;
    assert_eq!(console.press(Action::Accept), console.sends(DECK)?);
    assert_eq!(console.open_dialog(), None);
    Ok(())
}

#[test]
fn a_game_is_not_sent_to_a_console_that_is_off() -> TestResult {
    let mut console = Console::on_send(home_with(Seen::Never, None))?;
    assert_eq!(console.press(Action::Accept), [Effect::MapNotices]);
    let is_off = NoticeKind::ReceiverIsOff("Handheld".to_owned());
    assert_eq!(console.told_of(DECK), [is_off]);
    Ok(())
}

#[test]
fn the_player_says_which_console_a_game_goes_to() -> TestResult {
    let mut console = Console::on_send(home_with(Seen::Never, Some(Seen::Now)))?;
    assert_eq!(console.press(Action::Accept), []);
    let confirm = Confirm::SendGame { game: 0, count: 2 };
    let on = |place| {
        Some(Dialog {
            confirm,
            focus: DialogButton::Row(place),
        })
    };
    assert_eq!(console.open_dialog(), on(1), "the first that is on");
    let offered = console.shell.offered_receivers().map(|to| to.id);
    assert_eq!(offered.collect::<Vec<_>>(), [DECK, FRIEND]);

    console.press(Action::Up);
    assert_eq!(console.press(Action::Accept), [Effect::MapNotices]);
    assert_eq!(console.open_dialog(), on(0), "another one can be chosen");
    console.press(Action::Down);
    let sent = console.press(Action::Accept);
    assert_eq!(sent, console.sends(FRIEND)?);
    assert_eq!(console.open_dialog(), None);
    assert!(console.shell.options().is_some(), "back on the page");
    Ok(())
}

#[test]
fn the_list_of_consoles_goes_with_one_of_them() -> TestResult {
    let mut console = Console::on_send(home_with(Seen::Now, Some(Seen::Now)))?;
    console.press(Action::Accept);
    console.home_is(home_with(Seen::Never, Some(Seen::Now)));
    assert!(console.open_dialog().is_some());
    console.home_is(home_with(Seen::Now, None));
    assert_eq!(console.open_dialog(), None);
    Ok(())
}

#[test]
fn home_asks_whether_to_take_a_game() -> TestResult {
    let mut console = Console::new(3)?;
    console.home_is(shared());
    let games = [proposed(DECK, 1)?, proposed(FRIEND, 2)?];
    console.are_proposed(&games);
    let asks = |from| {
        Some(Dialog {
            confirm: Confirm::TakeGame { from },
            focus: DialogButton::Cancel,
        })
    };
    assert_eq!(console.open_dialog(), asks(DECK));
    assert_eq!(console.press(Action::Accept), [], "it was meant for home");

    console.settle();
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), [answer(&games[0], true)]);
    assert_eq!(console.open_dialog(), asks(FRIEND));
    assert_eq!(console.press(Action::Back), [answer(&games[1], false)]);
    assert_eq!(console.open_dialog(), None);
    assert_eq!(console.told_of(DECK), []);
    Ok(())
}

#[test]
fn a_game_that_comes_elsewhere_waits_for_home() -> TestResult {
    let mut console = Console::new(3)?;
    console.home_is(shared());
    console.press(Action::Option);
    let mut game = proposed(DECK, 1)?;
    console.are_proposed(std::slice::from_ref(&game));
    assert_eq!(console.open_dialog(), None);
    let comes = NoticeKind::GameComes("Handheld".to_owned());
    assert_eq!(console.told_of(DECK), [comes]);

    // Its cover came: nothing to say again.
    console.wait(FAILURE_MS);
    assert_eq!(console.told_of(DECK), []);
    game.cover = Some(PathBuf::from("/covers/1.png"));
    console.are_proposed(&[game]);
    assert_eq!(console.told_of(DECK), []);

    console.press(Action::Back);
    let confirm = console.open_dialog().map(|dialog| dialog.confirm);
    assert_eq!(confirm, Some(Confirm::TakeGame { from: DECK }));
    Ok(())
}

#[test]
fn an_answer_is_about_the_game_that_shows() -> TestResult {
    let mut console = Console::new(3)?;
    console.home_is(shared());
    console.are_proposed(&[proposed(DECK, 1)?]);
    console.settle();
    console.press(Action::Right);
    let other = proposed(DECK, 2)?;
    console.are_proposed(std::slice::from_ref(&other));
    let focus = console.open_dialog().map(|dialog| dialog.focus);
    assert_eq!(focus, Some(DialogButton::Cancel), "it asks again");
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.shell.proposed_game(), Some(&other));

    console.are_proposed(&[]);
    assert_eq!(console.open_dialog(), None);
    Ok(())
}
