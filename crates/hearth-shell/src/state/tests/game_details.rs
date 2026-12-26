//! What the details of a game lead to in a home: its earlier saves, and the devices that it is
//! sent to.

use super::my_devices::{DECK, FRIEND, SERVER, home as shared};
use super::*;
use crate::home_devices::{Command, EarlierSave, Home, News, Report, Seen};
use crate::state::{DetailsRow, DialogButton};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const HANDHELD: &str = "Handheld";

fn earlier(numbers: &[u64]) -> Vec<EarlierSave> {
    (numbers.iter())
        .map(|&number| EarlierSave {
            number,
            console: (number % 2 == 0).then(|| HANDHELD.to_owned()),
            written: SystemTime::UNIX_EPOCH,
            played: Duration::from_secs(60),
        })
        .collect()
}

impl Console {
    fn whose(&self) -> Result<(ProfileId, GameId), &'static str> {
        let player = self.shell.profiles().current().ok_or("nobody plays")?;
        let game = self.shell.library().get(0).ok_or("no game")?;
        Ok((player, game.id))
    }

    fn earlier_saves_are(&mut self, numbers: &[u64]) -> TestResult {
        let (player, game) = self.whose()?;
        let report = Report::EarlierSaves(player, game, earlier(numbers));
        self.input(Input::HomeDevices(report));
        // The focus may have moved, which keeps a press from what the player did not see.
        self.settle();
        Ok(())
    }

    fn told_kinds(&self) -> Vec<NoticeKind> {
        let notices = self.shell.notices().iter();
        notices.map(|notice| notice.kind.clone()).collect()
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

    fn choose_in_details(&mut self, row: DetailsRow) -> Vec<Effect> {
        let rows = self.shell.details_rows(0).len();
        for _ in 0..rows {
            let options = self.shell.options();
            if options.and_then(|options| self.shell.details_row(&options)) == Some(row) {
                break;
            }
            self.press(Action::Down);
        }
        self.press(Action::Accept)
    }
}

/// On the details of the first game, in the home `home`.
fn on_details(home: Home) -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = Console::new(3)?;
    console.input(Input::HomeDevices(Report::Home(Box::new(home))));
    console.press(Action::Option);
    console.focus_option(GameOption::Details);
    let (player, game) = console.whose()?;
    let asks = Effect::HomeDevices(Command::ReadEarlierSaves(player, game));
    assert_eq!(console.press(Action::Accept), [asks]);
    Ok(console)
}

/// On the first of the earlier saves of numbers 4 and 3.
fn on_earlier_saves() -> Result<Console, Box<dyn std::error::Error>> {
    let mut console = on_details(shared())?;
    console.earlier_saves_are(&[4, 3])?;
    assert_eq!(console.choose_in_details(DetailsRow::EarlierSaves), []);
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(4)));
    Ok(console)
}

#[test]
fn the_details_have_the_rows_that_do_something() -> TestResult {
    let mut console = on_details(Home::default())?;
    assert_eq!(console.shell.details_rows(0), [DetailsRow::Remove]);

    console.earlier_saves_are(&[1])?;
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    let all = [
        DetailsRow::EarlierSaves,
        DetailsRow::Send,
        DetailsRow::Remove,
    ];
    assert_eq!(console.shell.details_rows(0), all);
    assert_eq!(console.shell.details_rows(1), all[1..], "of another game");
    Ok(())
}

#[test]
fn the_earlier_saves_of_another_game_are_not_shown() -> TestResult {
    let mut console = on_details(shared())?;
    let (player, _) = console.whose()?;
    let other = console.shell.library().get(1).ok_or("no game")?.id;
    let report = Report::EarlierSaves(player, other, earlier(&[1]));
    console.input(Input::HomeDevices(report));
    assert!(console.shell.earlier_saves(0).is_empty());
    assert!(console.shell.earlier_saves(1).is_empty());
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
    assert_eq!(
        console.shell.save_to_return_to().map(|save| save.number),
        Some(3)
    );
    assert_eq!(console.press(Action::Accept), [], "on Cancel");
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(3)));

    console.press(Action::Accept);
    console.press(Action::Right);
    let (player, game) = console.whose()?;
    let back = Effect::HomeDevices(Command::ReturnToSave(player, game, 3));
    assert_eq!(console.press(Action::Accept), [back]);

    console.earlier_saves_are(&[5, 4])?;
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(5)));
    console.press(Action::Back);
    assert_eq!(
        console.game_page(),
        Some(GamePage::Details(Some(DetailsRow::EarlierSaves)))
    );
    Ok(())
}

#[test]
fn the_question_closes_with_the_save_that_it_is_about() -> TestResult {
    let mut console = on_earlier_saves()?;
    console.press(Action::Accept);
    console.earlier_saves_are(&[4, 3])?;
    assert!(
        console.dialog_at_home().is_some(),
        "the save is still there"
    );
    console.earlier_saves_are(&[3])?;
    assert_eq!(console.dialog_at_home(), None);
    assert_eq!(console.game_page(), Some(GamePage::EarlierSaves(3)));
    console.earlier_saves_are(&[])?;
    assert_eq!(console.game_page(), Some(GamePage::Details(None)));
    Ok(())
}

#[test]
fn an_open_game_keeps_its_save() -> TestResult {
    let mut console = Console::new(20)?;
    console.suspend(0, UNIT);
    console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
    console.press(Action::Option);
    console.focus_option(GameOption::Details);
    console.press(Action::Accept);
    console.earlier_saves_are(&[1])?;
    console.choose_in_details(DetailsRow::EarlierSaves);
    console.press(Action::Accept);
    assert_eq!(console.dialog_at_home(), None);
    assert_eq!(console.notices(), [(NoticeKind::CloseFirst, 0)]);
    Ok(())
}

#[test]
fn a_game_is_sent_to_the_only_other_device_at_once() -> TestResult {
    let mut home = shared();
    home.friends.clear();
    home.devices.truncate(1);
    let mut console = on_details(home)?;
    let (_, game) = console.whose()?;
    let sent = Effect::HomeDevices(Command::SendGame(game, DECK));
    assert_eq!(console.choose_in_details(DetailsRow::Send), [sent]);
    assert_eq!(console.notices(), []);
    let news = News::GameSent(game, HANDHELD.to_owned());
    console.input(Input::HomeDevices(Report::News(news.clone())));
    assert_eq!(console.notices(), [(NoticeKind::HomeDevices(news), 0)]);
    Ok(())
}

#[test]
fn a_game_is_sent_to_a_device_of_several() -> TestResult {
    let mut console = on_details(shared())?;
    assert_eq!(console.choose_in_details(DetailsRow::Send), []);
    assert_eq!(console.game_page(), Some(GamePage::SendTo(DECK)));
    console.press(Action::Down);
    let (_, game) = console.whose()?;
    let sent = Effect::HomeDevices(Command::SendGame(game, SERVER));
    assert_eq!(console.press(Action::Accept), [sent]);
    assert_eq!(console.game_page(), Some(GamePage::SendTo(SERVER)));

    console.press(Action::Down);
    assert_eq!(console.game_page(), Some(GamePage::SendTo(FRIEND)));
    let effects = console.press(Action::Accept);
    assert!(
        !effects
            .iter()
            .any(|it| matches!(it, Effect::HomeDevices(_)))
    );
    let off = NoticeKind::ReceiverIsOff("Robin's console".to_owned());
    assert_eq!(console.told_kinds(), [off]);

    let mut home = shared();
    home.friends.clear();
    home.devices[1].seen = Seen::Never;
    console.input(Input::HomeDevices(Report::Home(Box::new(home))));
    assert_eq!(console.game_page(), Some(GamePage::SendTo(DECK)));
    console.input(Input::HomeDevices(Report::Home(Box::default())));
    assert_eq!(console.game_page(), Some(GamePage::Details(None)));
    Ok(())
}

#[test]
fn a_save_is_deleted_here_or_everywhere() -> TestResult {
    for (moves, everywhere) in [(1, false), (2, true)] {
        let mut console = Console::new(1)?;
        console.input(Input::HomeDevices(Report::Home(Box::new(shared()))));
        let kept = save(0, 9, Some("Advance"))?;
        console.open_storage(std::slice::from_ref(&kept));
        console.press(Action::Right);
        console.focus_setting(SettingsRow::KeptSaves);
        console.press(Action::Accept);
        console.press(Action::Accept);
        assert!(console.shell.asked_save_is_shared());
        console.presses(Action::Down, moves);
        let Save { profile, game, .. } = kept;
        let deletes = if everywhere {
            Effect::HomeDevices(Command::DeleteSaveEverywhere(profile, game))
        } else {
            Effect::Storage(StorageCommand::DeleteSave { profile, game })
        };
        assert_eq!(console.press(Action::Accept), [deletes]);
        assert!(console.shell.kept_saves().is_empty());

        if everywhere {
            let news = Report::News(News::SaveNotDeleted);
            let effects = console.input(Input::HomeDevices(news));
            assert!(effects.contains(&Effect::Storage(StorageCommand::Measure)));
            assert_eq!(
                console.told_kinds(),
                [NoticeKind::HomeDevices(News::SaveNotDeleted)]
            );
        }
    }
    Ok(())
}

#[test]
fn a_save_of_a_console_alone_is_deleted_here() -> TestResult {
    let mut console = Console::new(1)?;
    console.input(Input::HomeDevices(Report::Home(Box::default())));
    console.open_storage(&[save(0, 9, Some("Advance"))?]);
    console.press(Action::Right);
    console.focus_setting(SettingsRow::KeptSaves);
    console.press(Action::Accept);
    console.press(Action::Accept);
    assert_eq!(
        Confirm::DeleteSave { shared: false }.buttons(),
        [DialogButton::Cancel, DialogButton::Confirm]
    );
    assert!(!console.shell.asked_save_is_shared());
    Ok(())
}

#[test]
fn the_carried_saves_are_told_as_one_size() -> TestResult {
    let mut console = Console::new(1)?;
    console.open_storage(&[]);
    let other = console.shell.storage_other();
    let shows = |console: &Console| {
        let rows = console.shell.settings_rows();
        rows.contains(&SettingsRow::CarriedSaves)
    };
    assert!(!shows(&console));
    let effects = console.input(Input::HomeDevices(Report::Carried(1_000_000)));
    assert_eq!(effects, [Effect::Storage(StorageCommand::Measure)]);
    assert!(shows(&console));
    console.measured(&[], STORAGE_RESERVE);
    assert_eq!(console.shell.storage_other(), other - 1_000_000);
    Ok(())
}
