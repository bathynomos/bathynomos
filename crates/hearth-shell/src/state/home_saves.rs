//! The save that a game goes on from, when the player plays it on several consoles: a start
//! waits for a newer one on its way, and asks which one to take when none is the newer
//! (`docs/design/experience.md`, "Start a game").

use hearth_games::{GameId, ProfileId};
use hearth_library::{ChosenSave, DifferentSaves};

use super::{Confirm, Dialog, Effect, MenuOver, NoticeKind, Screen, Shell, Sleep, Subject};
use crate::home_devices::{Command, HomeSave, SaveState};

/// How long a start waits to hear of the saves of the other devices. The game then starts with
/// the one that is here.
pub const SAVE_ANSWER_WAIT_MS: u64 = 3000;

/// The most saves that a dialog lists; as many can wait for a choice.
pub const MAX_SAVES: u8 = 64;

/// The saves of a game of which none is the newer. The player chooses one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SavesToChoose {
    /// That of the console, then that of the store of the game.
    Store(DifferentSaves),
    /// Those of the devices of the player.
    Home(Vec<HomeSave>),
}

impl SavesToChoose {
    fn count(&self) -> u8 {
        match self {
            Self::Store(_) => 2,
            Self::Home(saves) => {
                u8::try_from(saves.len()).map_or(MAX_SAVES, |count| count.min(MAX_SAVES))
            }
        }
    }
}

/// What the starts and the resumes of games know of saves.
#[derive(Debug, Clone, Default)]
pub(super) struct HomeSaves {
    awaited: Option<AwaitedSave>,
    /// Those of the last question.
    to_choose: Option<SavesToChoose>,
    further: Option<WentFurther>,
}

/// The launch that waits to know its save. No unit runs for it.
#[derive(Debug, Clone)]
struct AwaitedSave {
    player: ProfileId,
    game: GameId,
    /// The console that the save comes from, once one is known to.
    from: Option<String>,
    /// When the game starts without an answer; none once a save is on its way.
    until_ms: Option<u64>,
}

/// The player went on with the open game on another console.
#[derive(Debug, Clone)]
struct WentFurther {
    game: GameId,
    console: String,
}

impl Shell {
    /// Whether the start of `game` waits for its save, which is asked for if it was not yet.
    pub(super) fn awaits_its_save(&mut self, game: usize) -> Option<Vec<Effect>> {
        if self.home_devices().devices.is_empty() {
            return None;
        }
        let player = self.profiles.current()?;
        let game = self.library.get(game)?.id;
        let is_awaited = (self.home_saves.awaited.as_ref())
            .is_some_and(|awaited| (awaited.player, awaited.game) == (player, game));
        if is_awaited {
            return Some(Vec::new());
        }
        Some(self.await_save(player, game, Command::PrepareSave(player, game)))
    }

    fn await_save(&mut self, player: ProfileId, game: GameId, command: Command) -> Vec<Effect> {
        self.home_saves.awaited = Some(AwaitedSave {
            player,
            game,
            from: None,
            until_ms: Some(self.now_ms + SAVE_ANSWER_WAIT_MS),
        });
        vec![Effect::HomeDevices(command)]
    }

    /// The game whose launch waits for its save. A launch that ended meanwhile waits no more.
    fn launch_without_save(&self) -> Option<usize> {
        let awaited = self.home_saves.awaited.as_ref()?;
        let launch = self.current_launch().filter(|_| self.session.is_none())?;
        let game = self.library.get(launch.game)?;
        (game.id == awaited.game).then_some(launch.game)
    }

    /// The console that the save of the launch comes from, once its spinner shows.
    pub(super) fn save_on_its_way(&self) -> Option<&str> {
        let game = self.launch_without_save()?;
        let from = self.home_saves.awaited.as_ref()?.from.as_deref()?;
        (self.launch_with_spinner() == Some(game)).then_some(from)
    }

    /// Whether A starts the launching game with the save that is here.
    pub fn starts_without_save(&self) -> bool {
        self.launch_cancellable() && self.save_on_its_way().is_some()
    }

    pub(super) fn save_reported(
        &mut self,
        player: ProfileId,
        game: GameId,
        state: SaveState,
    ) -> Vec<Effect> {
        let is_awaited = (self.home_saves.awaited.as_ref())
            .is_some_and(|awaited| (awaited.player, awaited.game) == (player, game));
        if !is_awaited || self.launch_without_save().is_none() {
            return Vec::new();
        }
        match state {
            SaveState::Ready => self.start_with_save(),
            SaveState::Arriving(from) => {
                if let Some(awaited) = &mut self.home_saves.awaited {
                    awaited.from = Some(from);
                    awaited.until_ms = None;
                }
                self.tell_save_on_its_way();
                Vec::new()
            }
            // Nothing to choose from: the one that is here.
            SaveState::Differ(saves) if saves.len() < 2 => self.start_with_save(),
            SaveState::Differ(saves) => self.ask_for_save(SavesToChoose::Home(saves)),
        }
    }

    /// Told once the launch shows that it takes time.
    pub(super) fn tell_save_on_its_way(&mut self) {
        let Some(from) = self.save_on_its_way().map(ToOwned::to_owned) else {
            return;
        };
        if let Some(game) = self.launch_without_save() {
            self.notify(NoticeKind::SaveOnItsWay(from), Subject::Game(game));
        }
    }

    /// The launch goes on with the save that is here, the newest or not.
    pub(super) fn start_with_save(&mut self) -> Vec<Effect> {
        let game = self.launch_without_save();
        self.forget_awaited_save();
        game.map_or_else(Vec::new, |game| self.start_unit(game))
    }

    /// The launch waits no more, or was given up.
    pub(super) fn forget_awaited_save(&mut self) {
        if self.save_on_its_way().is_some()
            && let Some(game) = self.launch_without_save()
        {
            self.notices.remove(Subject::Game(game));
        }
        self.home_saves.awaited = None;
    }

    pub(super) fn save_deadline_ms(&self) -> Option<u64> {
        (self.home_saves.awaited.as_ref())
            .and_then(|awaited| awaited.until_ms)
            .filter(|_| self.sleep != Sleep::Asleep && self.launch_without_save().is_some())
    }

    pub(super) fn save_deadline(&mut self) -> Vec<Effect> {
        match self.save_deadline_ms() {
            Some(until) if self.now_ms >= until => self.start_with_save(),
            _ => Vec::new(),
        }
    }

    /// The start of a game waits for the player to choose a save: home asks,
    /// once quick access is closed.
    pub(super) fn ask_for_save(&mut self, saves: SavesToChoose) -> Vec<Effect> {
        let started = (self.session.as_ref())
            .filter(|session| session.stopping.is_none() && self.is_launching(session.program))
            .and_then(|session| session.program.game());
        let Some(game) = started.or_else(|| self.launch_without_save()) else {
            return self.start_failed(None);
        };
        self.forget_awaited_save();
        self.session = None;
        self.leave_launch();
        let confirm = Confirm::ChooseSave {
            game,
            count: saves.count(),
        };
        self.home_saves.to_choose = Some(saves);
        if let Screen::Home { dialog, .. }
        | Screen::QuickAccess {
            over: MenuOver::Home { dialog, .. },
            ..
        } = &mut self.screen
        {
            *dialog = Some(Dialog::new(confirm));
        }
        Vec::new()
    }

    /// Starts the game that waited for a save, with the one chosen.
    pub(super) fn choose_save(&mut self, confirm: Confirm, place: u8) -> Vec<Effect> {
        let (Confirm::ChooseSave { game, .. }, Some(saves)) =
            (confirm, self.home_saves.to_choose.take())
        else {
            return Vec::new();
        };
        if self.awaits_its_files(game) {
            self.dismiss_dialog();
            return Vec::new();
        }
        match saves {
            SavesToChoose::Store(saves) => {
                self.launch(game);
                let effects = self.start_unit(game);
                if let Some(session) = &mut self.session {
                    session.chosen_save = Some(match place {
                        0 => ChosenSave::Console(saves),
                        _ => ChosenSave::Store(saves),
                    });
                }
                effects
            }
            SavesToChoose::Home(saves) => {
                let (Some(player), Some(title), Some(save)) = (
                    self.profiles.current(),
                    self.library.get(game).map(|game| game.id),
                    saves.get(usize::from(place)),
                ) else {
                    self.dismiss_dialog();
                    return Vec::new();
                };
                self.launch(game);
                self.await_save(player, title, Command::ChooseSave(player, title, save.id))
            }
        }
    }

    /// The saves between which the player has to choose.
    pub fn saves_to_choose(&self) -> Option<&SavesToChoose> {
        self.home_saves.to_choose.as_ref()
    }

    /// The save that the player chose for the game that starts.
    pub fn chosen_save(&self) -> Option<&ChosenSave> {
        self.session.as_ref()?.chosen_save.as_ref()
    }

    /// Asked about when the player comes back to the game.
    pub(super) fn went_further(&mut self, player: ProfileId, game: GameId, console: String) {
        let is_current = self.profiles.current() == Some(player);
        let is_open = (self.open_game())
            .and_then(|open| self.library.get(open))
            .is_some_and(|open| open.id == game);
        if is_current && is_open {
            self.home_saves.further = Some(WentFurther { game, console });
        }
    }

    /// Whether the player went on with `game`, which is open, on another console: they say
    /// where to go on from, once.
    pub(super) fn asks_where_to_go_on(&mut self, game: usize) -> bool {
        let id = self.library.get(game).map(|game| game.id);
        let asks =
            (self.home_saves.further.as_ref()).is_some_and(|further| Some(further.game) == id);
        if asks {
            self.ask(Confirm::WentFurther { game });
        }
        asks
    }

    /// The console where the player went further with the open game.
    pub fn further_console(&self) -> Option<&str> {
        let further = self.home_saves.further.as_ref()?;
        Some(&further.console)
    }

    /// The game goes on as it was left here.
    pub(super) fn go_on_here(&mut self) -> Vec<Effect> {
        self.home_saves.further = None;
        self.dismiss_dialog();
        self.resume_from_home()
    }

    /// The game closes and starts again, with the save of the other console.
    pub(super) fn go_on_from_further(&mut self, game: usize) -> Vec<Effect> {
        self.home_saves.further = None;
        self.switch_to(game)
    }

    /// What another console did with a game concerns no other one.
    pub(super) fn forget_further(&mut self) {
        self.home_saves.further = None;
    }
}
