//! Runs game effects, changes the profiles, holds the inhibitor of sleep
//! and shutdown, and stores the settings, one at a time, and reports their
//! outcome as [`Input`]s.
//!
//! The supervisor runs on its own thread with its own executor, so a slow D-Bus
//! call never blocks the UI thread. Commands arrive in the order the state
//! machine issued them, so the inhibitor goes after the pause or the stop
//! issued before. A start is answered by `GameStarted` or `GameStartFailed`; a
//! stop that comes before its answer cancels it, and it is then answered once
//! the unit has ended. A pause is answered by the length of its session; a stop
//! by the game's exit, or by `GameStopFailed`. A kill is answered by the game's
//! exit alone. A pause, a resume or a change of the settings or of the disc is
//! answered by `GameEffectFailed` when it fails, or by the game's exit if the
//! game ended instead; a disc that the engine does not take, by `DiscNotTaken`.
//! Each time it has frozen a game, it reports `GameFrozen`. A stop that finds
//! no game is not answered: the game already ended by itself, and that exit was
//! reported. A game whose end can no longer be watched is stopped, or killed if
//! it cannot be, then reported as `GameLost`. While a game is open, `SaveError`
//! reports whether its saves reach the storage, and `Discs` which of its discs
//! is in the drive, at first and at each change. Each time a game stops
//! running, paused or ended, its play time is recorded and `Played` reports the
//! profile's new history of it, before the end if it ended.
//!
//! An app that goes on behind other programs is open beside a game: its commands
//! come in [`Command::Background`], and what is told of it in
//! `Input::Background`. `Media` reports what it says of its music, once its cover
//! is there to show. A window that leaves the screen is answered by
//! `StaysInFront` when the app does not go on without it.
//!
//! A change of the profiles is answered by its
//! [`profiles::Report`](crate::profiles::Report). It keeps its turn among the
//! starts and what follows them, so a game starts for a profile the library
//! already has as the current one. Only a stop that cancels a start goes
//! before the commands that wait for that start: the state asks for no change
//! of the current profile while a game's unit is left, and any other change
//! leaves the game alone.

use std::collections::VecDeque;
use std::pin::pin;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use futures_util::future::{self, Either};
use futures_util::stream::{self, BoxStream, Fuse};
use futures_util::{FutureExt, StreamExt};
use hearth_games::{
    App, ControllerHints, DiscDrive, Engines, Exit, Game, GameEvent, GameId, GameSettings, Games,
    Launch, MediaOrder, MediaStatus, PausedSave, ProfileId, ProgramSettings, Recovered, SaveError,
    Speed, SystemId,
};
use hearth_machine_report::Machine;
use hearth_recipe::{Kind, Recipe};
use tracing::{error, info, warn};

use crate::covers::MusicCover;
use crate::first_boot::{self, Step};
use crate::importer::clear_caches;
use crate::library::Library;
use crate::logind::{self, Inhibit};
use crate::paths::Paths;
use crate::profiles;
use crate::settings::Settings;
use crate::state::{Discs, Input, RecoveredGame};

#[derive(Debug, Clone)]
pub enum Command {
    /// Starts a game for the profile that plays it.
    Start {
        profile: ProfileId,
        game: hearth_library::Game,
        program: ProgramSettings,
    },
    Pause,
    Resume,
    Stop,
    /// Kills the unit of a game whose stop failed.
    Kill,
    /// The game came to the front: its session counts as play.
    Shown,
    /// Tells the open game whether the console does work of its own from now on,
    /// which can hold it back.
    ConsoleBusy(bool),
    /// Puts the disc at this place in the discs of the open game in the drive.
    ChangeDisc(usize),
    /// Reports how long the open game has been played.
    ReadSession,
    /// Any of those above, for the app that goes on behind other programs.
    Background(Box<Command>),
    /// Tells that app whether its window is on the screen.
    InFront(bool),
    /// Asks it something about its music.
    Media(MediaOrder),
    /// Releases the inhibitor of sleep and shutdown: the system may go on.
    ReleaseInhibitor,
    /// Takes the inhibitor again.
    TakeInhibitor,
    /// Changes the profiles.
    Profile(profiles::Request),
    /// Marks a game as a favourite of a profile, or no longer does.
    SetFavourite {
        profile: ProfileId,
        game: GameId,
        favourite: bool,
    },
    /// Gives the open game the buttons of the controller last used.
    TellController(ControllerHints),
    /// Stores the settings, and gives the open game those of games.
    StoreSettings(Settings),
    /// Records that the first boot is done up to a step.
    RecordFirstBoot(Step),
}

#[derive(Debug, thiserror::Error)]
enum StartError {
    #[error("a game is already running")]
    Busy,
    #[error("no engine runs {0}")]
    NoEngine(SystemId),
    #[error("the console has no profile {0}")]
    NoProfile(ProfileId),
    #[error(transparent)]
    Library(#[from] hearth_library::Error),
    #[error(transparent)]
    Games(#[from] hearth_games::Error),
}

/// What happens to an open game by itself.
enum Event {
    /// Why its last save failed, or none while its saves reach the storage.
    Save(zbus::Result<Option<SaveError>>),
    /// The disc drive of its console.
    Discs(zbus::Result<DiscDrive>),
    /// Whether the console keeps up with it, if its engine can tell.
    Speed(zbus::Result<Option<Speed>>),
    /// What an app that goes on behind other programs says of its music.
    Media(hearth_games::Result<MediaStatus>),
    /// It has begun to end by itself, and may still write its save.
    Ending(hearth_games::Result<()>),
    Ended(hearth_games::Result<Exit>),
}

/// The play time of the current game's session, recorded in the library
/// each time the game stops running, paused or ended, if the game ever came
/// to the front. Time spent paused does not count.
#[derive(Debug)]
struct Session {
    profile: ProfileId,
    game: GameId,
    shown: bool,
    /// The whole session, up to the last pause.
    length: Duration,
    /// What the library does not hold yet, up to the last pause.
    played: Duration,
    /// Whether the game has run since the last record.
    ran: bool,
    running_since: Option<Instant>,
    /// Whether the console does work of its own meanwhile.
    console_busy: bool,
}

impl Session {
    fn new(profile: ProfileId, game: GameId, running: bool) -> Self {
        Self {
            profile,
            game,
            shown: false,
            length: Duration::ZERO,
            played: Duration::ZERO,
            ran: false,
            running_since: running.then(Instant::now),
            console_busy: false,
        }
    }

    fn paused(&mut self) {
        if let Some(since) = self.running_since.take() {
            let ran = since.elapsed();
            self.length += ran;
            self.played += ran;
            self.ran = true;
        }
    }

    /// What the session lasts by now.
    fn length(&self) -> Input {
        let running = self
            .running_since
            .map_or(Duration::ZERO, |since| since.elapsed());
        Input::SessionLength {
            length: self.length + running,
            unrecorded: self.played + running,
        }
    }

    fn is_paused(&self) -> bool {
        self.running_since.is_none()
    }

    fn resumed(&mut self) {
        self.running_since.get_or_insert_with(Instant::now);
    }

    /// The play time to record now, in whole seconds as the library counts
    /// it; none for a game that never came to the front or has not run since
    /// the last record.
    fn unrecorded(&self) -> Option<Duration> {
        (self.shown && self.ran).then(|| Duration::from_secs(self.played.as_secs()))
    }

    /// The library holds `length` more.
    fn recorded(&mut self, length: Duration) {
        self.played -= length;
        self.ran = false;
    }
}

/// What the open game may lack, and is given as it resumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Owed {
    Nothing,
    /// The controller, or whether the console is busy, changed while it was
    /// paused, which does not thaw it.
    Change,
    /// Its engine did not take its settings, or a previous shell started it.
    Settings,
}

impl Owed {
    /// Once every setting was written, which the engine has `taken` or not.
    fn after(taken: bool) -> Self {
        if taken { Self::Nothing } else { Self::Settings }
    }
}

/// The game that is open, or the app that goes on behind other programs.
struct Slot {
    background: bool,
    owed: Owed,
    current: Option<Game>,
    session: Option<Session>,
    events: Fuse<BoxStream<'static, Event>>,
}

impl Slot {
    fn new(background: bool) -> Self {
        Self {
            background,
            owed: Owed::Nothing,
            current: None,
            session: None,
            events: stream::pending().boxed().fuse(),
        }
    }

    /// The open game, told by `report` as what it is.
    fn told(&self, input: Input) -> Input {
        if self.background {
            Input::Background(Box::new(input))
        } else {
            input
        }
    }
}

pub struct Supervisor<R> {
    games: Games,
    library: Arc<hearth_library::Library>,
    engines: Engines,
    paths: Paths,
    settings: Settings,
    controller: ControllerHints,
    game: Slot,
    app: Slot,
    music_cover: MusicCover,
    /// logind's delay inhibitor for sleep and shutdown, held while the console
    /// is awake.
    inhibitor: Option<zbus::OwnedFd>,
    report: R,
}

impl<R: Fn(Input)> Supervisor<R> {
    pub fn new(
        games: Games,
        library: Arc<hearth_library::Library>,
        engines: Engines,
        paths: Paths,
        settings: Settings,
        music_cover: MusicCover,
        report: R,
    ) -> Self {
        Self {
            games,
            library,
            engines,
            paths,
            settings,
            controller: ControllerHints::default(),
            game: Slot::new(false),
            app: Slot::new(true),
            music_cover,
            inhibitor: None,
            report,
        }
    }

    /// Adopts the game a previous shell left running, and the app that went on
    /// behind it, if `games` lists it and `player`, the current profile, plays
    /// it; others are stopped, since nothing could show them. A unit that cannot be read is logged and left
    /// to the next recovery. Reports the games that ended meanwhile, then
    /// `Recovered` once, whatever the outcome. Sleep and shutdown wait for the
    /// shell from here on.
    pub async fn recover(&mut self, games: &Library, player: ProfileId) {
        self.take_inhibitor().await;
        let (mut adopted, mut adopted_app) = (None, None);
        match self.games.recover().await {
            Ok(recovered) => {
                for recovered in recovered {
                    let (game, paused) = match recovered {
                        Recovered::Running(game) => (game, false),
                        Recovered::Paused(game, save) => {
                            log_paused_save(&game, save);
                            (self.report)(self.slot(game.background()).told(Input::GameFrozen));
                            (game, true)
                        }
                        Recovered::Exited {
                            game,
                            profile,
                            engine,
                            exit,
                        } => {
                            info!(%game, %profile, engine, ?exit, "a game ended while no shell ran");
                            if let Some(game) = games.position(&game) {
                                (self.report)(Input::EndedUnwatched { game, exit });
                            }
                            continue;
                        }
                    };
                    let adopted = if game.background() {
                        &mut adopted_app
                    } else {
                        &mut adopted
                    };
                    if let Some(game) = self.recover_game(game, paused, games, player).await {
                        *adopted = Some(game);
                    }
                }
            }
            Err(error) => error!(%error, "cannot recover the game of a previous shell"),
        }
        (self.report)(self.app.told(Input::Recovered(adopted_app)));
        (self.report)(Input::Recovered(adopted));
    }

    fn slot(&self, background: bool) -> &Slot {
        if background { &self.app } else { &self.game }
    }

    fn slot_mut(&mut self, background: bool) -> &mut Slot {
        if background {
            &mut self.app
        } else {
            &mut self.game
        }
    }

    /// Reports what became of the open game, or of the app.
    fn tell(&self, background: bool, input: Input) {
        (self.report)(self.slot(background).told(input));
    }

    /// Adopts `game` if the shell can show it and has none of its kind yet;
    /// otherwise stops it.
    async fn recover_game(
        &mut self,
        game: Game,
        paused: bool,
        games: &Library,
        player: ProfileId,
    ) -> Option<RecoveredGame> {
        let background = game.background();
        let is_first = self.slot(background).current.is_none();
        let index = games
            .position(&game.id())
            .filter(|_| is_first && game.profile() == player);
        let Some(index) = index else {
            warn!(unit = %game.unit(), "stopping a game the shell cannot show");
            match game.stop().await {
                Ok(exit) => info!(unit = %game.unit(), ?exit, "stopped"),
                Err(error) => error!(unit = %game.unit(), %error, "cannot stop the game"),
            }
            return None;
        };
        info!(unit = %game.unit(), paused, "recovered a running game");
        let recovered = RecoveredGame {
            game: index,
            instance: game.unit().to_string(),
            paused,
            ending: false,
        };
        let library = Arc::clone(&self.library);
        let title = games.get(index).cloned();
        let recipe = blocking::unblock(move || library.recipe(&title?)).await;
        self.tell(background, asks_for_keyboard(recipe.as_ref()));
        let slot = self.slot_mut(background);
        slot.session = Some(Session::new(game.profile(), game.id(), !paused));
        slot.current = Some(game);
        slot.owed = Owed::Settings;
        Some(recovered)
    }

    /// Serves commands until the channel closes, and reports what happens to
    /// the open games by themselves: their saves failing or reaching the storage
    /// again, the start of their end, and their end.
    pub async fn run(mut self, commands: async_channel::Receiver<Command>) {
        let mut waiting = VecDeque::new();
        self.watch(false).await;
        self.watch(true).await;
        loop {
            if let Some(command) = waiting.pop_front() {
                self.execute(command, &commands, &mut waiting).await;
                continue;
            }
            let events = future::select(
                self.game.events.select_next_some(),
                self.app.events.select_next_some(),
            );
            let next = match future::select(pin!(commands.recv()), events).await {
                Either::Left((command, _)) => Either::Left(command),
                Either::Right((Either::Left((event, _)), _)) => Either::Right((event, false)),
                Either::Right((Either::Right((event, _)), _)) => Either::Right((event, true)),
            };
            match next {
                Either::Left(Err(_)) => return,
                Either::Left(Ok(command)) => {
                    self.execute(command, &commands, &mut waiting).await;
                }
                Either::Right((event, background)) => self.happened(event, background).await,
            }
        }
    }

    async fn happened(&mut self, event: Event, background: bool) {
        match event {
            Event::Save(Ok(error)) => self.tell(background, Input::SaveError(error)),
            Event::Save(Err(error)) => {
                warn!(%error, "cannot read whether the game's saves reach the storage");
            }
            Event::Discs(Ok(drive)) => self.report_discs(drive, background).await,
            Event::Discs(Err(error)) => warn!(%error, "cannot read which disc is in the drive"),
            Event::Speed(Ok(None)) => {}
            Event::Speed(Ok(Some(speed))) => self.record_speed(speed, background).await,
            Event::Speed(Err(error)) => {
                warn!(%error, "cannot read whether the console keeps up with the game");
            }
            Event::Media(Ok(status)) => self.report_media(status).await,
            Event::Media(Err(error)) => warn!(%error, "cannot read what the app plays"),
            Event::Ending(Ok(())) => self.tell(background, Input::GameEnding),
            Event::Ending(Err(error)) => warn!(%error, "cannot tell whether the game is ending"),
            Event::Ended(result) => {
                let input = match result {
                    Ok(exit) => Input::GameExited(exit),
                    Err(error) => {
                        error!(%error, "lost track of the game unit");
                        self.end_lost(background).await;
                        Input::GameLost
                    }
                };
                self.ended(input, background).await;
            }
        }
    }

    /// Follows what happens to the open game by itself; nothing without one.
    async fn watch(&mut self, background: bool) {
        let slot = self.slot_mut(background);
        slot.events = match slot.current.clone() {
            Some(game) => events(game).await,
            None => stream::pending().boxed().fuse(),
        };
    }

    /// Runs one command. The `commands` that a start leaves for later join those
    /// `waiting`.
    async fn execute(
        &mut self,
        command: Command,
        commands: &async_channel::Receiver<Command>,
        waiting: &mut VecDeque<Command>,
    ) {
        let (command, background) = match command {
            Command::Background(command) => (*command, true),
            command => (command, false),
        };
        match command {
            Command::Start {
                profile,
                game: title,
                program,
            } => {
                self.controller = program.controller;
                let cancelled = stop_asked(commands, waiting, background);
                let started = self
                    .start(profile, &title, &program, background, cancelled)
                    .await;
                let input = match started {
                    Ok(game) => {
                        let instance = game.unit().to_string();
                        let slot = self.slot_mut(background);
                        slot.session = Some(Session::new(profile, game.id(), true));
                        slot.owed = Owed::Nothing;
                        slot.current = Some(game);
                        self.watch(background).await;
                        Input::GameStarted { instance }
                    }
                    Err(StartError::Games(hearth_games::Error::StartFailed(exit))) => {
                        Input::GameStartFailed(Some(exit))
                    }
                    Err(StartError::Games(hearth_games::Error::Cancelled)) => {
                        Input::GameStartFailed(None)
                    }
                    Err(error) => {
                        error!(game = %title.id, %error, "cannot start the game");
                        Input::GameStartFailed(None)
                    }
                };
                self.tell(background, input);
            }
            Command::Shown => {
                if let Some(session) = &mut self.slot_mut(background).session {
                    session.shown = true;
                }
            }
            Command::ConsoleBusy(busy) => {
                let slot = self.slot_mut(background);
                let Some(session) = &mut slot.session else {
                    return;
                };
                session.console_busy = busy;
                // Nothing is measured of a paused game, which learns it as it resumes.
                if session.is_paused() {
                    slot.owed = slot.owed.max(Owed::Change);
                } else if slot.owed != Owed::Settings {
                    self.configure(background).await;
                }
            }
            Command::ChangeDisc(place) => self.change_disc(place, background).await,
            Command::ReadSession => self.report_session(background),
            Command::Pause => self.pause(background).await,
            Command::Resume => self.resume(background).await,
            Command::InFront(in_front) => self.show_app(in_front).await,
            Command::Media(order) => self.order_music(order).await,
            // One is enough.
            Command::Background(_) => {}
            Command::ReleaseInhibitor => self.inhibitor = None,
            Command::TakeInhibitor => self.take_inhibitor().await,
            Command::Profile(request) => self.change_profiles(request).await,
            Command::SetFavourite {
                profile,
                game,
                favourite,
            } => self.set_favourite(profile, game, favourite).await,
            Command::TellController(controller) => self.tell_controller(controller).await,
            Command::StoreSettings(settings) => self.store(settings).await,
            Command::RecordFirstBoot(step) => self.record_first_boot(step).await,
            Command::Kill => self.kill(background).await,
            Command::Stop => {
                let Some(game) = &self.slot(background).current else {
                    return;
                };
                match game.stop().await {
                    Ok(exit) => self.ended(Input::GameExited(exit), background).await,
                    Err(error) => {
                        error!(unit = %game.unit(), %error, "cannot stop the game");
                        self.tell(background, Input::GameStopFailed);
                    }
                }
            }
        }
    }

    /// Tells the app that goes on behind other programs whether its window is on
    /// the screen. What it was open for until then is recorded.
    async fn show_app(&mut self, in_front: bool) {
        let Some(media) = self.app.current.as_ref().and_then(Game::media) else {
            return;
        };
        match media.set_in_front(in_front).await {
            Ok(true) if !in_front => {
                let was_running = self
                    .app
                    .session
                    .as_ref()
                    .is_some_and(|app| !app.is_paused());
                self.record_play(true).await;
                if was_running && let Some(session) = &mut self.app.session {
                    session.resumed();
                }
            }
            Ok(false) if !in_front => (self.report)(Input::StaysInFront),
            Ok(_) => {}
            Err(error) => self.out_of_control(error, true).await,
        }
    }

    /// An app that was not told says that it plays or not, as before.
    async fn order_music(&mut self, order: MediaOrder) {
        let Some(media) = self.app.current.as_ref().and_then(Game::media) else {
            return;
        };
        match media.order(order).await {
            Ok(told) => {
                if !told {
                    warn!(?order, "the app did not take the order");
                }
            }
            Err(error) => self.out_of_control(error, true).await,
        }
    }

    /// Reports what the app plays, once its cover is there to show under a number
    /// that no other one had.
    async fn report_media(&mut self, mut status: MediaStatus) {
        let media = self.app.current.as_ref().and_then(Game::media);
        let revision = status.cover_revision;
        if !self.music_cover.is(revision) {
            let cover = match media {
                Some(media) if revision != 0 => media.cover().await.unwrap_or_else(|error| {
                    warn!(%error, "cannot open the cover of what plays");
                    None
                }),
                _ => None,
            };
            let music_cover = self.music_cover.clone();
            blocking::unblock(move || music_cover.keep(revision, cover)).await;
        }
        status.cover_revision = self.music_cover.number();
        (self.report)(Input::Media(status));
    }

    async fn change_profiles(&self, request: profiles::Request) {
        let library = Arc::clone(&self.library);
        let report = blocking::unblock(move || {
            request.carry_out(&library).unwrap_or_else(|error| {
                error!(?request, %error, "cannot change the profiles");
                profiles::Report::Failed(request)
            })
        })
        .await;
        let is_removal = matches!(report, profiles::Report::Removed { .. });
        (self.report)(Input::Profile(report));
        if is_removal {
            let (library, caches) = (Arc::clone(&self.library), self.games.engines_cache());
            blocking::unblock(move || clear_caches(&library, &caches)).detach();
        }
    }

    async fn set_favourite(&self, profile: ProfileId, game: GameId, favourite: bool) {
        let library = Arc::clone(&self.library);
        match blocking::unblock(move || library.set_favourite(&profile, &game, favourite)).await {
            Ok(Some(play)) => (self.report)(Input::Marked {
                profile,
                game,
                play,
            }),
            Ok(None) => error!(%game, "no such game to mark"),
            Err(error) => error!(%error, "cannot record a favourite"),
        }
    }

    /// Stores the settings and gives the open games theirs. A game that did not
    /// take the last ones gets them only as it resumes, so that an engine that
    /// does not answer holds up nothing meanwhile.
    async fn store(&mut self, settings: Settings) {
        let stored = settings.clone();
        let file = self.paths.settings.clone();
        if let Err(error) = blocking::unblock(move || stored.store(&file)).await {
            error!(%error, "cannot store the settings");
        }
        let before = [false, true].map(|background| self.game_settings(background));
        self.settings = settings;
        for (background, before) in [false, true].into_iter().zip(before) {
            if before != self.game_settings(background)
                && self.slot(background).owed != Owed::Settings
            {
                self.configure(background).await;
            }
        }
    }

    /// Gives the open games the buttons of the controller, once they resume if
    /// they are paused.
    async fn tell_controller(&mut self, controller: ControllerHints) {
        if std::mem::replace(&mut self.controller, controller) == controller {
            return;
        }
        for background in [false, true] {
            let slot = self.slot_mut(background);
            if slot.session.as_ref().is_some_and(Session::is_paused) {
                slot.owed = slot.owed.max(Owed::Change);
            } else {
                self.configure(background).await;
            }
        }
    }

    async fn record_first_boot(&self, completed: Step) {
        let file = self.paths.first_boot.clone();
        match blocking::unblock(move || first_boot::record(&file, completed)).await {
            Ok(()) => info!(?completed, "first boot step"),
            Err(error) => error!(%error, "cannot record the first boot"),
        }
    }

    /// What an open game takes.
    fn game_settings(&self, background: bool) -> GameSettings {
        GameSettings {
            picture: self.settings.preferences.picture,
            vibration: self.settings.preferences.vibration,
            controller: self.controller,
            console_busy: self
                .slot(background)
                .session
                .as_ref()
                .is_some_and(|session| session.console_busy),
        }
    }

    /// Records whether the console keeps up with the open game, whose page says
    /// when it does not.
    async fn record_speed(&self, speed: Speed, background: bool) {
        let Some(game) = self.slot(background).current.as_ref().map(Game::id) else {
            return;
        };
        let slow = speed == Speed::Slow;
        let library = Arc::clone(&self.library);
        match blocking::unblock(move || library.set_slow(&game, slow)).await {
            Ok(()) => (self.report)(Input::Slow { game, slow }),
            Err(error) => error!(%error, "cannot record whether the console keeps up"),
        }
    }

    /// Gives the open game the settings.
    async fn configure(&mut self, background: bool) {
        let Some(game) = &self.slot(background).current else {
            return;
        };
        match game.configure(self.game_settings(background)).await {
            Ok(taken) => {
                self.slot_mut(background).owed = Owed::after(taken);
                self.report_refrozen(background);
            }
            Err(error) => self.out_of_control(error, background).await,
        }
    }

    /// Asks the open game for another disc.
    async fn change_disc(&mut self, place: usize, background: bool) {
        let Some(game) = &self.slot(background).current else {
            return;
        };
        let disc = u32::try_from(place + 1).unwrap_or(u32::MAX);
        match game.change_disc(disc).await {
            Ok(taken) => {
                self.report_refrozen(background);
                if !taken {
                    self.tell(background, Input::DiscNotTaken);
                }
            }
            Err(error) => self.out_of_control(error, background).await,
        }
    }

    /// Reports that a paused game is frozen again, after a request thawed it.
    fn report_refrozen(&self, background: bool) {
        let session = self.slot(background).session.as_ref();
        if session.is_some_and(Session::is_paused) {
            self.tell(background, Input::GameFrozen);
        }
    }

    /// Reports the discs of the open game under the numbers they have in the
    /// library, unless it has no other to change to.
    async fn report_discs(&self, drive: DiscDrive, background: bool) {
        let game = self.slot(background).current.as_ref();
        let Some(game) = game.filter(|_| drive.discs > 1) else {
            return;
        };
        let library = Arc::clone(&self.library);
        let id = game.id();
        let numbers = blocking::unblock(move || {
            let Some(game) = library.game(&id)? else {
                return Ok(None);
            };
            Ok::<_, hearth_library::Error>(Some(game.reachable_files()?.disc_numbers()?))
        })
        .await;
        let places = 1..=drive.discs;
        let numbers = match numbers {
            Ok(Some(numbers)) if numbers.len() == places.clone().count() => numbers,
            Ok(_) => places.collect(),
            Err(error) => {
                error!(%error, "cannot read the numbers of the discs");
                places.collect()
            }
        };
        let discs = Discs {
            numbers,
            current: usize::try_from(drive.disc.saturating_sub(1)).unwrap_or(usize::MAX),
            failed: drive.failed,
        };
        self.tell(background, Input::Discs(discs));
    }

    /// The current game could not be paused, resumed or changed. If it is
    /// because it ended, that is reported like any other end.
    async fn out_of_control(&mut self, error: hearth_games::Error, background: bool) {
        if let hearth_games::Error::Ended(exit) = error {
            info!(?exit, "the game ended instead of answering");
            self.ended(Input::GameExited(exit), background).await;
            return;
        }
        error!(%error, "cannot control the game");
        // The event may still wait behind the command that failed.
        if matches!(error, hearth_games::Error::Ending) {
            self.tell(background, Input::GameEnding);
        }
        self.tell(background, Input::GameEffectFailed);
    }

    /// Has systemd kill the game's unit, whose end is then reported like any
    /// other.
    async fn kill(&self, background: bool) {
        let Some(game) = &self.slot(background).current else {
            return;
        };
        if let Err(error) = game.kill().await {
            error!(unit = %game.unit(), %error, "cannot kill the game");
        }
    }

    /// Ends the game whose end can no longer be watched, so that it does not
    /// run on unseen once forgotten: a unit that cannot be stopped is killed.
    async fn end_lost(&self, background: bool) {
        let Some(game) = &self.slot(background).current else {
            return;
        };
        let unit = game.unit();
        let ended = match game.stop().await {
            Ok(exit) => Ok(exit),
            Err(error) => {
                error!(%unit, %error, "cannot stop the game lost track of");
                match game.kill().await {
                    Ok(()) => game.ended().await,
                    Err(error) => Err(error),
                }
            }
        };
        match ended {
            Ok(exit) => info!(%unit, ?exit, "ended the game lost track of"),
            Err(error) => {
                error!(%unit, %error, "cannot tell whether the game lost track of has ended")
            }
        }
    }

    async fn take_inhibitor(&mut self) {
        if self.inhibitor.is_some() {
            return;
        }
        match logind::inhibit(Inhibit::Delay).await {
            Ok(fd) => self.inhibitor = Some(fd),
            Err(error) => {
                error!(%error, "cannot delay sleep and shutdown: games are not saved before them")
            }
        }
    }

    /// The current game ended. The profile's new history of it reaches the
    /// state before the end.
    async fn ended(&mut self, input: Input, background: bool) {
        self.slot_mut(background).current = None;
        self.record_play(background).await;
        self.slot_mut(background).session = None;
        if background {
            self.music_cover.forget();
        }
        self.watch(background).await;
        self.tell(background, input);
    }

    /// The current game stopped running: records what it was played since
    /// the last record and reports the profile's new history of it.
    async fn record_play(&mut self, background: bool) {
        let library = Arc::clone(&self.library);
        let Some(session) = &mut self.slot_mut(background).session else {
            return;
        };
        session.paused();
        let Some(length) = session.unrecorded() else {
            return;
        };
        let (profile, game) = (session.profile, session.game);
        let recorded = blocking::unblock(move || {
            library.record_session(&profile, &game, SystemTime::now(), length)
        })
        .await;
        match recorded {
            Ok(play) => {
                session.recorded(length);
                if let Some(play) = play {
                    (self.report)(Input::Played { game, play });
                }
            }
            Err(error) => error!(%error, "cannot record the play time"),
        }
    }

    fn report_session(&self, background: bool) {
        if let Some(session) = &self.slot(background).session {
            self.tell(background, session.length());
        }
    }

    /// Pauses the current game. A game that cannot write its save ends instead,
    /// which is reported like any other end.
    async fn pause(&mut self, background: bool) {
        let Some(game) = &self.slot(background).current else {
            return;
        };
        self.report_session(background);
        match game.pause().await {
            Ok(save) => {
                log_paused_save(game, save);
                self.tell(background, Input::GameFrozen);
                self.record_play(background).await;
            }
            Err(error) => self.out_of_control(error, background).await,
        }
    }

    /// Resumes the current game, with the settings it has yet to take.
    async fn resume(&mut self, background: bool) {
        let slot = self.slot(background);
        let Some(game) = &slot.current else {
            return;
        };
        let owed = (slot.owed != Owed::Nothing).then(|| self.game_settings(background));
        match game.resume(owed).await {
            Ok(taken) => {
                let slot = self.slot_mut(background);
                slot.owed = Owed::after(taken);
                if let Some(session) = &mut slot.session {
                    session.resumed();
                }
            }
            Err(error) => self.out_of_control(error, background).await,
        }
    }

    async fn start(
        &self,
        profile: ProfileId,
        title: &hearth_library::Game,
        program: &ProgramSettings,
        background: bool,
        cancelled: impl Future<Output = ()>,
    ) -> Result<Game, StartError> {
        if self.slot(background).current.is_some() {
            return Err(StartError::Busy);
        }
        let engine = self
            .engines
            .for_system(title.system)
            .ok_or(StartError::NoEngine(title.system))?;
        let files = title.reachable_files()?;
        let library = Arc::clone(&self.library);
        let game = title.clone();
        let (save_dir, recipe) = blocking::unblock(move || {
            library
                .create_save_dir(&profile, &game.id)
                .map(|save_dir| (save_dir, library.recipe(&game)))
        })
        .await?;
        let save_dir = save_dir.ok_or(StartError::NoProfile(profile))?;
        self.tell(background, asks_for_keyboard(recipe.as_ref()));
        // Read at each start: it is written again when the compositor starts again.
        let machine = Machine::read().unwrap_or_else(|error| {
            warn!(%error, "nothing is known of the machine");
            Machine::default()
        });
        let game = self
            .games
            .start(
                Launch {
                    engine,
                    system: title.system,
                    game: title.id,
                    profile,
                    content: &files.content,
                    content_dir: files.content_dir.as_deref(),
                    installed: title.installed,
                    save_dir: &save_dir,
                    picture: self.settings.preferences.picture,
                    vibration: self.settings.preferences.vibration,
                    gpu: machine.gpu.as_deref(),
                    gpu_power: machine.gpu_power,
                    vulkan: machine.vulkan,
                    program,
                    network: recipe.as_ref().is_some_and(|recipe| recipe.network),
                    app: recipe
                        .filter(|recipe| recipe.kind == Kind::App)
                        .map(|recipe| App {
                            drives: recipe.drives,
                        }),
                    background,
                },
                cancelled,
            )
            .await?;
        Ok(game)
    }
}

async fn events(game: Game) -> Fuse<BoxStream<'static, Event>> {
    let saves = game.save_errors().await.map(Event::Save);
    let discs = game.disc_drive().await.map(Event::Discs);
    let speed = game.speed().await.map(Event::Speed);
    let media = if game.background() {
        match game.events().await {
            Ok(events) => events
                .filter_map(|event| async move {
                    match event {
                        Ok(GameEvent::Media(status)) => Some(Event::Media(Ok(status))),
                        Ok(_) => None,
                        Err(error) => Some(Event::Media(Err(error))),
                    }
                })
                .boxed(),
            Err(error) => stream::iter([Event::Media(Err(error))]).boxed(),
        }
    } else {
        stream::empty().boxed()
    };
    let ending = game.clone();
    let ending = async move { Event::Ending(ending.ending().await) }.into_stream();
    let ended = async move { Event::Ended(game.ended().await) }.into_stream();
    let end = stream::select(ending, ended);
    let told = stream::select(stream::select(saves, discs), stream::select(speed, media));
    stream::select(told, end).boxed().fuse()
}

fn asks_for_keyboard(recipe: Option<&Recipe>) -> Input {
    Input::AsksForKeyboard(recipe.is_some_and(|recipe| recipe.keyboard_on_request))
}

/// Resolves when a stop comes for the program that starts; the other commands
/// until then are left in `waiting`. Never once the shell closes: a game that
/// starts then goes on, for the next shell to adopt.
async fn stop_asked(
    commands: &async_channel::Receiver<Command>,
    waiting: &mut VecDeque<Command>,
    background: bool,
) {
    while let Ok(command) = commands.recv().await {
        match command {
            Command::Stop if !background => return,
            Command::Background(command) if background && matches!(*command, Command::Stop) => {
                return;
            }
            command => waiting.push_back(command),
        }
    }
    future::pending().await
}

/// Logs a pause that did not make the game's save durable; the game keeps
/// it in memory and writes it at its next save.
fn log_paused_save(game: &Game, save: PausedSave) {
    match save {
        PausedSave::Written | PausedSave::AlreadyPaused => {}
        PausedSave::Unwritten(error) => {
            warn!(unit = %game.unit(), ?error, "paused without writing the save");
        }
        PausedSave::Unanswered => {
            warn!(unit = %game.unit(), "paused without the engine reporting its save");
        }
    }
}

#[cfg(test)]
mod tests {
    use hearth_games::InvalidGameId;

    use super::*;

    #[test]
    fn a_start_is_cancelled_by_a_stop_and_leaves_the_other_commands_in_order() {
        let (sender, commands) = async_channel::unbounded();
        let added = profiles::Request::Add {
            avatar: "cubes/fox",
        };
        let removed = profiles::Request::Remove(ProfileId::generate());
        for command in [
            Command::TakeInhibitor,
            Command::Profile(added.clone()),
            Command::Shown,
            Command::Profile(removed.clone()),
            Command::Stop,
            Command::ReleaseInhibitor,
        ] {
            assert!(sender.try_send(command).is_ok());
        }
        let mut waiting = VecDeque::new();
        async_io::block_on(stop_asked(&commands, &mut waiting, false));
        assert!(matches!(
            waiting.make_contiguous(),
            [
                Command::TakeInhibitor,
                Command::Profile(first),
                Command::Shown,
                Command::Profile(second),
            ] if (&*first, &*second) == (&added, &removed)
        ));
        assert!(matches!(commands.try_recv(), Ok(Command::ReleaseInhibitor)));

        drop(sender);
        let asked = stop_asked(&commands, &mut waiting, false).now_or_never();
        assert_eq!(asked, None, "a shell that closes cancels nothing");
    }

    #[test]
    fn play_time_is_recorded_once_and_keeps_its_fractions() -> Result<(), InvalidGameId> {
        let mut session = Session::new(ProfileId::generate(), format!("{:064x}", 1).parse()?, true);
        session.length = Duration::from_millis(1700);
        session.played = session.length;
        session.paused();
        assert_eq!(session.unrecorded(), None, "it never came to the front");

        session.shown = true;
        let first = Duration::from_secs(1);
        assert_eq!(session.unrecorded(), Some(first));
        assert_eq!(session.unrecorded(), Some(first), "until it is recorded");
        session.recorded(first);
        assert_eq!(session.unrecorded(), None, "it has not run since");
        assert!(session.length >= Duration::from_millis(1700));
        assert_eq!(session.length - session.played, first);

        session.resumed();
        session.played += Duration::from_millis(400);
        session.paused();
        assert_eq!(session.unrecorded(), Some(first));
        Ok(())
    }
}
