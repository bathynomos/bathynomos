//! The engines that the player brings: their list, those on the USB drives, the page
//! of one, and the work under way on one (`docs/design/content.md`, "Developer mode").

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use bathynomos_design::navigation::Direction;
use bathynomos_games::{PlayerEngine, SystemId};
use bathynomos_library::{Catalogue, CatalogueAddress, FoundEngine, Interruption, TransferId};
use bathynomos_recipe::ListedEngine;

use super::recipe::RecipeRefusal;
use super::settings::{EngineRow, Place, cycle};
use super::{Act, Confirm, Effect, NoticeKind, ScanId, Screen, Shell, Sleep, Subject, step_in};
use crate::catalogues::{self, NoRecipe};
use crate::drives::DriveId;
use crate::library::{InstalledEngine, Runner, SharedSystem, Unusable};
use crate::player_engines::{Failure, Report};

/// The file of an engine on a connected drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineFile {
    pub drive: DriveId,
    pub path: PathBuf,
}

/// An engine that the player can add.
#[derive(Debug, Clone, Copy)]
pub enum OfferedEngine<'a> {
    OnDrive(DriveId, &'a FoundEngine),
    /// By a catalogue.
    Listed(&'a Catalogue, &'a ListedEngine),
}

impl OfferedEngine<'_> {
    fn focused(&self) -> FocusedEngine {
        match *self {
            Self::OnDrive(drive, found) => FocusedEngine::Found(EngineFile {
                drive,
                path: found.path.clone(),
            }),
            Self::Listed(catalogue, listed) => FocusedEngine::Listed(EngineListing {
                address: catalogue.address.clone(),
                id: listed.id.clone(),
            }),
        }
    }
}

/// An engine of a catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EngineListing {
    address: CatalogueAddress,
    id: String,
}

/// A copy from a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Copy {
    pub(super) copied: u64,
    pub(super) total: u64,
    /// The player stopped it: it is about to end.
    stopping: bool,
}

impl Copy {
    pub(super) fn of(total: u64) -> Self {
        Self {
            copied: 0,
            total,
            stopping: false,
        }
    }
}

/// What is under way on an engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Work {
    Install {
        drive: DriveId,
        found: Box<FoundEngine>,
        copy: Copy,
    },
    /// Copies files that the engine needs.
    Supply {
        drive: DriveId,
        engine: Box<PlayerEngine>,
        files: Vec<PathBuf>,
        copy: Copy,
    },
    Remove,
}

impl Work {
    fn copy(&self) -> Option<&Copy> {
        match self {
            Self::Install { copy, .. } | Self::Supply { copy, .. } => Some(copy),
            Self::Remove => None,
        }
    }

    fn copy_mut(&mut self) -> Option<&mut Copy> {
        match self {
            Self::Install { copy, .. } | Self::Supply { copy, .. } => Some(copy),
            Self::Remove => None,
        }
    }
}

/// What is under way, on this engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UnderWay {
    pub(super) id: String,
    pub(super) name: String,
    pub(super) work: Work,
}

#[derive(Debug, Clone, Default)]
pub(super) struct EngineWork {
    pub(super) under_way: Option<UnderWay>,
    /// The engine of a catalogue whose recipe is on its way.
    opening: Option<(ScanId, EngineListing)>,
    /// The last one whose recipe came.
    opened: Option<(EngineListing, Box<FoundEngine>)>,
    /// The bytes that the engine of the page takes, with its id; none when they could not
    /// be measured.
    measured: Option<(String, Option<u64>)>,
}

impl EngineWork {
    /// Whether one is installed, supplied or removed.
    pub(super) fn is_under_way(&self) -> bool {
        self.under_way.is_some()
    }

    /// Whether one, or what it needs, is copied from a drive.
    pub(super) fn copies(&self) -> bool {
        self.copy().is_some()
    }

    fn copy(&self) -> Option<&Copy> {
        self.under_way.as_ref()?.work.copy()
    }
}

/// An engine that a page of Settings has in focus or shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FocusedEngine {
    Installed(String),
    Found(EngineFile),
    Listed(EngineListing),
    /// The choice of the one that runs this system.
    Choice(SystemId),
}

impl Shell {
    /// The engines that the connected drives hold, with their drives.
    pub fn engines_found(&self) -> impl Iterator<Item = (DriveId, &FoundEngine)> {
        self.import.engines()
    }

    /// The engines of the page "Add an engine": those of the drives, then those of the
    /// catalogues.
    pub fn engines_offered(&self) -> impl Iterator<Item = OfferedEngine<'_>> {
        let on_drives = self.engines_found();
        let listed = self.catalogues().iter().flat_map(|catalogue| {
            let index = catalogue.index.iter();
            let engines = index.flat_map(|index| &index.engines);
            engines.map(move |listed| OfferedEngine::Listed(catalogue, listed))
        });
        on_drives
            .map(|(drive, found)| OfferedEngine::OnDrive(drive, found))
            .chain(listed)
    }

    /// The engine of that page that has the focus.
    pub fn focused_offer(&self) -> Option<OfferedEngine<'_>> {
        match self.settings_screen.place() {
            Place::AddEngine(row) => self.engines_offered().nth(row),
            _ => None,
        }
    }

    /// Whether the recipe of an engine of a catalogue is on its way.
    pub fn is_opening_engine(&self, catalogue: &Catalogue, listed: &ListedEngine) -> bool {
        let opening = self.engine_work.opening.as_ref();
        opening.is_some_and(|(_, engine)| {
            (&engine.address, &engine.id) == (&catalogue.address, &listed.id)
        })
    }

    /// Whether a transfer that nothing holds back brings the engine `id`.
    pub fn is_engine_in_transfers(&self, id: &str) -> bool {
        let mut entries = self.transfers.of_engine(id);
        entries.any(|entry| entry.transfer.hold.is_none())
    }

    /// The engine that the player is asked about, or adds.
    pub fn engine_to_add(&self) -> Option<&FoundEngine> {
        match self.focused_offer()? {
            OfferedEngine::OnDrive(_, found) => Some(found),
            OfferedEngine::Listed(..) => Some(self.engine_to_download()?.1),
        }
    }

    /// The engine in focus, of the catalogue at this address, once its recipe is there.
    pub fn engine_to_download(&self) -> Option<(&CatalogueAddress, &FoundEngine)> {
        let focused = self.focused_offer()?.focused();
        let (opened, found) = self.engine_work.opened.as_ref()?;
        (focused == FocusedEngine::Listed(opened.clone())).then_some((&opened.address, &**found))
    }

    /// The engine installed that `found` would replace.
    pub fn replaced_by(&self, found: &FoundEngine) -> Option<&InstalledEngine> {
        let id = found.engine.as_ref().ok()?.id();
        let mut installed = self.library.installed_engines().iter();
        installed.find(|installed| installed.id == id)
    }

    /// The engine installed that takes the same games as `found`, under another id: BathynomOS
    /// could use neither.
    pub fn conflicts_with(&self, found: &FoundEngine) -> Option<&InstalledEngine> {
        let engine = found.engine.as_ref().ok()?;
        let mut installed = self.library.installed_engines().iter();
        installed.find(|installed| {
            // One refused for another reason takes no game.
            matches!(installed.problem, None | Some(Unusable::SameGamesAs(_)))
                && installed.id != engine.id()
                && installed
                    .engine
                    .as_ref()
                    .is_some_and(|other| engine.conflicts_with(other))
        })
    }

    /// The engine being copied, with the drive that holds it.
    pub fn copied_engine(&self) -> Option<(DriveId, &FoundEngine)> {
        match &self.engine_work.under_way.as_ref()?.work {
            Work::Install { drive, found, .. } => Some((*drive, found)),
            Work::Supply { .. } | Work::Remove => None,
        }
    }

    /// The bytes copied of the engine at `path` of `drive`, and those of the whole,
    /// while it is.
    pub fn engine_progress(&self, drive: DriveId, path: &Path) -> Option<(u64, u64)> {
        match &self.engine_work.under_way.as_ref()?.work {
            Work::Install {
                drive: from,
                found,
                copy,
            } if *from == drive && found.path == *path => Some((copy.copied, copy.total)),
            _ => None,
        }
    }

    /// The bytes that the engine takes with what it keeps, once measured; none inside when
    /// that failed.
    pub fn engine_size(&self, id: &str) -> Option<Option<u64>> {
        let measured = self.engine_work.measured.as_ref();
        measured.filter(|(of, _)| of == id).map(|&(_, size)| size)
    }

    /// The open game, when the engine may run it, and whether it is closing: the engine
    /// stays as it is until its end.
    pub fn engine_held_by(&self, id: &str) -> Option<(usize, bool)> {
        self.blocked_by()
            .filter(|&(game, _)| self.library.can_be_run_by(game, id))
    }

    /// The engine that the page of Settings is about.
    pub fn shown_engine(&self) -> Option<&InstalledEngine> {
        if !self.settings_open() {
            return None;
        }
        let installed = self.library.installed_engines();
        match self.settings_screen.place() {
            Place::Engine(engine, _) => installed.get(engine),
            Place::EngineFiles(_) => {
                let id = self.supplied_engine()?;
                installed.iter().find(|engine| engine.id == id)
            }
            _ => None,
        }
    }

    /// The rows of the page of an engine that take the focus.
    pub(super) fn engine_rows(&self) -> &'static [EngineRow] {
        if self
            .shown_engine()
            .is_some_and(InstalledEngine::takes_files)
        {
            &[EngineRow::ImportFiles, EngineRow::Remove]
        } else {
            &[EngineRow::Remove]
        }
    }

    /// The engine on a drive that has the focus.
    pub fn focused_file(&self) -> Option<(DriveId, &FoundEngine)> {
        match self.settings_screen.place() {
            Place::AddEngine(row) => self.engines_found().nth(row),
            _ => None,
        }
    }

    /// Whether the engine that could run `game` is being changed.
    pub(super) fn awaits_its_engine(&self, game: usize) -> bool {
        let under_way = self.engine_work.under_way.as_ref();
        let transfers = self.transfers.entries().iter();
        let installed = transfers
            .filter(|entry| entry.phase.has_turn())
            .filter_map(|entry| Some(&entry.engine.as_ref()?.engine));
        (under_way.map(|under_way| &under_way.id).into_iter())
            .chain(installed)
            .any(|id| self.library.can_be_run_by(game, id))
    }

    /// Tells the transfers which engines stay as they are for now. Developer mode takes those
    /// that are on their way with it.
    pub(super) fn follow_busy_engines(&mut self) -> Vec<Effect> {
        if !self.preferences.developer_mode {
            let mut entries = self.transfers.entries().iter();
            return if entries.any(|entry| entry.engine.is_some()) {
                self.change_transfers(|transfers| transfers.remove_engines(|_| true))
            } else {
                Vec::new()
            };
        }
        let under_way = self.engine_work.under_way.as_ref();
        let busy = self.open_games().map(|games| {
            let installed = self.library.installed_engines().iter();
            let runs = |id: &str| {
                let mut games = games.iter();
                games.any(|&game| self.library.can_be_run_by(game, id))
            };
            installed
                .map(|engine| &engine.id)
                .filter(|id| runs(id))
                .chain(under_way.map(|under_way| &under_way.id))
                .cloned()
                .collect::<BTreeSet<_>>()
        });
        if self.transfers.busy_engines() == busy.as_ref() {
            return Vec::new();
        }
        self.change_transfers(|transfers| transfers.set_busy_engines(busy))
    }

    /// A transfer that brings an engine was added: it takes the place of the others.
    pub(super) fn engine_asked(&mut self, id: TransferId) -> Vec<Effect> {
        let engine = self.transfers.get(id).and_then(|it| it.engine.as_ref());
        let Some(engine) = engine.map(|engine| engine.engine.clone()) else {
            return Vec::new();
        };
        let others = self.transfers.of_engine(&engine);
        let others: Vec<_> = others
            .map(|entry| entry.transfer.id)
            .filter(|&other| other != id)
            .collect();
        others
            .into_iter()
            .flat_map(|id| self.change_transfers(|transfers| transfers.remove(id)))
            .collect()
    }

    /// The toggle of developer mode: turning it on asks first.
    pub(super) fn switch_developer_mode(&mut self) -> Vec<Effect> {
        if !self.preferences.developer_mode {
            self.show_settings_dialog(Some(Confirm::DeveloperMode));
            Vec::new()
        } else if self.engine_work.is_under_way() {
            self.ask_to_wait();
            Vec::new()
        } else {
            self.preferences.developer_mode = false;
            vec![Effect::StoreSettings]
        }
    }

    pub(super) fn turn_on_developer_mode(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        self.preferences.developer_mode = true;
        vec![Effect::StoreSettings]
    }

    /// On the pages about engines. B goes up a page.
    pub(super) fn act_engine_page(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        let place = self.settings_screen.place();
        match (place, action) {
            (Place::EngineFiles(row), _) => return self.act_engine_files(row, action, repeat),
            (Place::Engine(engine, row), Act::Move(direction)) => {
                match step_in(self.engine_rows(), Some(row), direction) {
                    Some(row) => self.settings_screen.place = Place::Engine(engine, row),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            (Place::Engines(row), Act::Move(direction @ (Direction::Left | Direction::Right)))
                if self.engine_choice(row).is_some() =>
            {
                return self.choose_engine(row, direction == Direction::Right);
            }
            (Place::Engines(row), Act::Move(direction)) => {
                let rows: Vec<_> = (0..self.engine_choices_start()
                    + self.library.shared_systems().len())
                    .collect();
                match step_in(&rows, Some(row), direction) {
                    Some(row) => self.settings_screen.place = Place::Engines(row),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            (Place::AddEngine(row), Act::Move(direction)) => {
                let rows: Vec<_> = (0..self.engines_offered().count()).collect();
                match step_in(&rows, Some(row), direction) {
                    Some(row) => self.settings_screen.place = Place::AddEngine(row),
                    None => return self.boundary(Some(direction), repeat),
                }
            }
            (_, Act::Move(direction)) => return self.boundary(Some(direction), repeat),
            (_, Act::Back) => {
                self.settings_screen.place = match place {
                    Place::AddEngine(_) => Place::Engines(0),
                    Place::Engine(engine, _) => Place::Engines(engine + 1),
                    _ => Place::Rows,
                };
                self.stop_repeat();
            }
            (Place::Engines(0), Act::Accept) => {
                self.settings_screen.place = Place::AddEngine(0);
                self.stop_repeat();
            }
            (Place::Engines(row), Act::Accept) if self.engine_choice(row).is_none() => {
                return self.open_engine(row - 1);
            }
            (Place::AddEngine(_), Act::Accept) => return self.act_offered_engine(),
            (Place::Engine(_, EngineRow::ImportFiles), Act::Accept) => {
                return self.open_engine_files();
            }
            (Place::Engine(_, EngineRow::Remove), Act::Accept) => self.ask_to_remove_engine(),
            _ => {}
        }
        Vec::new()
    }

    /// The first row of the page of the engines that chooses one for a system, after the row
    /// that adds one and those installed.
    fn engine_choices_start(&self) -> usize {
        self.library.installed_engines().len() + 1
    }

    /// The system whose engine that row chooses.
    fn engine_choice(&self, row: usize) -> Option<&SharedSystem> {
        let choice = row.checked_sub(self.engine_choices_start())?;
        self.library.shared_systems().get(choice)
    }

    /// The place among the engines of `shared` of the one that runs its games.
    fn chosen_runner(&self, shared: &SharedSystem) -> usize {
        let chosen = self.engine_choices.get(&shared.system);
        let mut engines = shared.engines.iter();
        let place = chosen.and_then(|id| engines.position(|it| it.player_id() == Some(id)));
        place.unwrap_or_default()
    }

    /// The systems that several engines run, each with the one that runs its games.
    pub fn engines_chosen(&self) -> impl Iterator<Item = (SystemId, &Runner)> {
        let shared = self.library.shared_systems().iter();
        shared.map(|shared| (shared.system, &shared.engines[self.chosen_runner(shared)]))
    }

    /// Another engine runs the next games of a system.
    fn choose_engine(&mut self, row: usize, forward: bool) -> Vec<Effect> {
        self.stop_repeat();
        let Some(shared) = self.engine_choice(row) else {
            return Vec::new();
        };
        let mut chosen = self.chosen_runner(shared);
        let places: Vec<_> = (0..shared.engines.len()).collect();
        cycle(&mut chosen, &places, forward);
        let system = shared.system;
        match shared.engines[chosen].player_id().map(str::to_owned) {
            Some(id) => self.engine_choices.insert(system, id),
            None => self.engine_choices.remove(&system),
        };
        vec![Effect::StoreSettings]
    }

    fn open_engine(&mut self, engine: usize) -> Vec<Effect> {
        let Some(id) = self.library.installed_engines().get(engine) else {
            return Vec::new();
        };
        let id = id.id.clone();
        self.settings_screen.place = Place::Engine(engine, EngineRow::Remove);
        if let Some(&first) = self.engine_rows().first() {
            self.settings_screen.place = Place::Engine(engine, first);
        }
        self.stop_repeat();
        vec![Effect::MeasureEngine(id)]
    }

    /// A on an engine of the page: brings the recipe of one of a catalogue first.
    fn act_offered_engine(&mut self) -> Vec<Effect> {
        match self.focused_offer() {
            Some(OfferedEngine::OnDrive(drive, found)) => {
                if self.engine_progress(drive, &found.path).is_none() {
                    self.ask_to_add_engine();
                } else if !self.stops_engine() {
                    self.show_settings_dialog(Some(Confirm::StopEngine));
                }
                Vec::new()
            }
            Some(OfferedEngine::Listed(catalogue, listed)) => {
                let engine = EngineListing {
                    address: catalogue.address.clone(),
                    id: listed.id.clone(),
                };
                let listed = listed.clone();
                self.open_listed_engine(engine, listed)
            }
            None => Vec::new(),
        }
    }

    /// Whether nothing shows over Settings, which the player sees.
    fn settings_are_in_front(&self) -> bool {
        self.screen == Screen::Settings { dialog: None }
            && !self.system_layer_open()
            && !self.no_controller.is_open()
            && self.sleep != Sleep::Asleep
    }

    fn open_listed_engine(&mut self, engine: EngineListing, listed: ListedEngine) -> Vec<Effect> {
        if self.is_engine_in_transfers(&engine.id) {
            let kind = NoticeKind::CannotInstall(RecipeRefusal::UnderWay);
            self.notify(kind, Subject::Engines);
            return Vec::new();
        }
        if self.engine_work.opening.is_some() {
            return Vec::new();
        }
        let scan = self.import.next_scan();
        let address = engine.address.clone();
        self.engine_work.opening = Some((scan, engine));
        vec![Effect::Catalogue(catalogues::Command::OpenEngine {
            address,
            listed,
            scan,
        })]
    }

    /// The recipe on its way is of no use once the player left the row of its engine.
    pub(super) fn follow_opening_engine(&mut self) {
        let focused = matches!(self.screen, Screen::Settings { .. })
            .then(|| self.focused_engine())
            .flatten();
        let opening = &mut self.engine_work.opening;
        opening.take_if(|(_, engine)| focused != Some(FocusedEngine::Listed(engine.clone())));
    }

    /// The recipe of the engine that the player chose came, or not. It asks nothing under what
    /// shows over its page meanwhile.
    pub(super) fn engine_opened(
        &mut self,
        scan: ScanId,
        found: Result<Box<FoundEngine>, NoRecipe>,
    ) {
        let opening = &mut self.engine_work.opening;
        let Some((_, engine)) = opening.take_if(|(asked, _)| *asked == scan) else {
            return;
        };
        if !self.settings_are_in_front() {
            return;
        }
        match found {
            Ok(found) => {
                self.engine_work.opened = Some((engine, found));
                self.ask_to_add_engine();
            }
            Err(why) => self.notify(NoticeKind::NoRecipe(why), Subject::Engines),
        }
    }

    /// Asks to add the engine in focus, unless it cannot be added now, which a notice tells.
    fn ask_to_add_engine(&mut self) {
        let Some(found) = self.engine_to_add() else {
            return;
        };
        let engine = match &found.engine {
            Ok(engine) => engine,
            Err(reason) => {
                let kind = NoticeKind::EngineRefused(*reason);
                self.notify(kind, Subject::Engines);
                return;
            }
        };
        let is_downloaded = self.engine_to_download().is_some();
        let held = self.engine_held_by(engine.id());
        if let Some(other) = self.conflicts_with(found) {
            let kind = NoticeKind::EngineTakesGamesOf(other.name().to_owned());
            self.notify(kind, Subject::Engines);
        } else if let Some(download) = found.lacks_download().filter(|_| !is_downloaded) {
            let refusal = RecipeRefusal::LacksDownload(download.file_name().to_owned());
            self.notify(NoticeKind::CannotInstall(refusal), Subject::Engines);
        } else if self.writing() && !is_downloaded {
            self.ask_to_wait();
        } else if let Some((game, closing)) = held {
            self.tell_held(game, closing);
        } else {
            self.show_settings_dialog(Some(Confirm::AddEngine));
        }
    }

    fn ask_to_remove_engine(&mut self) {
        let Some(id) = self.shown_engine().map(|engine| engine.id.clone()) else {
            return;
        };
        if self.writing() {
            self.ask_to_wait();
        } else if let Some((game, closing)) = self.engine_held_by(&id) {
            self.tell_held(game, closing);
        } else {
            self.show_settings_dialog(Some(Confirm::RemoveEngine));
        }
    }

    pub(super) fn tell_held(&mut self, game: usize, closing: bool) {
        let kind = if closing {
            NoticeKind::GameClosing
        } else {
            NoticeKind::CloseFirst
        };
        self.notify(kind, Subject::Game(game));
    }

    /// The player confirmed that the engine in focus is added.
    pub(super) fn add_engine(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        if self.engine_to_download().is_some() {
            return vec![Effect::DownloadEngine];
        }
        let Some((drive, found)) = self.focused_file() else {
            return Vec::new();
        };
        let Ok(engine) = &found.engine else {
            return Vec::new();
        };
        let name = engine.player().map(|player| player.name().to_owned());
        let under_way = UnderWay {
            id: engine.id().to_owned(),
            name: name.unwrap_or_default(),
            work: Work::Install {
                drive,
                found: Box::new(found.clone()),
                copy: Copy::of(found.size),
            },
        };
        let mut effects = self.remove_transfers_of_engine(&under_way.id);
        self.engine_work.under_way = Some(under_way);
        effects.push(Effect::AddEngine);
        effects
    }

    /// What brings the engine `id` gives way to what the player asks now.
    fn remove_transfers_of_engine(&mut self, id: &str) -> Vec<Effect> {
        self.change_transfers(|transfers| transfers.remove_engines(|engine| engine == id))
    }

    /// Whether the player stopped the copy that is about to end.
    pub(super) fn stops_engine(&self) -> bool {
        self.engine_work.copy().is_some_and(|copy| copy.stopping)
    }

    /// The player confirmed that the copy stops; its report tells its end.
    pub(super) fn stop_engine(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let under_way = self.engine_work.under_way.as_mut();
        match under_way.and_then(|under_way| under_way.work.copy_mut()) {
            Some(copy) => {
                copy.stopping = true;
                vec![Effect::StopEngine]
            }
            None => Vec::new(),
        }
    }

    /// The player confirmed that the engine of the page goes.
    pub(super) fn remove_engine(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        let Some(engine) = self.shown_engine() else {
            return Vec::new();
        };
        let (id, name) = (engine.id.clone(), engine.name().to_owned());
        let mut effects = self.remove_transfers_of_engine(&id);
        self.engine_work.under_way = Some(UnderWay {
            id: id.clone(),
            name,
            work: Work::Remove,
        });
        effects.push(Effect::RemoveEngine(id));
        effects
    }

    pub(super) fn engine_reported(&mut self, report: Report) -> Vec<Effect> {
        let ended = match report {
            Report::Progress { copied, total } => {
                let under_way = self.engine_work.under_way.as_mut();
                if let Some(copy) = under_way.and_then(|it| it.work.copy_mut()) {
                    (copy.copied, copy.total) = (copied, total);
                }
                return Vec::new();
            }
            Report::Measured { id, size } => {
                // The page of another may have opened since.
                if self.shown_engine().is_some_and(|engine| engine.id == id) {
                    self.engine_work.measured = Some((id, size));
                }
                return Vec::new();
            }
            Report::Supplied(files) => return self.files_supplied(files),
            Report::Listed(id, folder) => {
                self.folder_listed(id, folder);
                return Vec::new();
            }
            Report::Installed(Ok(())) => {
                let name = self.end_engine_work_named();
                self.notify(NoticeKind::EngineReady(name), Subject::Engines);
                // The page open may be that of the engine replaced.
                let mut effects = self.measure_shown_engine();
                effects.extend(self.measure_storage());
                return effects;
            }
            Report::NotAsked(name, failure) => {
                self.notify(NoticeKind::EngineNotAdded(name, failure), Subject::Engines);
                return Vec::new();
            }
            Report::Installed(Err(failure)) => match failure {
                Failure::Interrupted(Interruption::Stopped) => {
                    self.end_engine_work();
                    return Vec::new();
                }
                failure => {
                    let name = self.end_engine_work_named();
                    self.notify(NoticeKind::EngineNotAdded(name, failure), Subject::Engines);
                    return Vec::new();
                }
            },
            Report::Removed { gone: true } => {
                self.end_engine_work();
                return self.measure_storage();
            }
            Report::Removed { gone: false } => NoticeKind::EngineNotRemoved,
        };
        let name = self.end_engine_work_named();
        self.notify(ended(name), Subject::Engines);
        Vec::new()
    }

    pub(super) fn measure_shown_engine(&self) -> Vec<Effect> {
        let shown = self.shown_engine().into_iter();
        shown
            .map(|engine| Effect::MeasureEngine(engine.id.clone()))
            .collect()
    }

    /// What was under way ended.
    pub(super) fn end_engine_work(&mut self) -> Option<UnderWay> {
        if matches!(
            self.settings_dialog(),
            Some(Confirm::StopEngine | Confirm::StopFiles)
        ) {
            self.show_settings_dialog(None);
        }
        self.engine_work.under_way.take()
    }

    /// The same; the name of its engine.
    fn end_engine_work_named(&mut self) -> String {
        let ended = self.end_engine_work();
        ended.map(|under_way| under_way.name).unwrap_or_default()
    }

    /// The engine that a page has in focus or shows, while Settings is open.
    pub(super) fn focused_engine(&self) -> Option<FocusedEngine> {
        if !self.settings_open() {
            return None;
        }
        let installed = self.library.installed_engines();
        let installed = match self.settings_screen.place() {
            Place::Engines(row) => {
                if let Some(shared) = self.engine_choice(row) {
                    return Some(FocusedEngine::Choice(shared.system));
                }
                installed.get(row.checked_sub(1)?)
            }
            Place::Engine(engine, _) => installed.get(engine),
            Place::EngineFiles(_) => {
                return Some(FocusedEngine::Installed(self.supplied_engine()?.to_owned()));
            }
            _ => return Some(self.focused_offer()?.focused()),
        };
        installed.map(|engine| FocusedEngine::Installed(engine.id.clone()))
    }

    /// The lists of engines changed: the focus stays on `before`, or goes to the one that
    /// took its place, or else to the last. The page of an engine that went closes, as a
    /// dialog about it does.
    pub(super) fn follow_focused_engine(&mut self, before: Option<FocusedEngine>) {
        let installed = self.library.installed_engines();
        let place = match (self.settings_screen.place(), &before) {
            (Place::Engines(row), Some(FocusedEngine::Installed(id))) => {
                let at = installed.iter().position(|engine| engine.id == *id);
                Place::Engines(at.map_or(row.min(installed.len()), |at| at + 1))
            }
            (Place::Engines(_), Some(FocusedEngine::Choice(system))) => {
                let mut shared = self.library.shared_systems().iter();
                let at = shared.position(|shared| shared.system == *system);
                Place::Engines(at.map_or(installed.len(), |at| self.engine_choices_start() + at))
            }
            (Place::EngineFiles(row), Some(FocusedEngine::Installed(id))) => {
                match installed.iter().position(|engine| engine.id == *id) {
                    Some(at) if installed[at].takes_files() => Place::EngineFiles(row),
                    Some(at) => Place::Engine(at, EngineRow::Remove),
                    None => Place::Engines(0),
                }
            }
            (Place::Engine(engine, row), Some(FocusedEngine::Installed(id))) => {
                match installed.iter().position(|engine| engine.id == *id) {
                    Some(at) => Place::Engine(at, row),
                    None => Place::Engines((engine + 1).min(installed.len())),
                }
            }
            (Place::AddEngine(row), Some(before)) => {
                let mut offered = self.engines_offered();
                let at = offered.position(|offered| offered.focused() == *before);
                let last = self.engines_offered().count().saturating_sub(1);
                Place::AddEngine(at.unwrap_or(row.min(last)))
            }
            _ => return,
        };
        self.settings_screen.place = place;
        if let Place::Engine(engine, row) = place
            && !self.engine_rows().contains(&row)
        {
            self.settings_screen.place = Place::Engine(engine, EngineRow::Remove);
        }
        if self.focused_engine() != before {
            let about = [
                Confirm::AddEngine,
                Confirm::StopEngine,
                Confirm::StopFiles,
                Confirm::RemoveEngine,
            ];
            if self
                .settings_dialog()
                .is_some_and(|asked| about.contains(&asked))
            {
                self.show_settings_dialog(None);
            }
            self.swallow_accept();
        }
    }
}
