//! Reads the USB drives for games, copies the chosen ones into the library
//! and deletes those that the player removes, off the UI thread, and reports
//! as it goes.
//!
//! Each connected drive is scanned on a thread of its own, once it is
//! mounted, and again when the state asks. One import runs at a time; its
//! thread has an idle I/O priority, so that a game played meanwhile is not
//! slowed. A drive that goes interrupts what reads it.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use hearth_games::{GameId, SystemId};
use hearth_library::{
    Candidate, DriveContents, Game, ImportEnd, ImportEvent, ImportReport, InstalledSoftware,
    Interrupt, Interruption, Library, Place, SystemSoftware,
};
use tracing::{error, info, warn};

use crate::drives::DriveId;
use crate::io_priority;
use crate::state::{Input, ScanId};

/// Between two reports of how far a scan or an import is.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// What a scan found on a drive.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub scan: ScanId,
    pub contents: DriveContents,
}

/// A row of the list of what a drive holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Item<'a> {
    Software(&'a SystemSoftware),
    Game(&'a Candidate),
}

impl Item<'_> {
    pub fn system(self) -> SystemId {
        match self {
            Self::Software(software) => software.system(),
            Self::Game(game) => game.system(),
        }
    }

    pub fn size(self) -> u64 {
        match self {
            Self::Software(software) => software.size(),
            Self::Game(game) => game.size(),
        }
    }

    pub fn already_on_console(self) -> bool {
        match self {
            Self::Software(software) => software.already_on_console(),
            Self::Game(game) => game.already_on_console(),
        }
    }

    pub fn is_software(self) -> bool {
        matches!(self, Self::Software(_))
    }
}

impl Found {
    /// The rows of its list: the system software, which is copied first, then the games.
    pub fn items(&self) -> impl Iterator<Item = Item<'_>> {
        let software = self.contents.system_software.iter().map(Item::Software);
        software.chain(self.contents.games.iter().map(Item::Game))
    }

    pub fn item(&self, row: usize) -> Option<Item<'_>> {
        let software = &self.contents.system_software;
        match row.checked_sub(software.len()) {
            Some(game) => self.contents.games.get(game).map(Item::Game),
            None => software.get(row).map(Item::Software),
        }
    }

    pub fn game(&self, row: usize) -> Option<&Candidate> {
        match self.item(row)? {
            Item::Game(game) => Some(game),
            Item::Software(_) => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Command {
    /// Scans the drive, whose file systems are at `mounts`.
    Scan {
        drive: DriveId,
        scan: ScanId,
        mounts: Vec<PathBuf>,
    },
    /// The drive is gone.
    Forget(DriveId),
    /// Imports the `rows` of `found`, in order.
    Import {
        drive: DriveId,
        found: Arc<Found>,
        rows: Vec<usize>,
        /// Where its games go.
        place: Place,
    },
    /// The drive that the import copies to went.
    PlaceGone,
    /// Stops the import.
    Stop,
    /// Removes a game that has no unit from the console.
    Remove(GameId),
    ReadFreeSpace,
}

/// What the importer reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// The scan of the drive has examined `files` files so far.
    Checked {
        drive: DriveId,
        scan: ScanId,
        files: u64,
    },
    /// The scan of the drive ended; none when it cannot be read.
    Scanned {
        drive: DriveId,
        scan: ScanId,
        found: Option<Arc<Found>>,
    },
    /// Bytes free in each place for games that is connected.
    FreeSpace(Vec<(Place, u64)>),
    /// The import copies its `index`th row (from 0).
    Copying {
        index: usize,
    },
    /// `copied` of the import's `total` bytes are copied, `kept` of which by
    /// an earlier import that was cut short.
    Progress {
        copied: u64,
        kept: u64,
        total: u64,
    },
    /// The system software on the console, once the import copied some.
    SystemSoftware(Vec<InstalledSoftware>),
    /// A game is in the library.
    Imported(Game),
    Finished(ImportReport),
    /// The removal of a game ended. It comes in order with `Imported`: either
    /// says what the library holds from then on.
    Removed {
        id: GameId,
        /// The game, when it could not be removed.
        kept: Option<Game>,
    },
}

/// The games the last scan of each connected drive found, for the thread
/// that loads their covers: the state, which says what shows, names them by
/// scan and position.
#[derive(Debug, Clone, Default)]
pub struct Finds(Arc<Mutex<BTreeMap<DriveId, Arc<Found>>>>);

impl Finds {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<DriveId, Arc<Found>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The image file of the cover of the game at `row` in the scan
    /// `scan`; none without one, or once another scan replaced that one.
    /// Reads the drive.
    pub fn cover(&self, scan: ScanId, row: usize) -> Option<Vec<u8>> {
        let found = self
            .lock()
            .values()
            .find(|found| found.scan == scan)
            .cloned()?;
        found.game(row)?.read_cover()
    }
}

/// Reports at most once per [`PROGRESS_INTERVAL`].
#[derive(Default)]
struct Throttle(Option<Instant>);

impl Throttle {
    fn ready(&mut self) -> bool {
        let ready = self
            .0
            .is_none_or(|last| last.elapsed() >= PROGRESS_INTERVAL);
        if ready {
            self.0 = Some(Instant::now());
        }
        ready
    }
}

pub struct Importer<R, A> {
    library: Arc<Library>,
    /// The systems whose games the console runs.
    systems: Arc<[SystemId]>,
    finds: Finds,
    /// What ends the last scan of each connected drive.
    scans: BTreeMap<DriveId, Arc<Interrupt>>,
    import: Option<(DriveId, Arc<Interrupt>)>,
    report: R,
    /// Keeps the console awake until what it returns is dropped.
    stay_awake: A,
}

impl<R, A, H> Importer<R, A>
where
    R: Fn(Input) + Clone + Send + 'static,
    A: Fn() -> H + Clone + Send + 'static,
{
    pub fn new(
        library: Arc<Library>,
        systems: Vec<SystemId>,
        finds: Finds,
        report: R,
        stay_awake: A,
    ) -> Self {
        Self {
            library,
            systems: systems.into(),
            finds,
            scans: BTreeMap::new(),
            import: None,
            report,
            stay_awake,
        }
    }

    /// Deletes what a crash left of an import, and serves commands until the
    /// channel closes.
    pub async fn serve(mut self, commands: async_channel::Receiver<Command>) {
        self.clear_leftovers();
        while let Ok(command) = commands.recv().await {
            self.execute(command);
        }
    }

    fn clear_leftovers(&self) {
        let (library, report) = (Arc::clone(&self.library), self.report.clone());
        blocking::unblock(move || {
            if let Err(error) = library.clear_leftovers() {
                error!(%error, "cannot delete what a crash left in the library");
            }
            report_free_space(&library, &report);
        })
        .detach();
    }

    fn execute(&mut self, command: Command) {
        match command {
            Command::Scan {
                drive,
                scan,
                mounts,
            } => self.scan(drive, scan, mounts),
            Command::Forget(drive) => {
                if let Some(scan) = self.scans.remove(&drive) {
                    scan.drive_removed();
                }
                if let Some((_, import)) = self.import.as_ref().filter(|(from, _)| *from == drive) {
                    import.drive_removed();
                }
                self.finds.lock().remove(&drive);
            }
            Command::Import {
                drive,
                found,
                rows,
                place,
            } => self.import(drive, found, rows, place),
            Command::PlaceGone => {
                if let Some((_, import)) = &self.import {
                    import.drive_removed();
                }
            }
            Command::Stop => {
                if let Some((_, import)) = &self.import {
                    import.stop();
                }
            }
            Command::Remove(id) => {
                let (library, report) = (Arc::clone(&self.library), self.report.clone());
                blocking::unblock(move || {
                    let removed = library.remove(&id, |removed| {
                        let kept = match removed {
                            Ok(_) => None,
                            Err(_) => library.game(&id).unwrap_or_else(|error| {
                                error!(game = %id, %error, "cannot read the game");
                                None
                            }),
                        };
                        report(Input::Import(Report::Removed { id, kept }));
                    });
                    match removed {
                        Ok(_) => info!(game = %id, "game removed"),
                        Err(error) => error!(game = %id, %error, "cannot remove the game"),
                    }
                    report_free_space(&library, &report);
                })
                .detach();
            }
            Command::ReadFreeSpace => {
                let (library, report) = (Arc::clone(&self.library), self.report.clone());
                blocking::unblock(move || report_free_space(&library, &report)).detach();
            }
        }
    }

    /// Scans `drive` in place of any scan of it under way.
    fn scan(&mut self, drive: DriveId, scan: ScanId, mounts: Vec<PathBuf>) {
        let interrupt = Arc::new(Interrupt::new());
        if let Some(before) = self.scans.insert(drive, Arc::clone(&interrupt)) {
            before.stop();
        }
        let library = Arc::clone(&self.library);
        let systems = Arc::clone(&self.systems);
        let finds = self.finds.clone();
        let report = self.report.clone();
        let failed = report.clone();
        let spawned = thread::Builder::new()
            .name("drive scan".into())
            .spawn(move || {
                let mut throttle = Throttle::default();
                let scanned = library.scan(&mounts, &systems, &interrupt, |files| {
                    if throttle.ready() {
                        report(Input::Import(Report::Checked { drive, scan, files }));
                    }
                });
                let found = match scanned {
                    Ok(Some(contents)) => {
                        info!(games = contents.new_games().count(), "USB drive read");
                        Some(Arc::new(Found { scan, contents }))
                    }
                    Ok(None) => return,
                    Err(error) => {
                        warn!(%error, "a USB drive cannot be read");
                        None
                    }
                };
                report_free_space(&library, &report);
                {
                    let mut finds = finds.lock();
                    // The drive went, or another scan of it began, while the
                    // lock was awaited.
                    if interrupt.get().is_some() {
                        return;
                    }
                    if let Some(found) = &found {
                        finds.insert(drive, Arc::clone(found));
                    }
                }
                report(Input::Import(Report::Scanned { drive, scan, found }));
            });
        if let Err(error) = spawned {
            error!(%error, "cannot start to scan a USB drive");
            failed(Input::Import(Report::Scanned {
                drive,
                scan,
                found: None,
            }));
        }
    }

    fn import(&mut self, drive: DriveId, found: Arc<Found>, rows: Vec<usize>, place: Place) {
        let interrupt = Arc::new(Interrupt::new());
        // The drive may have gone since the state asked.
        if !self.scans.contains_key(&drive) {
            interrupt.drive_removed();
        }
        self.import = Some((drive, Arc::clone(&interrupt)));
        let library = Arc::clone(&self.library);
        let report = self.report.clone();
        let stay_awake = self.stay_awake.clone();
        let failed = report.clone();
        let spawned = thread::Builder::new().name("import".into()).spawn(move || {
            if let Err(error) = io_priority::set_idle() {
                warn!(%error, "the import runs at the normal I/O priority");
            }
            let awake = stay_awake();
            let rows = rows.into_iter().filter_map(|row| found.item(row));
            let finished = copy(&library, rows, place, &interrupt, &|event| {
                report(Input::Import(event));
            });
            drop(awake);
            report(Input::Import(Report::Finished(finished)));
        });
        if let Err(error) = spawned {
            error!(%error, "cannot start to import games");
            failed(Input::Import(Report::Finished(ImportReport::of(
                ImportEnd::Interrupted(Interruption::Stopped),
            ))));
        }
    }
}

/// Imports `rows`: the system software first, for its games to start once they are there.
fn copy<'a>(
    library: &Library,
    rows: impl Iterator<Item = Item<'a>>,
    place: Place,
    interrupt: &Interrupt,
    report: &impl Fn(Report),
) -> ImportReport {
    let (mut software, mut games) = (Vec::new(), Vec::new());
    for row in rows {
        match row {
            Item::Software(found) => software.push(found),
            Item::Game(game) => games.push(game.clone()),
        }
    }
    let mut throttle = Throttle::default();
    let mut progress = |copied, kept, total| {
        if copied == total || throttle.ready() {
            report(Report::Progress {
                copied,
                kept,
                total,
            });
        }
    };
    let ahead = software.iter().map(|software| software.size()).sum::<u64>();
    let total = games
        .iter()
        .map(Candidate::size)
        .fold(ahead, u64::saturating_add);
    let mut finished = ImportReport::of(ImportEnd::Completed);
    let mut before = 0;
    for (index, software) in software.iter().enumerate() {
        report(Report::Copying { index });
        let copied = library.import_system_software(software, interrupt, |bytes| {
            progress(before + bytes, 0, total);
        });
        before += software.size();
        let there = library.system_software();
        match there {
            Ok(there) => report(Report::SystemSoftware(there)),
            Err(error) => error!(%error, "cannot read the system software"),
        }
        finished = finished.then(copied);
        if finished.end != ImportEnd::Completed {
            return finished;
        }
    }
    if games.is_empty() {
        return finished;
    }
    finished.then(
        library.import(&games, place, interrupt, |event| match event {
            ImportEvent::Copying { index, .. } => report(Report::Copying {
                index: software.len() + index,
            }),
            ImportEvent::Progress { copied, kept, .. } => progress(ahead + copied, kept, total),
            ImportEvent::Imported(game) => report(Report::Imported(game.clone())),
        }),
    )
}

fn report_free_space(library: &Library, report: &impl Fn(Input)) {
    let drives = library.drives().unwrap_or_else(|error| {
        error!(%error, "cannot list the drives for games");
        Vec::new()
    });
    let places = drives.into_iter().map(|drive| Place::Drive(drive.id));
    let free = std::iter::once(Place::Console)
        .chain(places)
        .filter_map(|place| match library.free_space(place) {
            Ok(free) => Some((place, free?)),
            Err(error) => {
                error!(?place, %error, "cannot read the free space for games");
                None
            }
        })
        .collect();
    report(Input::Import(Report::FreeSpace(free)));
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use hearth_test_playstation2::system_software;

    use super::*;
    use crate::library::tests::SOFTWARE;

    const SYSTEMS: [SystemId; 2] = [SystemId::Gba, SystemId::Ps2];

    type Error = Box<dyn std::error::Error>;

    /// A game on a drive.
    pub(crate) struct Finding {
        title: &'static str,
        on_console: bool,
    }

    impl Finding {
        pub(crate) fn new(title: &'static str) -> Self {
            Self {
                title,
                on_console: false,
            }
        }

        pub(crate) fn on_console(title: &'static str) -> Self {
            Self {
                title,
                on_console: true,
            }
        }
    }

    /// What the scan of a drive that holds `games` finds.
    pub(crate) fn found(games: &[Finding]) -> Result<Arc<Found>, Error> {
        found_with(games, false)
    }

    /// As [`found`], with the system software of a PlayStation 2 on the drive too.
    pub(crate) fn found_with_software(games: &[Finding]) -> Result<Arc<Found>, Error> {
        found_with(games, true)
    }

    fn found_with(games: &[Finding], software: bool) -> Result<Arc<Found>, Error> {
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(hearth_library::DISC_READER),
        )?;
        let drive = [dir.path().join("drive")];
        fs::create_dir(&drive[0])?;
        if software {
            fs::write(drive[0].join("software"), system_software())?;
        }
        let scan = || {
            let interrupt = Interrupt::new();
            let scanned = library.scan(&drive, &SYSTEMS, &interrupt, |_| {})?;
            Ok::<_, Error>(scanned.ok_or("the scan was interrupted")?)
        };
        for on_console in [true, false] {
            for game in games.iter().filter(|game| game.on_console == on_console) {
                let path = drive[0].join(format!("{}.gba", game.title));
                fs::write(path, game.title)?;
            }
            if on_console {
                library.import(&scan()?.games, Place::Console, &Interrupt::new(), |_| {});
            }
        }
        Ok(Arc::new(Found {
            scan: ScanId(1),
            contents: scan()?,
        }))
    }

    /// Keeps the console awake while it lives.
    struct Awake(Arc<AtomicBool>);

    impl Awake {
        fn new(awake: &Arc<AtomicBool>) -> Self {
            awake.store(true, Ordering::SeqCst);
            Self(Arc::clone(awake))
        }
    }

    impl Drop for Awake {
        fn drop(&mut self) {
            self.0.store(false, Ordering::SeqCst);
        }
    }

    /// The reports of `commands`, each run once the last ended; the console is
    /// kept awake while games are copied, and only then.
    fn run(
        library: &Arc<Library>,
        finds: &Finds,
        commands: impl IntoIterator<Item = Box<dyn FnOnce(&[Report]) -> Command>>,
    ) -> Result<Vec<Report>, Error> {
        let (sender, reports) = mpsc::channel();
        let awake = Arc::new(AtomicBool::new(false));
        let stay_awake = {
            let awake = Arc::clone(&awake);
            move || Awake::new(&awake)
        };
        let report = move |input| {
            if let Input::Import(report) = input {
                let copies = matches!(
                    report,
                    Report::Copying { .. }
                        | Report::Progress { .. }
                        | Report::SystemSoftware(_)
                        | Report::Imported(_)
                );
                assert_eq!(awake.load(Ordering::SeqCst), copies, "{report:?}");
                // The test may have ended.
                let _ = sender.send(report);
            }
        };
        let mut importer = Importer::new(
            Arc::clone(library),
            SYSTEMS.to_vec(),
            finds.clone(),
            report,
            stay_awake,
        );
        let mut all = Vec::new();
        for command in commands {
            importer.execute(command(&all));
            loop {
                let report = reports.recv_timeout(Duration::from_secs(10))?;
                let ended = matches!(
                    report,
                    Report::Scanned { .. } | Report::Finished(_) | Report::Removed { .. }
                );
                if !matches!(report, Report::Checked { .. } | Report::Progress { .. }) {
                    all.push(report);
                }
                if ended {
                    break;
                }
            }
        }
        Ok(all)
    }

    #[test]
    fn a_drive_is_scanned_then_what_is_chosen_imported() -> Result<(), Error> {
        const DRIVE: DriveId = DriveId(1);
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(hearth_library::DISC_READER),
        )?;
        let library = Arc::new(library);
        let drive = dir.path().join("drive");
        fs::create_dir(&drive)?;
        fs::write(drive.join("First.gba"), "first")?;
        fs::write(drive.join("Second.gba"), "second")?;
        fs::write(drive.join("software"), system_software())?;
        let finds = Finds::default();
        let mounts = vec![drive];
        let reports = run(
            &library,
            &finds,
            [
                Box::new(move |_: &[Report]| Command::Scan {
                    drive: DRIVE,
                    scan: ScanId(1),
                    mounts,
                }) as Box<dyn FnOnce(&[Report]) -> Command>,
                Box::new(|reports| Command::Import {
                    drive: DRIVE,
                    found: match reports.last() {
                        Some(Report::Scanned {
                            found: Some(found), ..
                        }) => Arc::clone(found),
                        _ => Arc::new(Found {
                            scan: ScanId(0),
                            contents: DriveContents::default(),
                        }),
                    },
                    rows: vec![0, 2],
                    place: Place::Console,
                }),
            ],
        )?;
        let [
            Report::FreeSpace(_),
            Report::Scanned {
                found: Some(found), ..
            },
            Report::Copying { index: 0 },
            Report::SystemSoftware(software),
            Report::Copying { index: 1 },
            Report::Imported(game),
            Report::Finished(finished),
        ] = reports.as_slice()
        else {
            return Err(format!("{reports:?}").into());
        };
        assert_eq!(found.contents.games.len(), 2);
        assert_eq!(game.title, "Second");
        assert_eq!(finished.imported, [game.id]);
        assert_eq!(finished.system_software, 1);
        assert_eq!(software[..], [SOFTWARE]);
        assert_eq!(finds.cover(ScanId(1), 0), None, "it is no game");
        assert!(finds.lock().contains_key(&DRIVE));
        Ok(())
    }

    #[test]
    fn a_game_removed_leaves_the_library() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(hearth_library::DISC_READER),
        )?;
        let drive = [dir.path().join("drive")];
        fs::create_dir(&drive[0])?;
        fs::write(drive[0].join("Game.gba"), "game")?;
        let scanned = library.scan(&drive, &[SystemId::Gba], &Interrupt::new(), |_| {})?;
        let games = scanned.ok_or("the scan was interrupted")?.games;
        let imported = library
            .import(&games, Place::Console, &Interrupt::new(), |_| {})
            .imported;
        let [game] = imported[..] else {
            return Err(format!("{imported:?}").into());
        };
        let library = Arc::new(library);
        let remove = Box::new(move |_: &[Report]| Command::Remove(game))
            as Box<dyn FnOnce(&[Report]) -> Command>;
        let reports = run(&library, &Finds::default(), [remove])?;
        assert!(matches!(
            reports[..],
            [Report::Removed { id, kept: None }] if id == game
        ));
        assert!(library.games()?.is_empty());
        Ok(())
    }

    #[test]
    fn an_import_from_a_drive_that_went_ends_at_once() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(hearth_library::DISC_READER),
        )?;
        let found = found(&[Finding::new("Game")])?;
        let import = Box::new(move |_: &[Report]| Command::Import {
            drive: DriveId(1),
            found,
            rows: vec![0],
            place: Place::Console,
        }) as Box<dyn FnOnce(&[Report]) -> Command>;
        let reports = run(&Arc::new(library), &Finds::default(), [import])?;
        let Some(Report::Finished(finished)) = reports.last() else {
            return Err(format!("{reports:?}").into());
        };
        assert_eq!(
            finished.end,
            ImportEnd::Interrupted(Interruption::DriveRemoved)
        );
        Ok(())
    }

    #[test]
    fn the_progress_of_an_import_counts_the_software_and_the_games() -> Result<(), Error> {
        let dir = tempfile::tempdir()?;
        let library = Library::open(
            dir.path(),
            &dir.path().join("catalog"),
            Path::new(hearth_library::DISC_READER),
        )?;
        let drive = dir.path().join("drive");
        fs::create_dir(&drive)?;
        fs::write(drive.join("Game.gba"), "game")?;
        fs::write(drive.join("software"), system_software())?;
        let scanned = library.scan(&[drive], &SYSTEMS, &Interrupt::new(), |_| {})?;
        let found = Found {
            scan: ScanId(1),
            contents: scanned.ok_or("the scan was interrupted")?,
        };
        let size: u64 = found.items().map(Item::size).sum();
        let last = Mutex::new(None);
        let report = |report| {
            if let Report::Progress { copied, total, .. } = report {
                assert!(copied <= total);
                *last.lock().unwrap_or_else(PoisonError::into_inner) = Some((copied, total));
            }
        };
        let finished = copy(
            &library,
            found.items(),
            Place::Console,
            &Interrupt::new(),
            &report,
        );
        assert_eq!((finished.system_software, finished.imported.len()), (1, 1));
        let last = last.into_inner().unwrap_or_else(PoisonError::into_inner);
        assert_eq!(last, Some((size, size)));
        Ok(())
    }
}
