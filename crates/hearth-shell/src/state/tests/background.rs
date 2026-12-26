//! An app that goes on behind other programs
//! (`docs/adr/0062-music-behind-a-game.md`).

use hearth_games::MediaState;

use super::*;
use crate::library::tests::library_with_music;

const GAME: usize = 0;
const OTHER_GAME: usize = 1;
const FILM: usize = 2;
const MUSIC: usize = 3;
const OTHER_MUSIC: usize = 4;
const MUSIC_UNIT: &str = "hearth-game-background-1.service";
const OTHER_MUSIC_UNIT: &str = "hearth-game-background-2.service";
const PAUSE: Effect = Effect::Media(MediaOrder::Pause);

fn on_app(effect: Effect) -> Effect {
    Effect::Background(Box::new(effect))
}

fn follow(level: u8) -> Effect {
    Effect::FollowMusic(Some(MusicSound {
        unit: MUSIC_UNIT.into(),
        level,
    }))
}

fn told(state: MediaState) -> Input {
    Input::Media(MediaStatus {
        controllable: true,
        state,
        title: "A song".into(),
        artist: "Somebody".into(),
        cover_revision: 1,
    })
}

fn behind(report: Input) -> Input {
    Input::Background(Box::new(report))
}

impl Console {
    fn with_music(profiles: usize) -> Result<Self, InvalidGameId> {
        let library = library_with_music(40, &[MUSIC, OTHER_MUSIC], Some(FILM))?;
        let shell = Shell::new(attended());
        Ok(Self::with(ready(shell, library, players(profiles))))
    }

    /// A on the tile of `title`, on home.
    fn choose_title(&mut self, title: usize) -> Vec<Effect> {
        self.press(Action::Guide);
        let recent = self.shell.recent();
        let place = recent.games().iter().position(|&game| game == title);
        let place = place.unwrap_or_else(|| panic!("{title} is not in the row"));
        let focused = self.shell.home.recent_focus;
        self.presses(Action::Left, focused.saturating_sub(place));
        self.presses(Action::Right, place.saturating_sub(focused));
        self.press(Action::Accept)
    }

    /// The unit that starts shows its window.
    fn shows(&mut self, title: usize, unit: &str) {
        let started = Input::GameStarted {
            instance: unit.into(),
        };
        self.input(if [MUSIC, OTHER_MUSIC].contains(&title) {
            behind(started)
        } else {
            started
        });
        self.input(Input::GameMapped(unit.into()));
        self.input(Input::Foreground(Some(unit.into())));
        assert_eq!(self.screen(), &Screen::Playing);
        assert_eq!(self.shell.session_game(), Some(title));
    }

    fn opens(&mut self, title: usize, unit: &str) {
        let effects = self.choose_title(title);
        let start = Effect::StartGame { game: title };
        assert!(
            effects.contains(&start) || effects.contains(&on_app(start)),
            "{effects:?}"
        );
        self.shows(title, unit);
    }

    /// HOME over what shows, until home is in front.
    fn leaves(&mut self) -> Vec<Effect> {
        let effects = self.press(Action::Guide);
        self.input(Input::Foreground(None));
        effects
    }

    fn plays_music(&mut self) {
        self.opens(MUSIC, MUSIC_UNIT);
        self.input(told(MediaState::Playing));
        self.input(Input::MusicHeard(true));
    }

    fn opens_quick_access(&mut self, entry: MenuEntry) {
        self.press(Action::Quick);
        self.focus_entry(entry);
    }

    fn playing(&self) -> Option<bool> {
        self.shell.music().map(|music| music.playing)
    }
}

/// Music plays behind home.
fn with_music_behind() -> Result<Console, InvalidGameId> {
    let mut console = Console::with_music(1)?;
    console.plays_music();
    console.leaves();
    Ok(console)
}

/// Music plays behind [`GAME`], which is in front.
fn with_music_behind_a_game() -> Result<Console, InvalidGameId> {
    let mut console = with_music_behind()?;
    console.opens(GAME, UNIT);
    Ok(console)
}

#[test]
fn home_hides_an_app_whose_music_plays_and_pauses_it_otherwise() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.plays_music();
    assert_eq!(console.leaves(), [Effect::InFront(false), Effect::ShowHome]);
    assert_eq!(console.playing(), Some(true));
    assert_eq!(console.shell.suspended_game(), None, "no game is open");
    assert!(console.shell.is_suspended(MUSIC));

    assert_eq!(
        console.press(Action::Accept),
        [Effect::ShowGame {
            instance: MUSIC_UNIT.into()
        }]
    );
    assert_eq!(
        console.input(Input::Foreground(Some(MUSIC_UNIT.into()))),
        [Effect::InFront(true)]
    );
    assert_eq!(console.shell.music(), None, "it has its own controls");

    console.input(told(MediaState::Paused));
    assert_eq!(
        console.leaves(),
        [
            Effect::InFront(false),
            on_app(Effect::PauseGame),
            Effect::ShowHome
        ]
    );
    assert_eq!(console.playing(), Some(false));
    console.press(Action::Accept);
    assert_eq!(
        console.input(Input::Foreground(Some(MUSIC_UNIT.into()))),
        [on_app(Effect::ResumeGame), Effect::InFront(true)]
    );
    Ok(())
}

#[test]
fn an_app_that_takes_no_orders_is_paused_by_home() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.opens(MUSIC, MUSIC_UNIT);
    console.input(Input::Media(MediaStatus {
        state: MediaState::Playing,
        ..MediaStatus::default()
    }));
    console.input(Input::MusicHeard(true));
    assert_eq!(
        console.leaves(),
        [on_app(Effect::PauseGame), Effect::ShowHome]
    );
    console.press(Action::Quick);
    let entries = console.shell.menu_entries();
    assert!(!entries.contains(&MenuEntry::Music), "{entries:?}");
    assert!(entries.contains(&MenuEntry::CloseMusic), "{entries:?}");
    Ok(())
}

#[test]
fn an_app_that_keeps_the_controllers_is_frozen_behind() -> TestResult {
    let mut console = with_music_behind()?;
    assert_eq!(
        console.input(Input::StaysInFront),
        [PAUSE, on_app(Effect::PauseGame)]
    );
    assert_eq!(console.playing(), Some(false));
    console.opens_quick_access(MenuEntry::Music);
    assert_eq!(
        console.press(Action::Accept),
        [
            Effect::InFront(false),
            on_app(Effect::ResumeGame),
            Effect::Media(MediaOrder::Play)
        ],
        "asked again before it wakes"
    );
    Ok(())
}

#[test]
fn an_app_told_late_that_it_stays_in_front_comes_back_with_its_controllers() -> TestResult {
    let mut console = with_music_behind()?;
    console.press(Action::Accept);
    console.input(Input::Foreground(Some(MUSIC_UNIT.into())));
    assert_eq!(console.leaves(), [Effect::InFront(false), Effect::ShowHome]);

    // The answer to the first HOME; the app took the second one.
    assert_eq!(
        console.input(Input::StaysInFront),
        [PAUSE, on_app(Effect::PauseGame)]
    );
    console.press(Action::Accept);
    assert_eq!(
        console.input(Input::Foreground(Some(MUSIC_UNIT.into()))),
        [on_app(Effect::ResumeGame), Effect::InFront(true)]
    );
    Ok(())
}

#[test]
fn the_app_opens_beside_a_paused_game_and_the_game_goes_on_over_it() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.opens(GAME, UNIT);
    assert_eq!(console.leaves(), [Effect::PauseGame, Effect::ShowHome]);
    console.plays_music();
    assert!(console.shell.is_suspended(GAME));

    console.leaves();
    assert_eq!(console.shell.suspended_game(), Some(GAME));
    assert_eq!(console.shell.recent().games()[..2], [GAME, MUSIC]);
    console.press(Action::Accept);
    assert_eq!(
        console.input(Input::Foreground(Some(UNIT.into()))),
        [Effect::ResumeGame]
    );
    assert_eq!(console.playing(), Some(true));

    assert_eq!(console.leaves(), [Effect::PauseGame, Effect::ShowHome]);
    assert_eq!(console.playing(), Some(true), "it goes on");
    Ok(())
}

#[test]
fn what_becomes_of_the_game_beside_the_app_leaves_the_app_in_front() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.opens(GAME, UNIT);
    console.leaves();
    console.plays_music();
    let length = Duration::from_secs(60);
    console.input(Input::SessionLength {
        length,
        unrecorded: length,
    });
    console.input(Input::SaveError(Some(SaveError::Failed)));
    assert_eq!(console.shell.session_length(), Duration::ZERO);
    assert_eq!(console.shell.save_error(), None);

    console.input(Input::GameExited(Exit::Crashed(Termination::Status(1))));
    assert_eq!(console.screen(), &Screen::Playing);
    assert_eq!(console.shell.session_game(), Some(MUSIC));
    assert!(!console.shell.is_suspended(GAME));
    assert!(
        console
            .notices()
            .contains(&(NoticeKind::CrashedUnsaved, GAME)),
        "{:?}",
        console.notices()
    );
    Ok(())
}

#[test]
fn another_such_app_takes_the_place_of_the_first_without_a_question() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.leaves();
    assert_eq!(
        console.choose_title(OTHER_MUSIC),
        [on_app(Effect::StopGame)]
    );
    assert_eq!(
        console.input(behind(Input::GameExited(Exit::Normal))),
        [
            on_app(Effect::StartGame { game: OTHER_MUSIC }),
            Effect::FollowMusic(None)
        ]
    );
    console.shows(OTHER_MUSIC, OTHER_MUSIC_UNIT);
    assert!(console.shell.is_suspended(GAME));
    console.leaves();

    assert_eq!(console.choose_title(OTHER_GAME), [], "for a game, it asks");
    let asks = Confirm::Switch { to: OTHER_GAME };
    assert!(matches!(
        console.screen(),
        Screen::Home { dialog: Some(dialog), .. } if dialog.confirm == asks
    ));
    assert_eq!(console.shell.closed_by(asks), [GAME]);
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), [Effect::StopGame]);
    assert_eq!(
        console.end(Exit::Normal),
        [Effect::StartGame { game: OTHER_GAME }]
    );
    assert!(console.shell.is_suspended(OTHER_MUSIC));
    Ok(())
}

#[test]
fn a_launch_of_the_app_given_up_leaves_the_paused_game() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.opens(GAME, UNIT);
    console.leaves();
    console.choose_title(MUSIC);
    console.wait(SPINNER_AFTER_MS);
    assert_eq!(console.press(Action::Back), [on_app(Effect::StopGame)]);
    assert_eq!(console.shell.suspended_game(), Some(GAME));
    assert_eq!(console.input(behind(Input::GameStartFailed(None))), []);
    assert_eq!(console.shell.blocked_by(), Some((GAME, false)));
    assert_eq!(console.notices(), []);
    Ok(())
}

#[test]
fn music_that_stopped_freezes_the_app_after_a_while() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.input(Input::MusicHeard(false));
    assert_eq!(console.wait(QUIET_MS - 1), [], "between two songs");
    console.input(Input::MusicHeard(true));
    assert_eq!(console.wait(10 * QUIET_MS), []);

    console.input(Input::MusicHeard(false));
    assert_eq!(
        console.wait(QUIET_MS),
        [PAUSE, on_app(Effect::PauseGame)],
        "it says that it plays, in silence"
    );
    assert_eq!(console.playing(), Some(false));

    let mut console = with_music_behind_a_game()?;
    console.opens_quick_access(MenuEntry::Music);
    assert_eq!(console.press(Action::Accept), [PAUSE]);
    console.input(told(MediaState::Paused));
    assert_eq!(console.wait(QUIET_MS - 1), []);
    assert_eq!(console.wait(1), [on_app(Effect::PauseGame)]);
    assert_eq!(console.wait(10 * QUIET_MS), []);
    Ok(())
}

#[test]
fn quick_access_controls_the_music_over_a_game() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.opens_quick_access(MenuEntry::Music);
    assert_eq!(
        console.shell.menu_entries(),
        [
            MenuEntry::Volume,
            MenuEntry::Music,
            MenuEntry::MusicLevel,
            MenuEntry::CloseMusic,
            MenuEntry::CloseGame,
            MenuEntry::Sleep,
            MenuEntry::Power,
        ]
    );
    assert_eq!(console.press(Action::Accept), [PAUSE]);
    console.input(told(MediaState::Paused));
    let asks = |order| [Effect::InFront(false), Effect::Media(order)];
    assert_eq!(console.press(Action::Accept), asks(MediaOrder::Play));
    console.input(told(MediaState::Playing));
    assert_eq!(console.press(Action::Right), asks(MediaOrder::Next));
    assert_eq!(console.press(Action::Left), asks(MediaOrder::Previous));
    console.input(Input::Pressed(Action::Right));
    assert_eq!(console.wait(3000), [], "one press changes one song");
    console.input(Input::Released(Action::Right));

    // Frozen, it wakes for what is asked.
    console.press(Action::Accept);
    console.input(told(MediaState::Paused));
    console.wait(QUIET_MS);
    assert_eq!(
        console.press(Action::Right),
        [
            Effect::InFront(false),
            on_app(Effect::ResumeGame),
            Effect::Media(MediaOrder::Next)
        ]
    );
    assert_eq!(console.shell.suspended_game(), Some(GAME));
    Ok(())
}

#[test]
fn the_music_has_a_level_that_the_shell_keeps() -> TestResult {
    let mut console = with_music_behind()?;
    console.opens_quick_access(MenuEntry::MusicLevel);
    assert_eq!(
        console.press(Action::Right),
        [Effect::Boundary(Some(Direction::Right))]
    );
    assert_eq!(
        console.press(Action::Left),
        [Effect::StoreSettings, follow(95)]
    );
    for _ in 0..19 {
        console.press(Action::Left);
    }
    assert_eq!(console.shell.preferences().music_level, 0);
    assert_eq!(
        console.press(Action::Left),
        [Effect::Boundary(Some(Direction::Left))]
    );
    console.press(Action::Right);

    // The next one takes it from its start.
    console.press(Action::Quick);
    console.input(behind(Input::GameExited(Exit::Normal)));
    console.wait(ACCEPT_SWALLOW_MS);
    console.choose_title(MUSIC);
    let started = Input::GameStarted {
        instance: MUSIC_UNIT.into(),
    };
    let effects = console.input(behind(started));
    assert_eq!(effects.last(), Some(&follow(5)), "{effects:?}");
    Ok(())
}

#[test]
fn quick_access_closes_the_app_and_stays() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.opens_quick_access(MenuEntry::CloseMusic);
    console.press(Action::Accept);
    assert_eq!(console.shell.closed_by(Confirm::CloseMusic), [MUSIC]);
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), [on_app(Effect::StopGame)]);
    assert_eq!(console.screen(), &Screen::MENU_OVER_GAME);
    assert_eq!(console.shell.music(), None);
    assert_eq!(console.shell.menu_entry(), Some(MenuEntry::Volume));
    assert_eq!(
        console.input(behind(Input::GameExited(Exit::Normal))),
        [Effect::FollowMusic(None)]
    );
    assert_eq!(console.shell.suspended_game(), Some(GAME));
    console.press(Action::Quick);
    console.leaves();
    assert_eq!(console.notices(), [], "the player closed it");
    Ok(())
}

#[test]
fn the_options_panel_closes_the_app() -> TestResult {
    let mut console = with_music_behind()?;
    console.press(Action::Option);
    console.focus_option(GameOption::Close);
    console.press(Action::Accept);
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), [on_app(Effect::StopGame)]);
    assert_eq!(console.screen(), &Screen::HOME);
    Ok(())
}

#[test]
fn an_app_that_does_not_stop_is_killed() -> TestResult {
    let mut console = with_music_behind()?;
    console.press(Action::Quick);
    console.choose(MenuEntry::CloseMusic);
    console.press(Action::Right);
    console.press(Action::Accept);
    assert_eq!(
        console.input(behind(Input::GameStopFailed)),
        [on_app(Effect::KillGame)]
    );
    Ok(())
}

#[test]
fn music_stops_for_a_film() -> TestResult {
    let mut console = with_music_behind()?;
    console.opens(FILM, UNIT);
    assert_eq!(console.playing(), Some(true), "its menus are silent");
    assert_eq!(
        console.input(Input::AppPlays(true)),
        [PAUSE, on_app(Effect::PauseGame)]
    );
    console.opens_quick_access(MenuEntry::Music);
    assert_eq!(console.press(Action::Accept), [Effect::Boundary(None)]);
    console.press(Action::Quick);
    assert_eq!(console.input(Input::AppPlays(false)), []);
    assert_eq!(console.playing(), Some(false), "not again by itself");
    Ok(())
}

#[test]
fn another_player_closes_both_programs() -> TestResult {
    let mut console = Console::with_music(2)?;
    let other = profile(1).id;
    console.choose_title(MUSIC);
    console.press(Action::Accept);
    console.shows(MUSIC, MUSIC_UNIT);
    console.input(told(MediaState::Playing));
    console.input(Input::MusicHeard(true));
    console.leaves();
    console.choose_title(GAME);
    assert_eq!(
        console.press(Action::Accept),
        [Effect::StartGame { game: GAME }],
        "the same player keeps the music"
    );
    console.shows(GAME, UNIT);
    console.leaves();

    let asks = Confirm::SwitchProfile { to: other };
    assert_eq!(console.shell.closed_by(asks), [GAME, MUSIC]);
    console.choose_title(OTHER_GAME);
    console.press(Action::Right);
    assert_eq!(console.press(Action::Accept), []);
    let asks = Confirm::Switch { to: OTHER_GAME };
    assert_eq!(console.shell.closed_by(asks), [GAME, MUSIC]);
    console.press(Action::Right);
    assert_eq!(
        console.press(Action::Accept),
        [Effect::StopGame, on_app(Effect::StopGame)]
    );
    assert_eq!(console.end(Exit::Normal), [], "the app is still open");
    assert_eq!(
        console.input(behind(Input::GameExited(Exit::Normal))),
        [
            Effect::Profile(crate::profiles::Request::MakeCurrent(other)),
            Effect::FollowMusic(None)
        ]
    );
    Ok(())
}

#[test]
fn music_holds_back_the_sleep_but_not_the_screen() -> TestResult {
    const HOUR_MS: u64 = 60 * 60 * 1000;
    let library = library_with_music(40, &[MUSIC, OTHER_MUSIC], Some(FILM))?;
    let mut settings = attended();
    settings.preferences.screen_off = ScreenOff::FiveMinutes;
    settings.preferences.sleep_after = SleepAfter::TenMinutes;
    settings.preferences.sleep_after_on_tv = SleepAfterOnTv::OneHour;
    let sleeps = Effect::Request(PowerRequest::Sleep);
    let start = || -> Result<Console, InvalidGameId> {
        let shell = ready(Shell::new(settings.clone()), library.clone(), players(1));
        let mut console = Console::with(shell);
        console.plays_music();
        console.leaves();
        Ok(console)
    };

    let mut console = start()?;
    assert_eq!(console.wait(2 * HOUR_MS), []);
    assert_eq!(console.shell.idle.light, Light::Off);
    console.input(told(MediaState::Paused));
    let delay = console.wait(HOUR_MS - 1);
    assert_eq!(delay, [on_app(Effect::PauseGame)], "the whole delay anew");
    assert_eq!(console.wait(1), std::slice::from_ref(&sleeps));

    let mut console = start()?;
    assert_eq!(console.wait(4 * HOUR_MS - 1), []);
    assert_eq!(console.wait(1), [sleeps], "four hours at most");
    Ok(())
}

#[test]
fn music_stays_paused_after_a_sleep() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    let effects = console.input(Input::GoingToSleep);
    assert_eq!(
        effects[..3],
        [Effect::PauseGame, PAUSE, on_app(Effect::PauseGame)],
        "{effects:?}"
    );
    assert!(effects.contains(&Effect::ReleaseInhibitor));
    let effects = console.input(Input::Woke);
    assert!(effects.contains(&Effect::ResumeGame), "{effects:?}");
    assert!(!effects.contains(&on_app(Effect::ResumeGame)));
    assert_eq!(console.playing(), Some(false));

    // In front, the app is back, and silent.
    let mut console = Console::with_music(1)?;
    console.plays_music();
    let effects = console.input(Input::GoingToSleep);
    assert_eq!(effects[..2], [PAUSE, on_app(Effect::PauseGame)]);
    let effects = console.input(Input::Woke);
    assert!(effects.contains(&on_app(Effect::ResumeGame)), "{effects:?}");
    Ok(())
}

#[test]
fn power_off_closes_both_programs() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    let effects = console.input(Input::ShuttingDown);
    assert_eq!(
        effects[..3],
        [Effect::PauseGame, PAUSE, on_app(Effect::PauseGame)],
        "{effects:?}"
    );
    let mut effects = console.input(Input::Foreground(None));
    effects.extend(console.wait(SCENE_WAIT_MS));
    assert_eq!(
        effects,
        [
            Effect::StopGame,
            on_app(Effect::StopGame),
            Effect::ReleaseInhibitor
        ]
    );
    Ok(())
}

#[test]
fn home_tells_that_the_music_stopped_and_the_game_does_not() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.press(Action::Quick);
    assert_eq!(
        console.input(behind(Input::GameExited(Exit::Normal))),
        [Effect::FollowMusic(None)]
    );
    assert!(!console.shell.menu_entries().contains(&MenuEntry::Music));
    console.press(Action::Quick);
    assert_eq!(console.screen(), &Screen::Playing);
    assert_eq!(console.notices(), []);
    console.leaves();
    assert_eq!(console.notices(), [(NoticeKind::MusicStopped, MUSIC)]);

    let mut console = with_music_behind()?;
    console.input(behind(Input::GameExited(Exit::Crashed(
        Termination::Status(1),
    ))));
    assert_eq!(console.notices(), [(NoticeKind::Crashed, MUSIC)]);
    Ok(())
}

#[test]
fn an_app_whose_window_went_is_stopped_behind_the_game() -> TestResult {
    let mut console = with_music_behind_a_game()?;
    console.input(Input::GameGone(MUSIC_UNIT.into()));
    assert_eq!(console.shell.music(), None);
    assert_eq!(console.screen(), &Screen::Playing);
    assert_eq!(console.wait(GONE_GRACE_MS), [on_app(Effect::StopGame)]);

    let mut console = with_music_behind_a_game()?;
    assert_eq!(
        console.input(behind(Input::GameEffectFailed)),
        [on_app(Effect::StopGame)]
    );
    assert_eq!(console.screen(), &Screen::Playing);
    console.input(behind(Input::GameExited(Exit::Normal)));
    console.leaves();
    assert_eq!(console.notices(), [(NoticeKind::Unresponsive, MUSIC)]);
    Ok(())
}

fn left(game: usize, instance: &str, paused: bool) -> Option<RecoveredGame> {
    Some(RecoveredGame {
        game,
        instance: instance.into(),
        paused,
        ending: false,
    })
}

/// A new shell, whose predecessor left both programs.
fn restarted(
    in_front: Option<&str>,
    game_paused: bool,
    app_paused: bool,
) -> Result<(Console, Vec<Effect>), InvalidGameId> {
    let library = library_with_music(40, &[MUSIC, OTHER_MUSIC], Some(FILM))?;
    let mut console = Console {
        shell: ready(Shell::new(attended()), library, players(1)),
        now: 0,
        shown: None,
        sessions: 0,
        milestones: Vec::new(),
        lights: Vec::new(),
    };
    console.input(Input::GameMapped(UNIT.into()));
    console.input(Input::GameMapped(MUSIC_UNIT.into()));
    console.input(Input::Foreground(in_front.map(str::to_owned)));
    let mut effects = console.input(behind(Input::Recovered(left(
        MUSIC, MUSIC_UNIT, app_paused,
    ))));
    console.input(told(MediaState::Playing));
    effects.extend(console.input(Input::Recovered(left(GAME, UNIT, game_paused))));
    Ok((console, effects))
}

#[test]
fn a_restarted_shell_adopts_a_game_and_the_app_behind_it() -> TestResult {
    let (console, effects) = restarted(Some(UNIT), false, false)?;
    assert_eq!(
        effects,
        [
            on_app(Effect::GameShown),
            Effect::InFront(false),
            Effect::GameShown,
            follow(100)
        ]
    );
    assert_eq!(console.screen(), &Screen::Playing);
    assert_eq!(console.shell.session_game(), Some(GAME));
    assert_eq!(console.playing(), Some(true));

    let (console, effects) = restarted(Some(MUSIC_UNIT), true, false)?;
    assert_eq!(
        effects,
        [
            Effect::GameShown,
            on_app(Effect::GameShown),
            Effect::InFront(true),
            follow(100)
        ]
    );
    assert_eq!(console.shell.session_game(), Some(MUSIC));
    assert!(console.shell.is_suspended(GAME));

    let (mut console, effects) = restarted(None, true, true)?;
    assert_eq!(
        effects,
        [Effect::GameShown, on_app(Effect::GameShown), follow(100)]
    );
    assert_eq!(console.screen(), &Screen::HOME);
    assert_eq!(console.shell.recent().games()[..2], [GAME, MUSIC]);
    console.wait(ACCEPT_SWALLOW_MS);
    console.opens_quick_access(MenuEntry::Music);
    assert_eq!(
        console.press(Action::Accept),
        [
            Effect::InFront(false),
            on_app(Effect::ResumeGame),
            Effect::Media(MediaOrder::Play)
        ]
    );
    Ok(())
}

#[test]
fn a_frozen_app_that_a_restarted_shell_adopts_opens_with_its_controllers() -> TestResult {
    for in_front in [None, Some(UNIT)] {
        let (mut console, _) = restarted(in_front, in_front.is_none(), true)?;
        console.wait(ACCEPT_SWALLOW_MS);
        console.leaves();
        console.choose_title(MUSIC);
        assert_eq!(
            console.input(Input::Foreground(Some(MUSIC_UNIT.into()))),
            [on_app(Effect::ResumeGame), Effect::InFront(true)]
        );
    }
    Ok(())
}

#[test]
fn an_app_that_ends_before_it_is_adopted_is_forgotten() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.shell.recovering = true;
    console.shell.foreground = None;
    console.input(behind(Input::Recovered(left(MUSIC, MUSIC_UNIT, false))));
    console.input(Input::Recovered(None));
    assert!(console.shell.recovering);
    console.input(behind(Input::GameExited(Exit::Normal)));
    assert!(!console.shell.recovering);
    console.input(Input::Foreground(None));
    assert_eq!(console.shell.blocked_by(), None);
    Ok(())
}

#[test]
fn an_app_on_a_drive_that_goes_ends_without_leaving_the_game() -> TestResult {
    let mut console = Console::with_music(1)?;
    console.connect_drive(true)?;
    console.shell.library.update(&Game {
        background: true,
        program: Some(hearth_recipe::Kind::App),
        ..on_drive(MUSIC, DRIVE, true)?
    });
    console.plays_music();
    console.leaves();
    console.opens(GAME, UNIT);
    let effects = console.disconnect_drive();
    assert!(effects.contains(&on_app(Effect::StopGame)), "{effects:?}");
    assert!(!effects.contains(&Effect::StopGame), "{effects:?}");
    assert!(!effects.contains(&Effect::ShowHome), "{effects:?}");
    console.input(behind(Input::GameExited(Exit::Normal)));
    assert_eq!(console.screen(), &Screen::Playing);
    console.leaves();
    assert_eq!(console.notices(), [(NoticeKind::DriveRemovedInGame, MUSIC)]);
    Ok(())
}
