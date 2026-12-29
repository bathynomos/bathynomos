//! The part of the view that shows the engines that the player brings
//! (`docs/design/content.md`, "Developer mode").

use std::path::Path;

use bathynomos_games::{Engine, PlayerEngine, SystemId};
use bathynomos_library::{Catalogue, DriveFolder, FoundEngine};
use bathynomos_recipe::ListedEngine;
use cxx_qt_lib::{QList, QString, QVariant};

use crate::bridge::controller::ffi;
use crate::controller::{
    QVariantMap, ShellController, bytes, import_failure, index, map, maps, system,
};
use crate::drives::{Drive, DriveId};
use crate::library::{InstalledEngine, Runner, Unusable};
use crate::state::{self, Confirm, FileBrowser, Listing, OfferedEngine, Place, Shell};

#[derive(Clone, PartialEq)]
pub struct EnginesView {
    developer_mode: bool,
    installed: Vec<InstalledView>,
    chosen: Vec<ChosenView>,
    found: Vec<FoundView>,
    drives: ffi::EngineDrives,
    /// What the page of an engine shows.
    shown: Option<ShownView>,
    files: FilesView,
    /// What a dialog asks about.
    asked: Option<AskedView>,
}

/// A system, and the name that an engine gives it; empty for one that BathynomOS knows.
#[derive(Clone, PartialEq)]
pub struct SystemView {
    pub system: ffi::System,
    pub name: String,
}

impl SystemView {
    pub fn of((id, name): (SystemId, &str)) -> Self {
        Self {
            system: system(id),
            name: name.to_owned(),
        }
    }
}

#[derive(Clone, PartialEq)]
struct InstalledView {
    name: String,
    systems: Vec<SystemView>,
    network: bool,
    problem: ffi::EngineProblem,
    /// The engine that takes the same games, for that problem.
    other: String,
}

/// The engine that runs a system that others run too.
#[derive(Clone, PartialEq)]
struct ChosenView {
    system: ffi::System,
    /// Empty for BathynomOS's own.
    engine: String,
}

#[derive(Clone, PartialEq)]
struct FoundView {
    /// That of the file for one that cannot be added.
    name: String,
    systems: Vec<SystemView>,
    size: u64,
    failure: Option<ffi::ImportFailure>,
    /// The bytes copied and those of the whole, while it is copied.
    progress: Option<(u64, u64)>,
    /// The name of the installed engine that takes the same games; empty without one.
    other: String,
    /// The name of the file that its recipe needs and its drive lacks; empty without one.
    lacks: String,
    /// Whether the open game keeps it from replacing the one installed.
    held: bool,
    /// The name of the catalogue that offers it; empty for one of a drive.
    catalogue: String,
    /// The address of that catalogue.
    address: String,
    /// Whether its recipe is on its way.
    opening: bool,
    /// Whether it is among the downloads.
    coming: bool,
}

#[derive(Clone, PartialEq)]
struct ShownView {
    engine: InstalledView,
    /// Once measured; none inside when that failed.
    size: Option<Option<u64>>,
    held: bool,
    takes_files: bool,
    /// The bytes copied and those of the whole, while files are copied for it.
    progress: Option<(u64, u64)>,
}

/// The page that imports the files that an engine needs.
#[derive(Clone, PartialEq)]
struct FilesView {
    page: ffi::EngineFilesPage,
    folder: String,
    /// The drive, the folder or the file in focus.
    focused: Option<FileView>,
    chosen: usize,
    size: u64,
}

#[derive(Clone, PartialEq)]
pub(crate) struct FileView {
    name: String,
    folder: bool,
    /// Where one is known.
    size: Option<u64>,
    chosen: bool,
    failure: Option<ffi::ImportFailure>,
}

#[derive(Clone, PartialEq)]
struct AskedView {
    question: ffi::EngineQuestion,
    name: String,
    /// Whether an engine about to be added uses the network.
    network: bool,
}

fn systems(engine: &Engine) -> Vec<SystemView> {
    let declared = engine.player().map_or(&[][..], PlayerEngine::systems);
    let name = |id| {
        let console = declared.iter().find(|console| console.system == id);
        console.map_or("", |console| console.name.as_str())
    };
    let ids = engine.systems().iter();
    ids.map(|&id| SystemView::of((id, name(id)))).collect()
}

fn name_of(engine: &Engine) -> String {
    let player = engine.player();
    player.map_or_else(String::new, |player| player.name().to_owned())
}

fn uses_network(engine: &Engine) -> bool {
    engine.player().is_some_and(PlayerEngine::network)
}

impl InstalledView {
    fn of(installed: &InstalledEngine) -> Self {
        let (problem, other) = match &installed.problem {
            None => (ffi::EngineProblem::NoProblem, ""),
            Some(Unusable::NeedsNewerBathynomos) => {
                (ffi::EngineProblem::EngineNeedsNewerBathynomos, "")
            }
            Some(Unusable::SameGamesAs(other)) => {
                (ffi::EngineProblem::EngineTakesSameGames, other.as_str())
            }
            Some(Unusable::InvalidManifest) => (ffi::EngineProblem::EngineHasMistake, ""),
        };
        Self {
            name: installed.name().to_owned(),
            systems: installed.engine.as_ref().map(systems).unwrap_or_default(),
            network: installed.engine.as_ref().is_some_and(uses_network),
            problem,
            other: other.to_owned(),
        }
    }

    fn entries(&self) -> [(&'static str, QVariant); 5] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("systems", QVariant::from(&system_maps(&self.systems))),
            ("network", QVariant::from(&self.network)),
            ("problem", QVariant::from(&self.problem.repr)),
            ("other", QVariant::from(&QString::from(self.other.as_str()))),
        ]
    }
}

impl ChosenView {
    fn of((id, runner): (SystemId, &Runner)) -> Self {
        Self {
            system: system(id),
            engine: match runner {
                Runner::BathynomOS => String::new(),
                Runner::Player { name, .. } => name.clone(),
            },
        }
    }

    fn entries(&self) -> [(&'static str, QVariant); 2] {
        [
            ("system", QVariant::from(&self.system.repr)),
            (
                "engine",
                QVariant::from(&QString::from(self.engine.as_str())),
            ),
        ]
    }
}

impl FoundView {
    fn of(shell: &Shell, offered: OfferedEngine<'_>) -> Self {
        match offered {
            OfferedEngine::OnDrive(drive, found) => Self::of_file(shell, drive, found),
            OfferedEngine::Listed(catalogue, listed) => Self::of_listed(shell, catalogue, listed),
        }
    }

    /// What it is, but for its name, is known once its recipe is there.
    fn of_listed(shell: &Shell, catalogue: &Catalogue, listed: &ListedEngine) -> Self {
        Self {
            name: (listed.title)
                .in_language(shell.language().code())
                .to_owned(),
            systems: Vec::new(),
            size: 0,
            failure: None,
            progress: None,
            other: String::new(),
            lacks: String::new(),
            held: shell.engine_held_by(&listed.id).is_some(),
            catalogue: state::name_of(catalogue).to_owned(),
            address: catalogue.address.to_string(),
            opening: shell.is_opening_engine(catalogue, listed),
            coming: shell.is_engine_in_transfers(&listed.id),
        }
    }

    fn of_file(shell: &Shell, drive: DriveId, found: &FoundEngine) -> Self {
        let engine = found.engine.as_ref();
        Self {
            name: engine.map_or_else(|_| file_name(&found.path), name_of),
            systems: engine.map(systems).unwrap_or_default(),
            size: found.size,
            failure: engine.err().map(|&reason| import_failure(reason)),
            progress: shell.engine_progress(drive, &found.path),
            other: shell
                .conflicts_with(found)
                .map_or_else(String::new, |other| other.name().to_owned()),
            lacks: found
                .lacks_download()
                .map_or_else(String::new, |download| download.file_name().to_owned()),
            held: engine.is_ok_and(|engine| shell.engine_held_by(engine.id()).is_some()),
            catalogue: String::new(),
            address: String::new(),
            opening: false,
            coming: false,
        }
    }

    fn entries(&self) -> [(&'static str, QVariant); 13] {
        let (copied, total) = self.progress.unzip();
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("systems", QVariant::from(&system_maps(&self.systems))),
            ("size", QVariant::from(&bytes(self.size))),
            (
                "failure",
                QVariant::from(&self.failure.map_or(-1, |failure| failure.repr)),
            ),
            ("copied", QVariant::from(&copied.map_or(-1.0, bytes))),
            ("total", QVariant::from(&total.map_or(-1.0, bytes))),
            ("other", QVariant::from(&QString::from(self.other.as_str()))),
            ("lacks", QVariant::from(&QString::from(self.lacks.as_str()))),
            ("held", QVariant::from(&self.held)),
            (
                "catalogue",
                QVariant::from(&QString::from(self.catalogue.as_str())),
            ),
            (
                "address",
                QVariant::from(&QString::from(self.address.as_str())),
            ),
            ("opening", QVariant::from(&self.opening)),
            ("coming", QVariant::from(&self.coming)),
        ]
    }
}

impl FilesView {
    fn of(shell: &Shell) -> Self {
        let mut view = Self {
            page: ffi::EngineFilesPage::NoDriveForFiles,
            folder: String::new(),
            focused: None,
            chosen: 0,
            size: 0,
        };
        let Some(browser) = shell.file_browser() else {
            return view;
        };
        let Place::EngineFiles(row) = shell.settings_screen().place() else {
            return view;
        };
        let Some(folder) = browser.folder() else {
            view.focused = shell.drive_roots().nth(row).map(FileView::of_drive);
            if view.focused.is_some() {
                view.page = ffi::EngineFilesPage::DrivesForFiles;
            }
            return view;
        };
        view.folder = if browser.level() > 1 {
            file_name(folder)
        } else {
            let mut roots = shell.drive_roots();
            let root = roots.find(|(_, root)| *root == folder);
            root.map(root_name).unwrap_or_default()
        };
        view.page = match browser.listing() {
            Listing::Reading(_) => ffi::EngineFilesPage::ReadingFolder,
            Listing::Unreadable => ffi::EngineFilesPage::UnreadableFolder,
            Listing::Read(DriveFolder { cut: true, .. }) => ffi::EngineFilesPage::FolderCut,
            Listing::Read(_) => ffi::EngineFilesPage::FolderRead,
        };
        view.focused = row
            .checked_sub(1)
            .and_then(|entry| FileView::of_entry(browser, entry));
        view.chosen = browser.chosen().count();
        view.size = browser.chosen_size();
        view
    }
}

fn root_name((drive, mount): (&Drive, &Path)) -> String {
    drive.labels.get(mount).cloned().unwrap_or_default()
}

impl FileView {
    /// Those that the page lists: the drives, or what the folder holds.
    pub(crate) fn all(shell: &Shell) -> Vec<Self> {
        let Some(browser) = shell.file_browser() else {
            return Vec::new();
        };
        if browser.folder().is_none() {
            return shell.drive_roots().map(Self::of_drive).collect();
        }
        (0..browser.entries().len())
            .filter_map(|entry| Self::of_entry(browser, entry))
            .collect()
    }

    /// A drive, or one of its file systems when it has several.
    fn of_drive((drive, mount): (&Drive, &Path)) -> Self {
        Self {
            name: root_name((drive, mount)),
            folder: true,
            size: (drive.mounts.len() == 1).then_some(drive.size),
            chosen: false,
            failure: None,
        }
    }

    fn of_entry(browser: &FileBrowser, at: usize) -> Option<Self> {
        let entry = browser.entries().get(at)?;
        Some(Self {
            name: file_name(&entry.path),
            folder: entry.folder,
            size: (!entry.folder).then_some(entry.size),
            chosen: browser.has_chosen(at),
            failure: browser.left_out(&entry.path).map(import_failure),
        })
    }

    fn entries(&self) -> [(&'static str, QVariant); 5] {
        [
            ("name", QVariant::from(&QString::from(self.name.as_str()))),
            ("folder", QVariant::from(&self.folder)),
            ("size", QVariant::from(&self.size.map_or(-1.0, bytes))),
            ("chosen", QVariant::from(&self.chosen)),
            (
                "failure",
                QVariant::from(&self.failure.map_or(-1, |failure| failure.repr)),
            ),
        ]
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

pub fn system_maps(systems: &[SystemView]) -> QList<QVariant> {
    maps(systems.iter().map(|view| {
        [
            ("system", QVariant::from(&view.system.repr)),
            ("name", QVariant::from(&QString::from(view.name.as_str()))),
        ]
    }))
}

impl EnginesView {
    pub fn of(shell: &Shell) -> Self {
        Self {
            developer_mode: shell.preferences().developer_mode,
            installed: shell
                .library()
                .installed_engines()
                .iter()
                .map(InstalledView::of)
                .collect(),
            chosen: shell.engines_chosen().map(ChosenView::of).collect(),
            found: shell
                .engines_offered()
                .map(|offered| FoundView::of(shell, offered))
                .collect(),
            drives: if shell.import().reads() {
                ffi::EngineDrives::ReadingDrives
            } else if shell.import().drives().len() == 0 {
                ffi::EngineDrives::NoDrives
            } else {
                ffi::EngineDrives::DrivesRead
            },
            shown: shell.shown_engine().map(|engine| ShownView {
                engine: InstalledView::of(engine),
                size: shell.engine_size(&engine.id),
                held: shell.engine_held_by(&engine.id).is_some(),
                takes_files: engine.takes_files(),
                progress: shell.supply_progress(&engine.id),
            }),
            files: FilesView::of(shell),
            asked: AskedView::of(shell),
        }
    }

    /// As it follows `before`: a dialog keeps what it says while it fades out.
    pub fn after(mut self, before: &Self) -> Self {
        if self.asked.is_none() {
            self.asked.clone_from(&before.asked);
        }
        self
    }

    /// Whether the dialog that shows is about to add an engine that uses the network.
    pub(crate) fn asks_about_network(&self) -> bool {
        self.asked.as_ref().is_some_and(|asked| asked.network)
    }
}

impl AskedView {
    fn of(shell: &Shell) -> Option<Self> {
        let confirm = shell.settings_dialog()?;
        let found = || {
            let found = shell.engine_to_add()?;
            Some((name_of(found.engine.as_ref().ok()?), found))
        };
        let mut network = false;
        let (question, name) = match confirm {
            Confirm::DeveloperMode => (ffi::EngineQuestion::TurnOnDeveloperMode, String::new()),
            Confirm::AddEngine => {
                let (name, found) = found()?;
                network = found.engine.as_ref().is_ok_and(uses_network);
                let question = if shell.replaced_by(found).is_some() {
                    ffi::EngineQuestion::ReplaceEngine
                } else {
                    ffi::EngineQuestion::AddEngine
                };
                (question, name)
            }
            Confirm::StopEngine => (ffi::EngineQuestion::StopEngine, found()?.0),
            Confirm::StopFiles => {
                let engine = shell.shown_engine()?;
                (ffi::EngineQuestion::StopFiles, engine.name().to_owned())
            }
            Confirm::RemoveEngine => {
                let engine = shell.shown_engine()?;
                (ffi::EngineQuestion::RemoveEngine, engine.name().to_owned())
            }
            _ => return None,
        };
        Some(Self {
            question,
            name,
            network,
        })
    }
}

impl ShellController {
    pub(crate) fn developer_mode(&self) -> bool {
        self.engines_view().developer_mode
    }

    pub(crate) fn engines(&self) -> QList<QVariant> {
        maps(
            self.engines_view()
                .installed
                .iter()
                .map(InstalledView::entries),
        )
    }

    pub(crate) fn chosen_engines(&self) -> QList<QVariant> {
        maps(self.engines_view().chosen.iter().map(ChosenView::entries))
    }

    pub(crate) fn found_engines(&self) -> QList<QVariant> {
        maps(self.engines_view().found.iter().map(FoundView::entries))
    }

    pub(crate) fn engine_drives(&self) -> ffi::EngineDrives {
        self.engines_view().drives
    }

    pub(crate) fn shown_engine(&self) -> QVariantMap {
        let Some(shown) = &self.engines_view().shown else {
            return QVariantMap::default();
        };
        let mut entries = map(shown.engine.entries());
        entries.insert(
            QString::from("size"),
            QVariant::from(&shown.size.flatten().map_or(-1.0, bytes)),
        );
        entries.insert(
            QString::from("measurable"),
            QVariant::from(&(shown.size != Some(None))),
        );
        entries.insert(QString::from("held"), QVariant::from(&shown.held));
        entries.insert(
            QString::from("takesFiles"),
            QVariant::from(&shown.takes_files),
        );
        let (copied, total) = shown.progress.unzip();
        for (key, size) in [("copied", copied), ("total", total)] {
            let size = size.map_or(-1.0, bytes);
            entries.insert(QString::from(key), QVariant::from(&size));
        }
        entries
    }

    pub(crate) fn engine_files_page(&self) -> ffi::EngineFilesPage {
        self.engines_view().files.page
    }

    pub(crate) fn engine_folder(&self) -> QString {
        QString::from(self.engines_view().files.folder.as_str())
    }

    pub(crate) fn engine_files(&self) -> QList<QVariant> {
        maps(self.engine_files_view().iter().map(FileView::entries))
    }

    pub(crate) fn focused_file(&self) -> QVariantMap {
        let focused = self.engines_view().files.focused.as_ref();
        focused.map_or_else(QVariantMap::default, |file| map(file.entries()))
    }

    pub(crate) fn chosen_files(&self) -> i32 {
        index(self.engines_view().files.chosen)
    }

    pub(crate) fn chosen_files_size(&self) -> f64 {
        bytes(self.engines_view().files.size)
    }

    pub(crate) fn engine_question(&self) -> ffi::EngineQuestion {
        let asked = self.engines_view().asked.as_ref();
        asked.map_or(ffi::EngineQuestion::NoQuestion, |asked| asked.question)
    }

    pub(crate) fn asked_engine(&self) -> QString {
        let asked = self.engines_view().asked.as_ref();
        QString::from(asked.map_or("", |asked| asked.name.as_str()))
    }

    pub(crate) fn asked_engine_network(&self) -> bool {
        self.engines_view().asks_about_network()
    }
}
