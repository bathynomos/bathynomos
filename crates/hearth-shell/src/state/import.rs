//! Importing games from a USB drive: the drives and what they hold, the
//! steps of the Import screen, and the copy, which goes on while the screen
//! is closed (`docs/design/content.md`, "Import").

use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use hearth_games::{GameId, SystemId};
use hearth_library::{ImportEnd, ImportReport, Interruption, NotImported, Place as GamesPlace};

use super::{
    Accepts, Act, Confirm, Dialog, Direction, Effect, MenuOver, NoticeKind, Options, Screen, Shell,
    Subject, step_in,
};
use crate::drives::{Drive, DriveId};
use crate::importer::{Found, Item, Report};
use crate::library::Library;

/// The time left shows once the copy has lasted this long.
pub const REMAINING_AFTER_MS: u64 = 5000;

/// One scan of a drive: a drive read again has another.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ScanId(pub u32);

/// Reading a drive.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Scan {
    Running {
        id: ScanId,
        /// Those examined so far.
        files: u64,
    },
    /// The drive cannot be read.
    Unreadable,
    Ended(Arc<Found>),
}

/// A connected drive.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    drive: Drive,
    scan: Scan,
    /// The result of the scan has yet to be announced.
    announce: bool,
}

impl Source {
    fn found(&self) -> Option<&Arc<Found>> {
        match &self.scan {
            Scan::Ended(found) => Some(found),
            Scan::Running { .. } | Scan::Unreadable => None,
        }
    }

    fn holds_something(&self) -> bool {
        self.found().is_some_and(|found| !found.contents.is_empty())
    }

    /// How many of its games are not on the console yet.
    fn new_games(&self) -> usize {
        self.found()
            .map_or(0, |found| found.contents.new_games().count())
    }

    /// Whether it holds system software that is not on the console yet.
    fn has_new_software(&self) -> bool {
        self.found()
            .is_some_and(|found| found.contents.new_system_software().next().is_some())
    }
}

/// What is chosen on a drive.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Choice {
    /// Rows of what was found.
    included: BTreeSet<usize>,
    /// The focused row; none while the button has the focus.
    focus: Option<usize>,
}

/// How much is chosen on a drive.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    pub games: usize,
    /// How many consoles it has the system software of.
    pub software: usize,
    pub bytes: u64,
    /// The part of `bytes` that goes to the console wherever the games go.
    software_bytes: u64,
}

impl Selection {
    fn add(mut self, item: Item<'_>) -> Self {
        let size = item.size();
        self.bytes = self.bytes.saturating_add(size);
        if item.is_software() {
            self.software += 1;
            self.software_bytes += size;
        } else {
            self.games += 1;
        }
        self
    }

    pub fn is_empty(self) -> bool {
        self.games + self.software == 0
    }
}

/// An import that copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copying {
    drive: DriveId,
    label: Option<String>,
    found: Arc<Found>,
    /// Rows of what was found.
    rows: Vec<usize>,
    /// How many of them, the first ones, are system software.
    software: usize,
    /// Where the games go.
    place: GamesPlace,
    index: usize,
    copied: u64,
    /// Bytes of `copied` that were there when the import started.
    kept: u64,
    total: u64,
    started_ms: u64,
    /// The player stopped it: it is about to end.
    stopping: bool,
    /// The drive that the games go to went.
    place_gone: bool,
    /// The drive connected last when the one it reads went.
    last_before_removal: Option<DriveId>,
}

impl Copying {
    /// The row being copied.
    pub fn row(&self) -> Option<usize> {
        self.rows.get(self.index).copied()
    }

    /// The position of the game being copied, from 0, among those of the import.
    pub fn game_index(&self) -> usize {
        self.index.saturating_sub(self.software)
    }

    /// The rows of the import.
    pub fn rows(&self) -> &[usize] {
        &self.rows
    }

    /// How many games it copies.
    pub fn games(&self) -> usize {
        self.rows.len() - self.software
    }

    pub fn drive(&self) -> DriveId {
        self.drive
    }

    /// The label of the drive.
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// Where the games go.
    pub fn place(&self) -> GamesPlace {
        self.place
    }

    /// What the scan that the rows were chosen from found.
    pub fn found(&self) -> &Arc<Found> {
        &self.found
    }

    /// Bytes copied, and those of the whole import.
    pub fn progress(&self) -> (u64, u64) {
        (self.copied, self.total)
    }

    /// The seconds left at the rate so far; none until it is steady.
    fn remaining_seconds(&self, now_ms: u64) -> Option<u64> {
        let elapsed = now_ms.saturating_sub(self.started_ms);
        let read = self.copied.saturating_sub(self.kept);
        if elapsed < REMAINING_AFTER_MS || read == 0 {
            return None;
        }
        let left = u128::from(self.total.saturating_sub(self.copied));
        let ms = left * u128::from(elapsed) / u128::from(read);
        u64::try_from(ms / 1000).ok()
    }
}

/// How an import ended, for the screen that says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum End {
    /// Every game was handled, or the player stopped.
    Done,
    DriveRemoved,
    /// The drive that the games went to was removed.
    PlaceRemoved,
    StorageFull,
}

/// An import that ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    drive: DriveId,
    /// Where the games went.
    place: GamesPlace,
    end: End,
    imported: usize,
    already_on_console: usize,
    /// How many consoles got their system software.
    software: usize,
    /// How many had the same.
    software_there: usize,
    /// The games of the import.
    games: usize,
    not_imported: Arc<[NotImported]>,
    /// The first line of the list that shows.
    first_line: usize,
    /// The drive connected last when that of the import went, or when the
    /// import ended.
    last_drive: DriveId,
}

impl Outcome {
    /// `last_drive` is the drive connected last.
    fn new(copying: &Copying, report: ImportReport, last_drive: DriveId) -> Self {
        let end = match report.end {
            ImportEnd::Completed | ImportEnd::Interrupted(Interruption::Stopped) => End::Done,
            ImportEnd::Interrupted(Interruption::DriveRemoved) if copying.place_gone => {
                End::PlaceRemoved
            }
            ImportEnd::Interrupted(Interruption::DriveRemoved) => End::DriveRemoved,
            ImportEnd::StorageFull => End::StorageFull,
        };
        let mut not_imported = report.not_imported;
        not_imported.extend(copying.found.contents.refused.iter().cloned());
        Self {
            drive: copying.drive,
            place: copying.place,
            end,
            imported: report.imported.len(),
            already_on_console: report.already_on_console,
            software: report.system_software,
            software_there: report.system_software_there,
            games: copying.games(),
            not_imported: not_imported.into(),
            first_line: 0,
            last_drive: copying.last_before_removal.unwrap_or(last_drive),
        }
    }

    /// The drive the games came from.
    #[cfg(test)]
    pub(super) fn drive(&self) -> DriveId {
        self.drive
    }

    /// Whether the drive that the games went to was removed.
    pub fn lost_its_place(&self) -> bool {
        self.end == End::PlaceRemoved
    }

    pub fn imported(&self) -> usize {
        self.imported
    }

    pub fn already_on_console(&self) -> usize {
        self.already_on_console
    }

    /// Whether system software was imported.
    pub fn imported_software(&self) -> bool {
        self.software > 0
    }

    /// Whether the console had the same system software.
    pub fn had_software(&self) -> bool {
        self.software_there > 0
    }

    pub fn games(&self) -> usize {
        self.games
    }

    /// The files that were not imported, and why.
    pub fn not_imported(&self) -> &Arc<[NotImported]> {
        &self.not_imported
    }

    pub fn first_line(&self) -> usize {
        self.first_line
    }
}

/// Where the Import screen is; what a drive holds decides what
/// [`Step::Drive`] shows.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    NoDrive,
    SeveralDrives { focus: DriveId },
    Drive { id: DriveId, choice: Choice },
    Copy,
    Ended(Outcome),
}

/// What the Import screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImportStep {
    NoDrive,
    Reading,
    Unreadable,
    NothingFound,
    SeveralDrives,
    Choose,
    Copy,
    Done,
    DriveRemoved,
    StorageFull,
    /// The help on preparing a drive, over the step that opened it.
    Help,
}

/// What A does on the Import screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ImportAccept {
    Help,
    /// Reads the drive.
    Drive(DriveId),
    /// Copies what is chosen, or says why it cannot.
    Start,
    /// Includes the row, or leaves it out.
    Toggle(usize),
    /// Asks whether to stop the copy.
    Stop,
    /// Closes the screen, whose import has ended.
    Finish,
}

#[derive(Debug, Clone, Default)]
pub struct Import {
    /// In the order they were connected.
    drives: Vec<Source>,
    copying: Option<Copying>,
    /// While the screen is open.
    step: Option<Step>,
    /// Whether the help shows over the step.
    help: bool,
    /// The lines of a list that the view shows at once.
    visible_lines: usize,
    /// The last scan asked for.
    last_scan: ScanId,
    /// The games that are leaving the console. The drives wait for them to be
    /// gone, to be read only once.
    removing: HashSet<GameId>,
    /// The details of the game that opened the screen for its system software.
    pub(super) opened_from: Option<Options>,
}

impl Import {
    /// A scan of `drive`, which takes the place of any before, and what asks
    /// for it, unless it waits.
    fn scan(&mut self, drive: &Drive) -> (Scan, Option<Effect>) {
        self.last_scan.0 += 1;
        let id = self.last_scan;
        let effect = Effect::ScanDrive {
            drive: drive.id,
            scan: id,
            mounts: drive.mounts.clone(),
        };
        let effect = self.removing.is_empty().then_some(effect);
        (Scan::Running { id, files: 0 }, effect)
    }

    /// Whether games are leaving the console.
    pub(super) fn removes_games(&self) -> bool {
        !self.removing.is_empty()
    }

    /// The scan of `drive` under way.
    #[cfg(test)]
    pub(super) fn running_scan(&self, drive: DriveId) -> Option<ScanId> {
        match self.source(drive)?.scan {
            Scan::Running { id, .. } => Some(id),
            Scan::Unreadable | Scan::Ended(_) => None,
        }
    }

    /// The scan of `drive` under way, if it is `scan`: a report of an
    /// earlier one no longer counts.
    fn running(&mut self, drive: DriveId, scan: ScanId) -> Option<&mut Source> {
        self.source_mut(drive)
            .filter(|source| matches!(source.scan, Scan::Running { id, .. } if id == scan))
    }

    fn source(&self, id: DriveId) -> Option<&Source> {
        self.drives.iter().find(|source| source.drive.id == id)
    }

    fn source_mut(&mut self, id: DriveId) -> Option<&mut Source> {
        self.drives.iter_mut().find(|source| source.drive.id == id)
    }

    /// The step that the drives, or the copy under way, lead to.
    fn opening(&self, library: &Library) -> Step {
        if self.copying.is_some() {
            return Step::Copy;
        }
        match self.drives.as_slice() {
            [] => Step::NoDrive,
            [only] => self.reading(only.drive.id, library),
            [first, ..] => Step::SeveralDrives {
                focus: first.drive.id,
            },
        }
    }

    /// The step of a drive; everything new on it that the console runs is chosen at first.
    fn reading(&self, id: DriveId, library: &Library) -> Step {
        let included = match self.source(id).map(|source| &source.scan) {
            Some(Scan::Ended(found)) => found
                .items()
                .enumerate()
                .filter(|(_, item)| !item.already_on_console() && library.runs(item.system()))
                .map(|(row, _)| row)
                .collect(),
            _ => BTreeSet::new(),
        };
        Step::Drive {
            id,
            choice: Choice {
                included,
                focus: None,
            },
        }
    }

    /// What the screen shows; none while it is closed.
    pub fn step(&self) -> Option<ImportStep> {
        if self.help {
            return Some(ImportStep::Help);
        }
        Some(match self.step.as_ref()? {
            Step::NoDrive => ImportStep::NoDrive,
            Step::SeveralDrives { .. } => ImportStep::SeveralDrives,
            Step::Drive { id, .. } => match self.source(*id).map(|source| &source.scan) {
                Some(Scan::Running { .. }) | None => ImportStep::Reading,
                Some(Scan::Unreadable) => ImportStep::Unreadable,
                Some(Scan::Ended(found)) if found.contents.is_empty() => ImportStep::NothingFound,
                Some(Scan::Ended(_)) => ImportStep::Choose,
            },
            Step::Copy => ImportStep::Copy,
            Step::Ended(outcome) => match outcome.end {
                End::Done | End::PlaceRemoved => ImportStep::Done,
                End::DriveRemoved => ImportStep::DriveRemoved,
                End::StorageFull => ImportStep::StorageFull,
            },
        })
    }

    /// The connected drives, in the order they were connected.
    pub fn drives(&self) -> impl ExactSizeIterator<Item = &Drive> {
        self.drives.iter().map(|source| &source.drive)
    }

    /// The position of the focused drive, of several.
    pub fn focused_drive(&self) -> Option<usize> {
        let Some(Step::SeveralDrives { focus }) = &self.step else {
            return None;
        };
        self.drives().position(|drive| drive.id == *focus)
    }

    /// The drive the screen reads.
    fn read(&self) -> Option<&Source> {
        match &self.step {
            Some(Step::Drive { id, .. }) => self.source(*id),
            _ => None,
        }
    }

    pub fn drive(&self) -> Option<&Drive> {
        self.read().map(|source| &source.drive)
    }

    /// How many games not yet on the console the drives hold.
    pub fn new_games(&self) -> usize {
        self.drives.iter().map(Source::new_games).sum()
    }

    /// Whether the drives hold system software not yet on the console.
    pub fn has_new_software(&self) -> bool {
        self.drives.iter().any(Source::has_new_software)
    }

    /// Whether the drives hold something to import.
    pub fn offers_something(&self) -> bool {
        self.new_games() > 0 || self.has_new_software()
    }

    /// Whether what is new on the drives is known: no drive is being read, one at
    /// least could be, and no import takes a part of it.
    pub fn is_counted(&self) -> bool {
        let scans = || self.drives.iter().map(|source| &source.scan);
        self.copying.is_none()
            && scans().any(|scan| matches!(scan, Scan::Ended(_)))
            && !scans().any(|scan| matches!(scan, Scan::Running { .. }))
    }

    /// The files examined so far on the drive being read.
    pub fn files_checked(&self) -> u64 {
        match self.read().map(|source| &source.scan) {
            Some(Scan::Running { files, .. }) => *files,
            _ => 0,
        }
    }

    /// What the scan of the drive found.
    pub fn found(&self) -> Option<&Arc<Found>> {
        self.read()?.found()
    }

    fn choice(&self) -> Option<&Choice> {
        match &self.step {
            Some(Step::Drive { choice, .. }) => Some(choice),
            _ => None,
        }
    }

    pub fn is_included(&self, row: usize) -> bool {
        self.choice()
            .is_some_and(|choice| choice.included.contains(&row))
    }

    /// The focused row of the choice; none while the button has the focus.
    pub fn focused_row(&self) -> Option<usize> {
        self.choice()?.focus
    }

    /// How much is chosen.
    pub fn selection(&self) -> Selection {
        let (Some(choice), Some(found)) = (self.choice(), self.found()) else {
            return Selection::default();
        };
        let items = choice.included.iter().filter_map(|&row| found.item(row));
        items.fold(Selection::default(), Selection::add)
    }

    /// Whether the system software of `system` is chosen.
    pub fn includes_software(&self, system: SystemId) -> bool {
        let found = self.found().map(Arc::as_ref);
        found
            .into_iter()
            .flat_map(Found::items)
            .enumerate()
            .any(|(row, item)| {
                item.is_software() && item.system() == system && self.is_included(row)
            })
    }

    /// The drive that the import copies to went.
    pub(super) fn place_goes(&mut self) {
        if let Some(copying) = &mut self.copying {
            copying.place_gone = true;
        }
    }

    /// Whether an import copies to `place`.
    pub(super) fn copies_to(&self, place: GamesPlace) -> bool {
        self.copying().is_some_and(|copying| copying.place == place)
    }

    /// The import that copies, whether its screen is open or not.
    pub fn copying(&self) -> Option<&Copying> {
        self.copying.as_ref()
    }

    pub fn outcome(&self) -> Option<&Outcome> {
        match &self.step {
            Some(Step::Ended(outcome)) => Some(outcome),
            _ => None,
        }
    }

    pub(super) fn accepts(&self) -> Option<ImportAccept> {
        Some(match self.step()? {
            ImportStep::NoDrive | ImportStep::Unreadable | ImportStep::NothingFound => {
                ImportAccept::Help
            }
            ImportStep::Reading | ImportStep::Help => return None,
            ImportStep::SeveralDrives => match self.step {
                Some(Step::SeveralDrives { focus }) => ImportAccept::Drive(focus),
                _ => return None,
            },
            ImportStep::Choose => self
                .focused_row()
                .map_or(ImportAccept::Start, ImportAccept::Toggle),
            ImportStep::Copy if self.copying.as_ref().is_some_and(|copy| copy.stopping) => {
                return None;
            }
            ImportStep::Copy => ImportAccept::Stop,
            ImportStep::Done | ImportStep::DriveRemoved | ImportStep::StorageFull => {
                ImportAccept::Finish
            }
        })
    }

    /// Moves the focus, or the list; false at an edge.
    fn move_focus(&mut self, direction: Direction) -> bool {
        if self.help || !matches!(direction, Direction::Up | Direction::Down) {
            return false;
        }
        let ids: Vec<_> = self.drives().map(|drive| drive.id).collect();
        let rows = self.found().map_or(0, |found| found.items().count());
        let visible = self.visible_lines.max(1);
        match &mut self.step {
            Some(Step::SeveralDrives { focus }) => step_in(&ids, Some(*focus), direction)
                .inspect(|&drive| *focus = drive)
                .is_some(),
            Some(Step::Drive { choice, .. }) => {
                let next = match (choice.focus, direction) {
                    (Some(row), Direction::Up) => Some(row.checked_sub(1)),
                    (None, Direction::Up) => None,
                    (focus, _) => Some(focus.map_or(0, |row| row + 1))
                        .filter(|&row| row < rows)
                        .map(Some),
                };
                next.inspect(|&focus| choice.focus = focus).is_some()
            }
            Some(Step::Ended(outcome)) if outcome.end == End::Done => {
                let last = outcome.not_imported.len().saturating_sub(visible);
                let next = match direction {
                    Direction::Up => outcome.first_line.checked_sub(1),
                    _ => Some(outcome.first_line + 1).filter(|&line| line <= last),
                };
                next.inspect(|&line| outcome.first_line = line).is_some()
            }
            Some(Step::NoDrive | Step::Copy | Step::Ended(_)) | None => false,
        }
    }

    /// Whether the step on screen already shows what a drive brings.
    fn shows(&self, id: DriveId) -> bool {
        match &self.step {
            Some(Step::NoDrive | Step::SeveralDrives { .. }) => true,
            Some(Step::Drive { id: shown, .. }) => *shown == id,
            Some(Step::Copy | Step::Ended(_)) | None => false,
        }
    }

    pub(super) fn set_visible_lines(&mut self, lines: usize) {
        self.visible_lines = lines;
        if let Some(Step::Ended(outcome)) = &mut self.step {
            let last = outcome.not_imported.len().saturating_sub(lines.max(1));
            outcome.first_line = outcome.first_line.min(last);
        }
    }

    pub(super) fn close(&mut self) {
        self.step = None;
        self.help = false;
        self.opened_from = None;
    }
}

impl Shell {
    pub fn import(&self) -> &Import {
        &self.import
    }

    /// Whether the Import screen shows, under quick access or not.
    pub fn import_open(&self) -> bool {
        matches!(
            self.screen,
            Screen::Import { .. }
                | Screen::QuickAccess {
                    over: MenuOver::Import { .. },
                    ..
                }
        )
    }

    /// What is chosen that goes where the new games go, in bytes.
    pub fn selected_bytes(&self) -> u64 {
        let selection = self.import.selection();
        match self.new_games_place() {
            GamesPlace::Console => selection.bytes,
            GamesPlace::Drive(_) => selection.bytes - selection.software_bytes,
        }
    }

    /// Whether what is chosen fits where the games go; the import itself has the last
    /// word.
    pub fn selection_fits(&self) -> bool {
        let bytes = self.selected_bytes();
        self.free_for_games().is_none_or(|free| bytes <= free)
    }

    /// Why what is chosen cannot be imported.
    fn import_refusal(&self) -> Option<NoticeKind> {
        if self.import.selection().is_empty() {
            Some(NoticeKind::NothingSelected)
        } else if !self.selection_fits() {
            Some(NoticeKind::NotEnoughSpace)
        } else {
            None
        }
    }

    /// The seconds the copy still takes; none until its rate is steady.
    pub fn import_remaining(&self) -> Option<u64> {
        self.import.copying()?.remaining_seconds(self.now_ms)
    }

    pub(super) fn open_import(&mut self) -> Vec<Effect> {
        self.import.step = Some(self.import.opening(&self.library));
        self.screen = Screen::Import { dialog: None };
        vec![Effect::ReadFreeSpace]
    }

    /// The Import screen gives way to the one that opened it, the page "Add",
    /// the details of a game or home, under quick access if it is open.
    fn leave_import(&mut self) {
        let options = self
            .import
            .opened_from
            .take()
            .filter(|options| self.library.row(options.game).is_some());
        let (screen, under_menu) = if self.add.is_some() {
            (Screen::Add, MenuOver::Add)
        } else {
            let under_menu = MenuOver::Home {
                options,
                dialog: None,
            };
            (Screen::home(options), under_menu)
        };
        match &mut self.screen {
            Screen::QuickAccess { over, .. } => *over = under_menu,
            current => *current = screen,
        }
        self.import.close();
    }

    pub(super) fn act_import(&mut self, action: Act, repeat: bool) -> Vec<Effect> {
        match action {
            Act::Back => {
                if !std::mem::take(&mut self.import.help) {
                    self.leave_import();
                }
                Vec::new()
            }
            Act::Accept => match self.import.accepts() {
                Some(accept) => self.accept_import(accept),
                None => Vec::new(),
            },
            Act::Move(direction) => {
                if self.import.move_focus(direction) {
                    Vec::new()
                } else {
                    self.boundary(Some(direction), repeat)
                }
            }
        }
    }

    fn accept_import(&mut self, accept: ImportAccept) -> Vec<Effect> {
        match accept {
            ImportAccept::Help => self.import.help = true,
            ImportAccept::Drive(id) => {
                self.import.step = Some(self.import.reading(id, &self.library))
            }
            ImportAccept::Start => return self.start_import(),
            ImportAccept::Toggle(row) => {
                if let Some(Step::Drive { choice, .. }) = &mut self.import.step
                    && !choice.included.remove(&row)
                {
                    choice.included.insert(row);
                }
            }
            ImportAccept::Stop => {
                self.screen = Screen::Import {
                    dialog: Some(Dialog::new(Confirm::StopImport)),
                };
            }
            ImportAccept::Finish => self.leave_import(),
        }
        Vec::new()
    }

    fn start_import(&mut self) -> Vec<Effect> {
        let selection = self.import.selection();
        if let Some(kind) = self.import_refusal() {
            self.notify(kind, Subject::Import);
            return Vec::new();
        }
        let (Some(Step::Drive { id, choice }), Some(found)) =
            (&self.import.step, self.import.found())
        else {
            return Vec::new();
        };
        self.import.copying = Some(Copying {
            drive: *id,
            label: self.import.drive().and_then(|drive| drive.label.clone()),
            found: Arc::clone(found),
            rows: choice.included.iter().copied().collect(),
            software: selection.software,
            place: self.new_games_place(),
            index: 0,
            copied: 0,
            kept: 0,
            total: selection.bytes,
            started_ms: self.now_ms,
            stopping: false,
            place_gone: false,
            last_before_removal: None,
        });
        self.import.step = Some(Step::Copy);
        vec![Effect::StartImport]
    }

    /// The player confirmed that the copy stops; the importer reports its
    /// end.
    pub(super) fn stop_import(&mut self) -> Vec<Effect> {
        self.dismiss_dialog();
        match &mut self.import.copying {
            Some(copying) => {
                copying.stopping = true;
                vec![Effect::StopImport]
            }
            None => Vec::new(),
        }
    }

    /// The drives are now `drives`: new ones are scanned, and the screen
    /// follows those it reads.
    pub(super) fn drives_changed(&mut self, drives: Vec<Drive>) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut before = std::mem::take(&mut self.import.drives);
        let last_before = before.iter().map(|source| source.drive.id).max();
        let focus = self.import.step.as_ref().and_then(|step| match step {
            Step::SeveralDrives { focus } => {
                before.iter().position(|source| source.drive.id == *focus)
            }
            _ => None,
        });
        let mut unreadable = Vec::new();
        for drive in drives {
            let known = before
                .iter()
                .position(|source| source.drive.id == drive.id)
                .map(|index| before.remove(index));
            let source = match known {
                Some(known) if known.drive.mounts == drive.mounts => Source { drive, ..known },
                _ => {
                    let scan = if drive.mounts.is_empty() {
                        unreadable.push(drive.id);
                        Scan::Unreadable
                    } else {
                        let (scan, effect) = self.import.scan(&drive);
                        effects.extend(effect);
                        scan
                    };
                    Source {
                        announce: drive.plugged_in,
                        drive,
                        scan,
                    }
                }
            };
            self.import.drives.push(source);
        }
        for gone in before {
            let id = gone.drive.id;
            if let Some(copying) = &mut self.import.copying
                && copying.drive == id
            {
                copying.last_before_removal = last_before;
            }
            if let Some(Step::Ended(outcome)) = &mut self.import.step
                && outcome.drive == id
                && let Some(last) = last_before
            {
                outcome.last_drive = last;
            }
            effects.push(Effect::ForgetDrive(id));
            self.notices.remove(Subject::Drive(id));
        }
        self.follow_drives(focus.unwrap_or(0));
        for id in unreadable {
            self.scanned(id);
        }
        effects
    }

    /// The step reads a drive that went, or waited for one that came. The
    /// focused drive of several was at `focus`.
    fn follow_drives(&mut self, focus: usize) {
        let ids: Vec<_> = self.import.drives().map(|drive| drive.id).collect();
        let connected = |id| ids.contains(&id);
        match &mut self.import.step {
            Some(Step::Drive { id, .. }) if !connected(*id) => {
                let id = *id;
                self.leave_import();
                self.notify(NoticeKind::DriveRemoved, Subject::Drive(id));
            }
            Some(Step::NoDrive) if !ids.is_empty() => {
                self.import.help = false;
                self.import.step = Some(self.import.opening(&self.library));
            }
            Some(Step::SeveralDrives { focus: id }) => {
                if ids.len() < 2 {
                    self.import.step = Some(self.import.opening(&self.library));
                } else if !connected(*id) {
                    *id = ids[focus.min(ids.len() - 1)];
                }
            }
            Some(Step::Ended(outcome))
                if outcome.end == End::StorageFull && !connected(outcome.drive) =>
            {
                outcome.end = End::DriveRemoved;
            }
            _ => {}
        }
    }

    /// The result of the scan of a drive is known: the screen that waits for
    /// it shows it, or a notice announces it.
    fn scanned(&mut self, id: DriveId) {
        let waits = match &self.import.step {
            Some(Step::Drive { id: read, .. }) => *read == id,
            // The rest of the import, once the drive is plugged back in: a
            // drive connected since the removal.
            Some(Step::Ended(outcome)) => {
                outcome.end == End::DriveRemoved
                    && id > outcome.last_drive
                    && self.import.source(id).is_some_and(Source::holds_something)
            }
            _ => false,
        };
        if waits {
            self.import.step = Some(self.import.reading(id, &self.library));
        }
        self.announce_scan(id);
    }

    /// Whether the import that shows has games that go to a drive, or went to one.
    pub fn imports_to_drive(&self) -> bool {
        let (place, games) = match &self.import.step {
            Some(Step::Ended(outcome)) => (outcome.place, outcome.games),
            Some(Step::Copy) => self
                .import
                .copying
                .as_ref()
                .map_or((GamesPlace::Console, 0), |copying| {
                    (copying.place, copying.games())
                }),
            _ => (self.new_games_place(), self.import.selection().games),
        };
        place != GamesPlace::Console && games > 0
    }

    /// Tells what the scan of a drive that was plugged in found, unless the
    /// screen does. A drive with nothing to import may be one that holds an update.
    pub(super) fn announce_scan(&mut self, id: DriveId) {
        // The last step of the first boot shows a button for what there is to import.
        let offered = self.focused_games_button().is_some()
            && self
                .import
                .source(id)
                .is_some_and(|source| source.new_games() > 0 || source.has_new_software());
        let shown = self.import.shows(id) || offered;
        let holds_update = self.update.holds_one(id);
        let Some(source) = self.import.source_mut(id) else {
            return;
        };
        let kind = match &source.scan {
            Scan::Running { .. } => return,
            Scan::Unreadable => Some(NoticeKind::DriveUnreadable),
            Scan::Ended(found) if found.contents.is_empty() => match holds_update {
                None if !shown => return,
                Some(false) => Some(NoticeKind::NoGamesFound),
                _ => None,
            },
            Scan::Ended(_) => Some(match source.new_games() {
                0 if source.has_new_software() => NoticeKind::SoftwareToImport,
                new => NoticeKind::GamesToImport(new),
            }),
        };
        if std::mem::take(&mut source.announce)
            && !shown
            && let Some(kind) = kind
        {
            self.notify(kind, Subject::Drive(id));
        }
    }

    pub(super) fn import_reported(&mut self, report: Report) -> Vec<Effect> {
        match report {
            Report::Checked { drive, scan, files } => {
                if let Some(source) = self.import.running(drive, scan) {
                    source.scan = Scan::Running { id: scan, files };
                }
            }
            Report::Scanned { drive, scan, found } => {
                if let Some(source) = self.import.running(drive, scan) {
                    source.scan = found.map_or(Scan::Unreadable, Scan::Ended);
                    self.scanned(drive);
                }
            }
            Report::FreeSpace(free) => self.drives.set_free(free),
            Report::Copying { index } => {
                if let Some(copying) = &mut self.import.copying {
                    copying.index = index;
                }
            }
            Report::Progress {
                copied,
                kept,
                total,
            } => {
                if let Some(copying) = &mut self.import.copying {
                    copying.copied = copied;
                    copying.kept = kept;
                    copying.total = total;
                }
            }
            Report::SystemSoftware(software) => self.library.set_system_software(software),
            // Its removal has yet to come: it goes again.
            Report::Imported(game) if self.import.removing.contains(&game.id) => {}
            Report::Imported(mut game) => {
                let id = game.id;
                if let GamesPlace::Drive(drive) = game.place
                    && !self.drive_connected(drive)
                {
                    game.files = None;
                }
                let mut effects = self.add_game(game);
                effects.extend(self.storage_game_added(id));
                return effects;
            }
            Report::Removed { id, kept } => return self.game_removed(id, kept),
            Report::Finished(report) => return self.import_ended(report),
        }
        Vec::new()
    }

    /// The end shows in place of the copy, and leads to the games imported, or
    /// in a notice when its screen is closed. The drives are read again: what
    /// they hold may be on the console now.
    fn import_ended(&mut self, report: ImportReport) -> Vec<Effect> {
        let Some(copying) = self.import.copying.take() else {
            return Vec::new();
        };
        self.close_transfers();
        let refused = copying.found.contents.refused.len();
        let last_drive = self.import.drives().map(|drive| drive.id).max();
        let imported = report.imported.clone();
        let mut outcome = Outcome::new(&copying, report, last_drive.unwrap_or(copying.drive));
        if outcome.end == End::StorageFull && self.import.source(outcome.drive).is_none() {
            outcome.end = End::DriveRemoved;
        }
        if outcome.end == End::DriveRemoved && self.import.source(copying.drive).is_none() {
            self.forget_update_drive(copying.drive);
        }
        if self.import_open() {
            self.dismiss_import_dialog();
            self.import.step = Some(Step::Ended(outcome));
            self.focus_imported(&imported);
        } else {
            let kind = match outcome.end {
                _ if outcome.imported_software() && outcome.games == 0 => {
                    NoticeKind::SoftwareImported
                }
                _ if outcome.games == 0 => NoticeKind::SoftwareNotImported,
                End::DriveRemoved => NoticeKind::RemovedDuringImport {
                    imported: outcome.imported,
                    games: outcome.games,
                },
                End::StorageFull | End::PlaceRemoved => NoticeKind::ImportFinished {
                    imported: outcome.imported,
                    not_imported: refused
                        + outcome
                            .games
                            .saturating_sub(outcome.imported + outcome.already_on_console),
                },
                End::Done => NoticeKind::ImportFinished {
                    imported: outcome.imported,
                    not_imported: outcome.not_imported.len(),
                },
            };
            self.notify(kind, Subject::Import);
        }
        let mut effects = self.measure_storage();
        effects.extend(self.scan_drives_again());
        effects
    }

    /// A game starts to leave the console: what the drives hold is known again
    /// once it is gone.
    pub(super) fn import_removes(&mut self, id: GameId) {
        self.import.removing.insert(id);
        if self.import.copying.is_none() {
            self.scan_drives_again();
        }
    }

    /// The removal of a game ended; one that could not go shows again.
    fn game_removed(&mut self, id: GameId, kept: Option<hearth_library::Game>) -> Vec<Effect> {
        self.import.removing.remove(&id);
        if let Some(game) = kept {
            self.add_game(game);
            if let Some(game) = self.library.position(&id) {
                self.notify(NoticeKind::NotRemoved, Subject::Game(game));
            }
        }
        let mut effects = self.measure_storage();
        // The end of an import has the drives read again.
        if self.import.copying.is_none() {
            effects.extend(self.scan_drives_again());
        }
        effects
    }

    /// The drives are read again: they may hold the system software that left the console.
    /// The end of an import does it too.
    pub(super) fn import_software_removed(&mut self) -> Vec<Effect> {
        if self.import.copying.is_none() {
            self.scan_drives_again()
        } else {
            Vec::new()
        }
    }

    fn scan_drives_again(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        let mut drives = std::mem::take(&mut self.import.drives);
        for source in &mut drives {
            if !source.drive.mounts.is_empty() {
                let (scan, effect) = self.import.scan(&source.drive);
                source.scan = scan;
                effects.extend(effect);
            }
        }
        self.import.drives = drives;
        effects
    }

    /// Home will show with the focus on the first of the games `imported`.
    fn focus_imported(&mut self, imported: &[GameId]) {
        let first = self.recent().games().iter().position(|&game| {
            self.library
                .get(game)
                .is_some_and(|game| imported.contains(&game.id))
        });
        if let Some(slot) = first {
            self.home.show_recent(slot);
        }
    }

    /// Closes the dialog of the Import screen, under quick access or not.
    fn dismiss_import_dialog(&mut self) {
        if let Screen::Import { dialog }
        | Screen::QuickAccess {
            over: MenuOver::Import { dialog },
            ..
        } = &mut self.screen
        {
            *dialog = None;
        }
    }

    pub(super) fn import_accepts(&self) -> Accepts {
        self.import
            .accepts()
            .filter(|&accept| accept != ImportAccept::Start || self.import_refusal().is_none())
            .map_or(Accepts::Nothing, Accepts::Import)
    }
}
