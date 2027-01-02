//! The page that chooses the cover of a game.

use std::path::PathBuf;

use super::*;
use crate::cover_choice::{Command, LookId, Report};
use crate::state::NoPictures;

type TestResult = Result<(), Box<dyn std::error::Error>>;

const PICTURE: &str = "/run/media/1/Picture.png";

impl Console {
    fn id_of_first(&self) -> Result<GameId, &'static str> {
        Ok(self.shell.library().get(0).ok_or("no game")?.id)
    }

    fn cover(&mut self, report: Report) -> Vec<Effect> {
        self.input(Input::Cover(report))
    }

    /// Opens the page of the cover of the first game, and gives what it does then.
    fn open_cover(&mut self) -> Vec<Effect> {
        self.press(Action::Option);
        self.settle();
        self.focus_option(GameOption::Cover);
        self.press(Action::Accept)
    }

    fn look(&self, effects: &[Effect]) -> Result<LookId, &'static str> {
        effects
            .iter()
            .find_map(|effect| match effect {
                Effect::Cover(Command::Look { look, .. }) => Some(*look),
                _ => None,
            })
            .ok_or("no look")
    }

    fn with_cover(&self, picture: Option<&str>) -> Result<Box<Game>, &'static str> {
        let game = self.shell.library().get(0).ok_or("no game")?.clone();
        Ok(Box::new(Game {
            chosen_cover: picture.map(PathBuf::from),
            ..game
        }))
    }
}

#[test]
fn a_game_takes_a_picture_of_a_drive_then_its_own_cover_again() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    console.input(Input::Drives(vec![usb(1)]));
    let opened = console.open_cover();
    let look = console.look(&opened)?;
    assert_eq!(
        opened,
        [Effect::Cover(Command::Look {
            look,
            game,
            mounts: vec!["/run/media/1".into()],
        })]
    );
    assert_eq!(console.shell.no_pictures(), None, "it is still looking");
    console.cover(Report::Found(look, vec![PICTURE.into()]));
    console.cover(Report::Looked(look));
    assert_eq!(console.page(), Some(GamePage::Cover(0)));
    console.press(Action::Right);
    assert_eq!(console.page(), Some(GamePage::Cover(1)));
    let chosen = console.press(Action::Accept);
    assert!(chosen.contains(&Effect::Cover(Command::Choose {
        game,
        picture: Some(PICTURE.into()),
    })));
    assert_eq!(console.page(), None);
    assert_eq!(console.focused_option(), Some(GameOption::Cover));
    let changed = console.with_cover(Some("chosen.png"))?;
    console.cover(Report::Chosen(game, Some(changed)));
    assert_eq!(console.shell.cover_in_use(0), 1);
    assert_eq!(console.kinds(), []);

    console.settle();
    console.press(Action::Accept);
    assert_eq!(console.page(), Some(GamePage::Cover(1)), "the one in use");
    console.press(Action::Left);
    let back = console.press(Action::Accept);
    assert!(back.contains(&Effect::Cover(Command::Choose {
        game,
        picture: None,
    })));
    Ok(())
}

#[test]
fn the_cover_in_use_changes_nothing() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    let changed = console.with_cover(Some("chosen.png"))?;
    console.cover(Report::Chosen(game, Some(changed)));
    console.input(Input::Drives(vec![usb(1)]));
    console.open_cover();
    assert_eq!(
        console.press(Action::Accept),
        [Effect::Cover(Command::Stop)]
    );
    assert_eq!(console.page(), None);
    Ok(())
}

#[test]
fn without_a_picture_only_the_original_can_be_used() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    console.open_cover();
    assert_eq!(console.shell.no_pictures(), Some(NoPictures::NoDrive));
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.page(), Some(GamePage::Cover(0)));
    let changed = console.with_cover(Some("chosen.png"))?;
    console.cover(Report::Chosen(game, Some(changed)));
    console.settle();
    let back = console.press(Action::Accept);
    assert!(back.contains(&Effect::Cover(Command::Choose {
        game,
        picture: None,
    })));
    assert_eq!(console.page(), None);
    Ok(())
}

#[test]
fn the_pictures_follow_the_drives() -> TestResult {
    let mut console = Console::new(3)?;
    console.open_cover();
    let plugged = console.input(Input::Drives(vec![usb(1)]));
    let look = console.look(&plugged)?;
    console.cover(Report::Found(look, vec![PICTURE.into()]));
    console.cover(Report::Looked(look));
    console.press(Action::Right);
    console.input(Input::Drives(Vec::new()));
    assert_eq!(console.shell.no_pictures(), Some(NoPictures::NoDrive));
    assert_eq!(console.page(), Some(GamePage::Cover(0)));
    console.cover(Report::Found(look, vec![PICTURE.into()]));
    assert_eq!(
        console.shell.covers_to_choose(0).len(),
        1,
        "the look before is over"
    );
    let again = console.input(Input::Drives(vec![usb(1)]));
    let look = console.look(&again)?;
    console.cover(Report::Looked(look));
    assert_eq!(console.shell.no_pictures(), Some(NoPictures::NoneOnDrive));
    Ok(())
}

#[test]
fn the_focused_picture_keeps_the_focus_when_another_drive_comes_or_goes() -> TestResult {
    let mut console = Console::new(3)?;
    console.input(Input::Drives(vec![usb(1), usb(2)]));
    let opened = console.open_cover();
    let look = console.look(&opened)?;
    let other = PathBuf::from("/run/media/2/Other.png");
    console.cover(Report::Found(look, vec![PICTURE.into(), other.clone()]));
    console.press(Action::Right);
    console.press(Action::Right);
    assert_eq!(console.page(), Some(GamePage::Cover(2)));
    let unplugged = console.input(Input::Drives(vec![usb(2)]));
    let look = console.look(&unplugged)?;
    assert_eq!(console.page(), Some(GamePage::Cover(1)));
    console.cover(Report::Found(look, vec![other]));
    assert_eq!(console.shell.covers_to_choose(0).len(), 2);
    Ok(())
}

#[test]
fn a_cover_that_cannot_be_kept_is_told() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    console.cover(Report::Chosen(game, None));
    assert_eq!(console.kinds(), [NoticeKind::CoverNotChanged]);
    Ok(())
}

#[test]
fn a_choice_that_lands_late_leaves_the_focus_on_its_picture() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    console.input(Input::Drives(vec![usb(1)]));
    let opened = console.open_cover();
    let look = console.look(&opened)?;
    console.cover(Report::Found(look, vec![PICTURE.into()]));
    console.press(Action::Right);
    let changed = console.with_cover(Some("chosen.png"))?;
    console.cover(Report::Chosen(game, Some(changed)));
    assert_eq!(console.page(), Some(GamePage::Cover(2)));
    Ok(())
}

#[test]
fn a_press_as_the_pictures_go_does_not_take_the_original() -> TestResult {
    let mut console = Console::new(3)?;
    let game = console.id_of_first()?;
    let changed = console.with_cover(Some("chosen.png"))?;
    console.cover(Report::Chosen(game, Some(changed)));
    console.input(Input::Drives(vec![usb(1)]));
    let opened = console.open_cover();
    let look = console.look(&opened)?;
    console.settle();
    console.cover(Report::Looked(look));
    assert_eq!(console.shell.no_pictures(), Some(NoPictures::NoneOnDrive));
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(console.page(), Some(GamePage::Cover(1)));
    Ok(())
}
