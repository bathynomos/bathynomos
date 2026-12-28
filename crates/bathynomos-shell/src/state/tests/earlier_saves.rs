//! The earlier saves of a game, over its page.

use super::*;
use crate::home_devices::{Command, EarlierSave, News, Report};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn earlier(numbers: &[u64]) -> Vec<EarlierSave> {
    (numbers.iter())
        .map(|&number| EarlierSave {
            number,
            console: (number % 2 == 0).then(|| "Handheld".to_owned()),
            written: SystemTime::UNIX_EPOCH,
            played: Duration::from_secs(60),
        })
        .collect()
}

impl Console {
    fn asks_earlier_saves(&self, game: usize) -> Result<Effect, &'static str> {
        let player = self.shell.profiles().current().ok_or("nobody plays")?;
        let game = self.shell.library().get(game).ok_or("no game")?;
        let of = Some((player, game.id));
        Ok(Effect::HomeDevices(Command::FollowEarlierSaves(of)))
    }

    fn earlier_saves_are(&mut self, game: usize, numbers: &[u64]) -> TestResult {
        let player = self.shell.profiles().current().ok_or("nobody plays")?;
        let game = self.shell.library().get(game).ok_or("no game")?.id;
        let report = Report::EarlierSaves(player, game, earlier(numbers));
        self.input(Input::HomeDevices(report));
        // The focus may have moved, which keeps a press from what the player did not see.
        self.settle();
        Ok(())
    }

    fn game_page(&self) -> Option<GamePage> {
        self.shell.options()?.page
    }

    fn dialog_at_home(&self) -> Option<Dialog> {
        match self.screen() {
            Screen::Home { dialog, .. } => *dialog,
            _ => None,
        }
    }
}

/// On the page of the first of three games, once the home is known.
fn on_game_page() -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = Console::new(3)?;
    console.input(Input::HomeDevices(Report::Home(Box::default())));
    let asks = console.asks_earlier_saves(0)?;
    assert_eq!(console.press(Action::Option), [asks]);
    Ok(console)
}

/// On the first of the earlier saves of numbers 4 and 3.
fn on_earlier_saves() -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = on_game_page()?;
    console.earlier_saves_are(0, &[4, 3])?;
    console.focus_option(GameOption::EarlierSaves);
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(4)));
    Ok(console)
}

#[test]
fn a_game_with_earlier_saves_has_them_on_its_page() -> TestResult {
    let mut console = on_game_page()?;
    let shows = |console: &Console| {
        let entries = console.shell.option_entries();
        entries.contains(&GameOption::EarlierSaves)
    };
    assert!(!shows(&console));
    console.earlier_saves_are(1, &[1])?;
    assert!(!shows(&console), "those of another game");
    console.earlier_saves_are(0, &[1])?;
    assert!(shows(&console));

    // They are read again with each opening.
    let over = Effect::HomeDevices(Command::FollowEarlierSaves(None));
    assert_eq!(console.press(Action::Back), [over]);
    let asks = console.asks_earlier_saves(0)?;
    assert_eq!(console.press(Action::Option), [asks]);
    assert!(!shows(&console));
    Ok(())
}

#[test]
fn the_player_that_takes_the_place_of_another_has_their_own() -> TestResult {
    let mut console = on_earlier_saves()?;
    let first = console.asks_earlier_saves(0)?;
    let effects = console.input(Input::Profile(ProfileReport::MadeCurrent(player(1, &[])?)));
    let asks = console.asks_earlier_saves(0)?;
    assert_ne!(first, asks);
    assert!(effects.contains(&asks));
    assert_eq!(console.game_page(), None);
    assert!(console.shell.earlier_saves(0).is_empty());
    Ok(())
}

#[test]
fn a_game_goes_back_to_an_earlier_save_once_confirmed() -> TestResult {
    let mut console = on_earlier_saves()?;
    console.press(Action::Down);
    console.press(Action::Accept);
    assert_eq!(
        console.dialog_at_home(),
        Some(Dialog::new(Confirm::ReturnToSave))
    );
    let asked = console.shell.save_to_return_to();
    assert_eq!(asked.map(|save| save.number), Some(3));
    assert_eq!(console.press(Action::Accept), [], "on Cancel");
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(3)));

    console.press(Action::Accept);
    console.press(Action::Right);
    let player = console.shell.profiles().current().ok_or("nobody plays")?;
    let game = console.shell.library().get(0).ok_or("no game")?.id;
    let back = Effect::HomeDevices(Command::ReturnToSave(player, game, 3));
    assert_eq!(console.press(Action::Accept), [back]);
    console.press(Action::Accept);
    assert_eq!(
        console.dialog_at_home(),
        None,
        "the first one is on its way"
    );

    console.earlier_saves_are(0, &[5, 4])?;
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(4)));
    console.press(Action::Back);
    assert_eq!(console.game_page(), None);
    assert_eq!(console.focused_option(), Some(GameOption::EarlierSaves));
    Ok(())
}

#[test]
fn a_save_that_could_not_come_back_can_be_asked_for_again() -> TestResult {
    let mut console = on_earlier_saves()?;
    for action in [Action::Accept, Action::Right, Action::Accept] {
        console.press(action);
    }
    let game = console.shell.library().get(0).ok_or("no game")?.id;
    let news = Report::News(News::NotReturned(game));
    console.input(Input::HomeDevices(news));
    console.press(Action::Accept);
    assert!(console.dialog_at_home().is_some());
    Ok(())
}

#[test]
fn the_focus_goes_to_the_next_save_then_to_the_one_before() -> TestResult {
    let mut console = on_earlier_saves()?;
    console.earlier_saves_are(0, &[4, 3, 2])?;
    console.press(Action::Down);
    console.earlier_saves_are(0, &[5, 4, 2])?;
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(2)));
    console.earlier_saves_are(0, &[5, 4])?;
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(4)));
    Ok(())
}

#[test]
fn the_question_closes_with_the_save_that_it_is_about() -> TestResult {
    let mut console = on_earlier_saves()?;
    console.press(Action::Accept);
    console.earlier_saves_are(0, &[4, 3])?;
    assert!(
        console.dialog_at_home().is_some(),
        "the save is still there"
    );
    console.earlier_saves_are(0, &[3])?;
    assert_eq!(console.dialog_at_home(), None);
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(3)));
    console.earlier_saves_are(0, &[])?;
    assert_eq!(console.game_page(), None);
    assert_eq!(console.focused_option(), Some(GameOption::Play));
    Ok(())
}

#[test]
fn an_open_game_keeps_its_save() -> TestResult {
    let mut console = Console::new(20)?;
    console.suspend(0, UNIT);
    console.input(Input::HomeDevices(Report::Home(Box::default())));
    console.press(Action::Option);
    console.earlier_saves_are(0, &[1])?;
    console.focus_option(GameOption::EarlierSaves);
    console.press(Action::Accept);
    console.press(Action::Accept);
    assert_eq!(console.dialog_at_home(), None);
    assert_eq!(console.notices(), [(NoticeKind::CloseFirst, 0)]);
    Ok(())
}
