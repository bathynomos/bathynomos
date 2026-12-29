//! The choice of who plays as the console starts and wakes.

use super::*;

impl Console {
    /// A console just turned on, the first of `profiles` profiles current.
    fn turned_on(settings: Settings, profiles: Vec<Profile>) -> Result<Self, InvalidGameId> {
        let mut shell = Shell::new(settings);
        shell.handle(0, Input::PoweredOn);
        Ok(Self::with(ready(shell, library(20)?, profiles)))
    }

    fn sleep_and_wake(&mut self) {
        self.input(Input::GoingToSleep);
        self.input(Input::Woke);
        self.wait(WAKE_SWALLOW_MS);
        self.settle();
    }

    /// The place of the focused profile while the console asks who plays.
    fn asked(&self) -> Option<usize> {
        let profiles = self.shell.profiles();
        let asks = *self.screen() == super::profiles() && profiles.place() == ProfilesPlace::Start;
        asks.then(|| profiles.focus())
    }
}

#[test]
fn a_console_turned_on_asks_who_plays_with_several_profiles_only() -> TestResult {
    let mut console = Console::turned_on(attended(), players(3))?;
    assert_eq!(console.asked(), Some(0), "the last one who played");
    assert_eq!(console.press(Action::Accept), []);
    assert_eq!(*console.screen(), home());

    let alone = Console::turned_on(attended(), players(1))?;
    assert_eq!(*alone.screen(), home());

    let mut settings = attended();
    settings.preferences.profile_at_start = false;
    let quiet = Console::turned_on(settings, players(3))?;
    assert_eq!(*quiet.screen(), home());

    let restarted = Console::with_profiles(20, 3)?;
    assert_eq!(*restarted.screen(), home(), "only the shell started again");
    Ok(())
}

#[test]
fn the_profile_chosen_at_start_plays_without_being_asked_again() -> TestResult {
    let mut console = Console::turned_on(attended(), players(3))?;
    assert_eq!(console.choose_after(2), [make_current(2)]);
    assert_eq!(console.asked(), Some(2), "until the library answers");
    console.made_current(2, &[4])?;
    assert_eq!(*console.screen(), home());
    assert_eq!(console.current(), 2);
    console.settle();
    let game = console.recent()[0];
    assert_eq!(game, 4, "the last game of who plays");
    assert_eq!(console.press(Action::Accept), [Effect::StartGame { game }]);
    assert_eq!(console.shell.who_plays(), None);
    Ok(())
}

#[test]
fn a_profile_that_cannot_be_made_current_at_start_can_be_chosen_again() -> TestResult {
    let mut console = Console::turned_on(attended(), players(2))?;
    console.choose_after(1);
    let request = ProfileRequest::MakeCurrent(profile(1).id);
    console.profiles(ProfileReport::Failed(request));
    assert_eq!(console.asked(), Some(1));
    assert_eq!(console.current(), 0);
    console.settle();
    assert_eq!(console.press(Action::Accept), [make_current(1)]);
    Ok(())
}

#[test]
fn nothing_but_a_choice_leaves_the_question_at_start() -> TestResult {
    let mut console = Console::turned_on(attended(), players(2))?;
    assert_eq!(console.press(Action::Back), [Effect::Boundary(None)]);
    console.press(Action::Guide);
    assert_eq!(console.asked(), Some(0));
    for action in [Action::Action, Action::Option] {
        console.press(action);
        assert_eq!(console.asked(), Some(0), "{action:?}: no page opens");
    }
    console.presses(Action::Right, 3);
    assert_eq!(console.asked(), Some(1), "no tile adds a profile");

    console.press(Action::Quick);
    assert_eq!(console.press(Action::Guide), []);
    assert!(matches!(console.screen(), Screen::QuickAccess { .. }));
    console.press(Action::Quick);
    assert_eq!(console.asked(), Some(1));
    Ok(())
}

#[test]
fn the_question_at_start_takes_the_theme_of_the_focused_profile() -> TestResult {
    let mut listed = players(2);
    THEMES[2].name.clone_into(&mut listed[1].theme);
    let mut console = Console::turned_on(attended(), listed)?;
    assert_eq!(console.shell.theme(), 0);
    console.press(Action::Right);
    assert_eq!(console.shell.theme(), 2);
    console.press(Action::Left);
    console.press(Action::Accept);
    assert_eq!((console.screen(), console.shell.theme()), (&home(), 0));
    Ok(())
}

#[test]
fn a_wake_asks_who_plays_unless_a_game_is_open() -> TestResult {
    let mut console = Console::with_profiles(20, 2)?;
    console.open_settings();
    console.sleep_and_wake();
    assert_eq!(console.asked(), Some(0));
    console.sleep_and_wake();
    assert_eq!(console.asked(), Some(0), "still unanswered");
    console.press(Action::Accept);
    assert_eq!(*console.screen(), home());

    console.play(1, UNIT);
    console.sleep_and_wake();
    assert_eq!(*console.screen(), Screen::Playing);
    console.press(Action::Guide);
    console.input(Input::Foreground(None));
    console.sleep_and_wake();
    assert_eq!(*console.screen(), home());
    assert_eq!(console.shell.suspended_game(), Some(1));

    console.input(Input::GoingToSleep);
    console.exit(Exit::Normal, UNIT);
    console.input(Input::Woke);
    assert_eq!(console.asked(), Some(0), "it ended meanwhile");
    Ok(())
}

#[test]
fn a_sleep_that_the_kernel_refuses_asks_nothing() -> TestResult {
    let mut console = Console::with_profiles(20, 2)?;
    console.input(Input::GoingToSleep);
    console.input(Input::StayedAwake);
    assert_eq!(*console.screen(), home());
    Ok(())
}

#[test]
fn a_shutdown_given_up_asks_who_plays_again() -> TestResult {
    let mut console = Console::turned_on(attended(), players(2))?;
    console.input(Input::ShuttingDown);
    console.input(Input::ShutdownCancelled);
    assert_eq!(console.asked(), Some(0));
    Ok(())
}

#[test]
fn a_finger_chooses_who_plays_at_start() -> TestResult {
    let mut console = Console::turned_on(attended(), players(3))?;
    console.input(Input::TouchScreen(true));
    assert_eq!(console.tap(List::WhoPlays, 3), [], "no such profile");
    assert_eq!(console.asked(), Some(0));
    assert_eq!(console.tap(List::WhoPlays, 1), [make_current(1)]);
    console.made_current(1, &[])?;
    assert_eq!(*console.screen(), home());
    Ok(())
}

#[test]
fn quick_access_leads_nowhere_before_the_question_has_its_answer() -> ImportResult {
    let mut console = Console::turned_on(attended(), players(2))?;
    let transfers = transfers::tests::asked(&[bathynomos_library::Carrier::Network])?;
    console.input(Input::Transfers(transfers));
    let offered = |console: &Console| console.shell.menu_entries().contains(&MenuEntry::Downloads);
    console.press(Action::Quick);
    assert!(!offered(&console));
    console.press(Action::Quick);
    console.press(Action::Accept);
    console.press(Action::Quick);
    assert!(offered(&console));
    Ok(())
}

#[test]
fn a_controller_that_goes_under_the_question_is_missed_as_on_home() -> TestResult {
    let mut console = Console::turned_on(attended(), players(2))?;
    console.input(Input::TouchScreen(true));
    console.connect(1, None);
    console.unplug_keyboard();
    assert!(console.shell.no_controller().is_none());
    console.disconnect(1);
    assert!(console.shell.no_controller().is_some());
    console.tap_no_controller();
    assert!(console.shell.no_controller().is_none());
    assert_eq!(console.asked(), Some(0));
    Ok(())
}
