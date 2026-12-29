//! Installers of Windows games: which files on a drive are one, running them, and the game
//! they leave ([ADR 0054](../../../docs/adr/0054-installers-of-windows-games.md)).

use std::cell::Cell;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::SystemTime;

use bathynomos_games::{GameId, InstallerKind};
use tracing::{debug, info, warn};

use crate::additions::ChangeableGame;
use crate::catalog::Catalog;
use crate::cover::Cover;
use crate::files::{self, At, Found, GameFile};
use crate::format;
use crate::import::{self, Copied, CopyFailure, Failure, ImportEnd, Setup, Staged, Staging};
use crate::interrupt::{Interrupt, REMOVAL_REPORTED_WITHIN};
use crate::library::{Error, Game, Library, SETUP_DIR, lock};
use crate::package::{self, PackageError};
use crate::pe::{self, Product};
use crate::places::{Place, Root};
use crate::programs::NotInstalled;
use crate::scan::{Candidate, Reason, Source, total_of};
use crate::store_notes::{self, StoreNote};
use crate::title;
use crate::titles::Holds;
use crate::transfers::{Hold, Need, TransferFailure};
use crate::updates::{Destination, Steps};
use crate::windows::{self, Program};

/// Extension of the packages of Windows Installer.
pub(crate) const PACKAGE: &str = "msi";

/// Extension of the archives that hold the files of such a package.
pub(crate) const PACKAGE_ARCHIVE: &str = "cab";

/// Extension of the parts in which Inno Setup divides the files of a large game.
pub(crate) const PART: &str = "bin";

/// The first bytes of a compound file, which such a package is.
const COMPOUND_FILE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

/// Where Windows is, in what an installer leaves: no game is there.
const SYSTEM_DIR: &str = "drive_c/windows";

/// Where Proton notes the shortcuts that an installer makes, one in each file of this
/// extension.
const SHORTCUTS_DIR: &str = "drive_c/proton_shortcuts";
const SHORTCUT: &str = "desktop";

/// Extension of the shortcuts themselves, which Windows starts as it does programs.
const LINK: &str = "lnk";

/// The folder of a desktop, lowercase: that of the player, or that of all of them.
const DESKTOP: &str = "desktop";

/// Most of a shortcut that is read. Those of Proton take less than a kilobyte.
const SHORTCUT_LIMIT: u64 = 1 << 16;

/// The staging directories of the installers that the player answers, each with its number:
/// the library may still keep the game of one as the next runs.
const ANSWERED_STAGING: &str = "answered";

/// Runs the installers of Windows games.
pub trait InstallerRunner: Send + Sync {
    /// Runs an installer to its end, unattended, and calls `progress` with how far it is, in
    /// thousandths. Ends it soon after `is_stopped` becomes true.
    fn run(
        &self,
        run: InstallerRun<'_>,
        progress: &mut dyn FnMut(u32),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), InstallerFailed>;
}

/// An installer to run.
#[derive(Clone, Copy, Debug)]
pub struct InstallerRun<'a> {
    pub kind: InstallerKind,
    /// The installer, one of `files`.
    pub installer: &'a Path,
    /// The files it needs, all in one directory.
    pub files: &'a [PathBuf],
    /// Receives `setup/`, with everything the installer writes.
    pub staging_dir: &'a Path,
    /// The `setup/` of the game that it adds to, if it does: the one it writes is then a layer
    /// over it.
    pub content_dir: Option<&'a Path>,
}

/// Why the installer did not install. What it left is worth nothing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallerFailed {
    /// It waits for an answer.
    Asks,
    /// It ended with a failure.
    Failed,
    /// It was ended, or could not run.
    Ended,
}

/// The tool that made the installer at `path`; `None` for any other file.
pub(crate) fn kind_of(path: &Path) -> io::Result<Option<InstallerKind>> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match format::extension_of(&name).as_deref() {
        Some(PACKAGE) => {
            let mut start = Vec::new();
            File::open(path)?
                .take(COMPOUND_FILE.len() as u64)
                .read_to_end(&mut start)?;
            Ok((start == COMPOUND_FILE).then_some(InstallerKind::Msi))
        }
        Some(windows::PROGRAM_EXTENSION) => {
            let manifest = pe::manifest(&mut File::open(path)?)?;
            Ok(manifest.and_then(|manifest| {
                [
                    ("Nullsoft.NSIS.exehead", InstallerKind::Nsis),
                    ("JR.Inno.Setup", InstallerKind::InnoSetup),
                ]
                .into_iter()
                .find_map(|(name, kind)| manifest.contains(name).then_some(kind))
            }))
        }
        _ => Ok(None),
    }
}

/// Whether a file of this name may be the installer of a game.
pub(crate) fn may_be_installer(name: &str) -> bool {
    matches!(
        format::extension_of(name).as_deref(),
        Some(PACKAGE | windows::PROGRAM_EXTENSION)
    ) && !windows::is_no_installer(format::stem(name))
}

/// The game that the file at `path` installs, if it is an installer.
pub(crate) fn examine(
    path: PathBuf,
    cover: Option<Cover>,
) -> Result<Option<Candidate>, PackageError> {
    let Some(kind) = kind_of(&path).map_err(package::from_io)? else {
        return Ok(None);
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let stem = format::stem(&name);
    let mut files = Vec::new();
    for entry in fs::read_dir(path.parent().unwrap_or(&path)).map_err(package::from_io)? {
        let entry = entry.map_err(package::from_io)?;
        let beside = entry.file_name().to_string_lossy().into_owned();
        if (beside == name || is_part(&beside, stem, kind))
            && entry.file_type().map_err(package::from_io)?.is_file()
        {
            let metadata = entry.metadata().map_err(package::from_io)?;
            files.push(GameFile {
                path: beside,
                found: Found::on_drive(entry.path(), &metadata),
                data: true,
            });
        }
    }
    files.sort_by(|a, b| (a.path != name, &a.path).cmp(&(b.path != name, &b.path)));
    let files = files::distinct(files)?;
    let product = match kind {
        InstallerKind::Msi => Product::default(),
        InstallerKind::InnoSetup | InstallerKind::Nsis => File::open(&path)
            .and_then(|mut file| pe::product(&mut file))
            .map_err(package::from_io)?,
    };
    Ok(Some(Candidate {
        title: title::of_installer(stem),
        size: total_of(&files),
        already_on_console: false,
        format: windows::FORMAT,
        files,
        cover,
        destination: Destination::default(),
        holds: Holds::default(),
        source: Source::Installer {
            path,
            kind,
            product,
        },
    }))
}

/// Whether the file `name` holds data of the installer `stem`, beside it.
fn is_part(name: &str, stem: &str, kind: InstallerKind) -> bool {
    let extension = format::extension_of(name);
    match kind {
        InstallerKind::Msi => extension.as_deref() == Some(PACKAGE_ARCHIVE),
        InstallerKind::InnoSetup => {
            extension.as_deref() == Some(PART)
                && format::stem(name)
                    .strip_prefix(stem)
                    .and_then(|rest| rest.strip_prefix('-'))
                    .is_some_and(|number| number.starts_with(|c: char| c.is_ascii_digit()))
        }
        InstallerKind::Nsis => false,
    }
}

impl Library {
    /// Installs at `place` the game of an installer that the player answers, which `runner`
    /// runs, or adds it to the game that it goes into, where that game is: the game, or
    /// `None` when it is already there. An import may run meanwhile. Blocks for as long as
    /// the player takes: call it off the UI thread.
    pub fn install_answered(
        &self,
        candidate: &Candidate,
        place: Place,
        runner: &dyn InstallerRunner,
        interrupt: &Interrupt,
    ) -> Result<Option<Game>, NotInstalled> {
        let (over, _changing) = {
            // No import changes it between the two.
            let _commit = lock(&self.commit_lock);
            let over = candidate
                .goes_into()
                .map(|game| self.to_change(game))
                .transpose()?;
            let changing = over.as_ref().map(|game| Answered::over(self, game.game.id));
            (over, changing)
        };
        let root = match &over {
            Some(game) => &game.root,
            None => &self.root_of(place).ok_or(Error::DriveAway)?,
        };
        let create_staging = || {
            // What a crash left goes under this lock, all of it.
            let _commit = lock(&self.commit_lock);
            let number = self.answered.fetch_add(1, Ordering::Relaxed);
            let name = format!("{ANSWERED_STAGING}-{number}");
            Staging::create(&root.incoming_dir(), &name)
        };
        self.make_room_beside_import(
            root,
            candidate.size().saturating_add(self.promised(root.place)?),
        )?;
        let staged = self.stage_installer(
            candidate,
            over.as_ref(),
            runner,
            root,
            create_staging,
            interrupt,
            &mut |_| {},
        )?;
        let added = SystemTime::now();
        let _commit = lock(&self.commit_lock);
        Ok(match &over {
            Some(game) => self.add_to(game, candidate, added, &staged, &Steps::default())?,
            None => {
                let mut catalog = Catalog::new(self.catalog_dir());
                self.install(candidate, root, added, &mut catalog, staged)?
            }
        })
    }

    /// Runs the installer of a game into a staging directory, and finds the game there, or
    /// runs it over the game `over` that it adds to. The caller has made room for it.
    /// `progress` gets how many bytes of the installer are done.
    #[expect(
        clippy::too_many_arguments,
        reason = "each is a part of one installation"
    )]
    pub(crate) fn stage_installer(
        &self,
        candidate: &Candidate,
        over: Option<&ChangeableGame>,
        runner: &dyn InstallerRunner,
        root: &Root,
        create_staging: impl FnOnce() -> io::Result<Staging>,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Staged, Failure> {
        let Source::Installer {
            path: source, kind, ..
        } = &candidate.source
        else {
            return Err(Failure::Skip(Reason::NotInstalled));
        };
        let paths: Vec<_> = candidate
            .files
            .iter()
            .filter_map(|file| match &file.found.at {
                At::File(path) => Some(path.clone()),
                At::Entry(_) | At::Written(_) => None,
            })
            .collect();
        let staging = create_staging()?;
        let cover = import::install_cover(candidate, None, staging.path())
            .map_err(|failure| failure.at(source))?;

        let filled = Cell::new(false);
        let unread = AtomicBool::new(false);
        let is_stopped = || {
            let is_full =
                import::space(&root.path).is_ok_and(|space| space.free <= root.place.reserve());
            filled.set(filled.get() || is_full);
            is_full || unread.load(Ordering::Relaxed) || interrupt.get().is_some()
        };
        // Ends the digests when the installer has failed.
        let failed = AtomicBool::new(false);
        // At the same time, so that what one has read serves the other.
        let (installed, digests) = thread::scope(|scope| {
            let digests = scope.spawn(|| {
                let digests = digests_of(&candidate.files, &paths, || {
                    failed.load(Ordering::Relaxed) || interrupt.get().is_some()
                });
                unread.store(digests.is_err(), Ordering::Relaxed);
                digests
            });
            let run = InstallerRun {
                kind: *kind,
                installer: source,
                files: &paths,
                staging_dir: staging.path(),
                content_dir: over.and_then(|game| game.files.content_dir.as_deref()),
            };
            let size = candidate.size();
            let installed = runner.run(
                run,
                &mut |thousandths| progress(size / 1000 * u64::from(thousandths.min(1000))),
                &is_stopped,
            );
            failed.store(installed.is_err(), Ordering::Relaxed);
            (installed, digests.join())
        });
        let digests = digests.unwrap_or_else(|panic| std::panic::resume_unwind(panic));
        if filled.get() {
            return Err(Failure::End(
                ImportEnd::StorageFull,
                Some(Reason::NotEnoughSpace),
            ));
        }
        if (installed.is_err() || digests.is_err())
            && let Some(interruption) = interrupt.wait(REMOVAL_REPORTED_WITHIN)
        {
            return Err(Failure::End(ImportEnd::Interrupted(interruption), None));
        }
        let digests = match (digests, installed) {
            (Ok(digests), Ok(())) => digests,
            (Ok(_) | Err(CopyFailure::Interrupted(_)), Err(InstallerFailed::Asks)) => {
                return Err(Failure::Hold(Hold::Needs(Need::Answer)));
            }
            (Ok(_) | Err(CopyFailure::Interrupted(_)), Err(InstallerFailed::Failed)) => {
                return Err(Failure::Hold(Hold::Failed(TransferFailure::NotInstalled)));
            }
            (Ok(_) | Err(CopyFailure::Interrupted(_)), _) => {
                return Err(Failure::Skip(Reason::NotInstalled));
            }
            (Err(failure), _) => return Err(failure.at(source)),
        };
        let setup = if over.is_some() {
            None
        } else {
            let Some(setup) = game_in(&staging.path().join(SETUP_DIR))? else {
                warn!(path = %source.display(), "an installer left no game");
                return Err(Failure::Skip(
                    if candidate.adds() && self.has_game_for(candidate)? {
                        Reason::ForWhichGame
                    } else {
                        Reason::NotInstalled
                    },
                ));
            };
            info!(
                program = setup.program,
                title = setup.title,
                "game installed"
            );
            Some(setup)
        };
        progress(candidate.size());
        Ok(Staged {
            sha1: digests.first().map(|file| file.sha1).unwrap_or_default(),
            data: digests.iter().map(|file| file.sha256).collect(),
            cover,
            staging,
            setup,
        })
    }
}

/// A game that an installer which the player answers goes into, until that ends.
struct Answered<'a> {
    library: &'a Library,
    game: GameId,
}

impl<'a> Answered<'a> {
    fn over(library: &'a Library, game: GameId) -> Self {
        lock(&library.answered_over).push(game);
        Self { library, game }
    }
}

impl Drop for Answered<'_> {
    fn drop(&mut self) {
        let mut games = lock(&self.library.answered_over);
        if let Some(at) = games.iter().position(|game| *game == self.game) {
            games.swap_remove(at);
        }
    }
}

/// The digests of the installer's files, which are at `paths`, unless `is_ended` becomes true.
fn digests_of(
    files: &[GameFile],
    paths: &[PathBuf],
    is_ended: impl Fn() -> bool,
) -> Result<Vec<Copied>, CopyFailure> {
    let interrupt = Interrupt::new();
    files
        .iter()
        .zip(paths)
        .map(|(file, path)| {
            let mut source = File::open(path).map_err(CopyFailure::Read)?;
            import::copy(
                &mut source,
                &mut io::sink(),
                file.found.size,
                &interrupt,
                &mut |_| {
                    if is_ended() {
                        interrupt.stop();
                    }
                },
            )
        })
        .collect()
}

/// The game in the directory `setup` that an installer wrote; `None` if there is none.
fn game_in(setup: &Path) -> io::Result<Option<Setup>> {
    let contents = Contents::read(setup)?;
    let programs: Vec<_> = contents.programs.iter().collect();
    Ok(what_starts(&programs, &contents).map(|main| Setup {
        entry: main.entry,
        program: main.program,
        title: main.title,
        size: contents.size,
    }))
}

/// What an installer did over a game.
pub(crate) struct Over<'a> {
    /// The layer it wrote.
    pub written: &'a Path,
    /// The game's own folder, below all that installers wrote.
    pub folder: &'a str,
    /// What started the game: a program, or a shortcut to one.
    pub entry: &'a str,
}

/// What starts the game in the directory `setup`, which an installer changed, and the size of
/// all there; `None` when that installer is not one for this game: it changed nothing of the
/// game's own folder, or made a shortcut to a program elsewhere.
pub(crate) fn game_with(setup: &Path, over: &Over<'_>) -> io::Result<Option<(String, u64)>> {
    if !changes(over.written, over.folder)? {
        return Ok(None);
    }
    let contents = Contents::read(setup)?;
    let (own, others): (Vec<_>, Vec<_>) = contents
        .programs
        .iter()
        .partition(|program| Path::new(&program.path).starts_with(over.folder));
    let by = contents
        .shortcuts
        .iter()
        .find(|shortcut| shortcut.link.as_deref() == Some(over.entry));
    let kept = own.iter().find(|program| match by {
        Some(shortcut) => shortcut.starts(program),
        None => program.path == over.entry,
    });
    let mut is_another_started = false;
    for shortcut in Contents::read(over.written)?.shortcuts {
        let starts = |program: &&Program| shortcut.starts(program);
        if own.iter().any(starts) {
            is_another_started |= !kept.is_some_and(starts);
        } else if others.iter().any(starts) {
            return Ok(None);
        }
    }
    let entry = if kept.is_some() && !is_another_started {
        Some(over.entry.to_owned())
    } else {
        what_starts(&own, &contents).map(|main| main.entry)
    };
    Ok(entry.map(|entry| (entry, contents.size)))
}

/// Whether `entry` starts a game in the directory `setup`: it is a program, or a shortcut to
/// one.
pub(crate) fn is_started_by(setup: &Path, entry: &str) -> io::Result<bool> {
    let contents = Contents::read(setup)?;
    let mut shortcuts = contents.shortcuts.iter();
    Ok(
        match shortcuts.find(|shortcut| shortcut.link.as_deref() == Some(entry)) {
            Some(shortcut) => (contents.programs.iter()).any(|program| shortcut.starts(program)),
            None => windows::has_window(&setup.join(entry))?.is_some(),
        },
    )
}

/// Whether the layer `written` holds or hides something in `folder`.
fn changes(written: &Path, folder: &str) -> io::Result<bool> {
    let mut pending = vec![written.join(folder)];
    while let Some(path) = pending.pop() {
        let entries = match fs::read_dir(&path) {
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied
                ) =>
            {
                continue;
            }
            // The folder itself is hidden.
            Err(error) if error.kind() == io::ErrorKind::NotADirectory => return Ok(true),
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                return Ok(true);
            }
            pending.push(entry.path());
        }
    }
    Ok(false)
}

/// What starts a game that an installer left, by paths below what it wrote.
struct Main {
    /// What Windows is asked to start: the shortcut, which knows the arguments and the folder
    /// that the program needs, or else the program.
    entry: String,
    program: String,
    /// The name of the shortcut.
    title: Option<String>,
}

/// What starts the game made of `programs`, past the window that its store has opened first.
fn what_starts(programs: &[&Program], contents: &Contents) -> Option<Main> {
    let main = main_program(programs, &contents.shortcuts)?;
    let paths = programs
        .iter()
        .filter(|program| !program.is_player)
        .map(|program| program.path.as_str());
    let game = contents
        .notes
        .iter()
        .find_map(|note| note.past(&main.program, paths.clone()));
    Some(match game {
        Some(game) => Main {
            entry: game.to_owned(),
            program: game.to_owned(),
            title: main.title,
        },
        None => main,
    })
}

/// What starts the game made of `programs`: one that a shortcut starts, those on the desktop
/// first, or else the one of the first folder that holds a game, the folders nearest to the
/// root first.
fn main_program(programs: &[&Program], shortcuts: &[Shortcut]) -> Option<Main> {
    let mut started: Vec<_> = programs
        .iter()
        .filter_map(|program| {
            let shortcut = shortcuts.iter().find(|shortcut| {
                shortcut.starts(program) && (shortcut.link.is_some() || !program.is_player)
            })?;
            Some((*program, shortcut))
        })
        .collect();
    if started.is_empty() {
        let programs = || programs.iter().filter(|program| !program.is_player);
        let nearest = programs().min_by_key(|program| (program.depth(), &program.path))?;
        let folder = nearest.folder();
        let beside = programs().filter(|program| program.folder() == folder);
        let program = windows::main_program(
            beside.copied().cloned().collect(),
            format::base_name(folder),
        )?;
        return Some(Main {
            entry: program.path.clone(),
            program: program.path,
            title: None,
        });
    }
    if started.iter().any(|(_, shortcut)| shortcut.is_offered()) {
        started.retain(|(_, shortcut)| shortcut.is_offered());
    }
    // Each by the name of its own shortcut, which is that of the game for one of them.
    let folder = started
        .iter()
        .map(|(program, _)| format::base_name(program.folder()))
        .next()
        .unwrap_or_default();
    let candidates = started.iter().map(|(program, _)| (*program).clone());
    let main = windows::main_program(candidates.collect(), folder)?;
    let (_, shortcut) = started
        .iter()
        .find(|(program, _)| program.path == main.path)?;
    Some(Main {
        entry: shortcut.link.clone().unwrap_or_else(|| main.path.clone()),
        program: main.path,
        title: Some(shortcut.name.clone()),
    })
}

/// What an installer wrote.
#[derive(Default)]
struct Contents {
    size: u64,
    /// Those that may start a game, by their paths below the directory.
    programs: Vec<Program>,
    /// In the order in which they are preferred. The shortest names come before others, which
    /// say more, as in "Quest (safe mode)".
    shortcuts: Vec<Shortcut>,
    notes: Vec<StoreNote>,
}

impl Contents {
    /// Follows no link. What the installer made such that it cannot be read is no game's.
    fn read(setup: &Path) -> io::Result<Self> {
        let mut contents = Self::default();
        let mut links = Vec::new();
        let mut pending = vec![(setup.to_owned(), String::new())];
        while let Some((dir, below)) = pending.pop() {
            let entries = match fs::read_dir(&dir).and_then(Iterator::collect::<io::Result<Vec<_>>>)
            {
                Err(error) if !below.is_empty() => {
                    debug!(dir = %dir.display(), %error, "passing over a folder of an installer");
                    continue;
                }
                entries => entries?,
            };
            let holds = |dir: &str| Path::new(&below).starts_with(dir);
            let is_system = holds(SYSTEM_DIR);
            let is_shortcuts = holds(SHORTCUTS_DIR);
            for entry in entries {
                let Ok(metadata) = entry.metadata() else {
                    continue;
                };
                // A game that such a name would lead to could not be recorded.
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                if metadata.is_dir() {
                    pending.push((entry.path(), format!("{below}{name}/")));
                } else if metadata.is_file() {
                    contents.size += metadata.len();
                    if is_shortcuts {
                        contents.shortcuts.extend(Shortcut::read(&entry.path()));
                    } else if format::extension_of(&name).as_deref() == Some(LINK) {
                        links.push(format!("{below}{name}"));
                    } else if store_notes::is_note(&name) {
                        let folder = below.trim_end_matches('/');
                        contents
                            .notes
                            .extend(StoreNote::read(&entry.path(), folder));
                    } else if !is_system {
                        let program = windows::program(&entry, &name, &below);
                        contents.programs.extend(program.ok().flatten());
                    }
                }
            }
        }
        for shortcut in &mut contents.shortcuts {
            shortcut.find_among(&links);
        }
        contents.notes.sort();
        contents.shortcuts.sort_by_key(|shortcut| {
            (
                shortcut.link.is_none(),
                windows::is_beside_a_game(&shortcut.name),
                !shortcut.is_on_desktop,
                shortcut.name.len(),
                shortcut.name.clone(),
            )
        });
        Ok(contents)
    }
}

/// A shortcut an installer made, as Proton notes it.
struct Shortcut {
    /// What the player reads under it.
    name: String,
    /// The file name of what it starts, lowercase.
    target: String,
    /// The folder it starts it in, below `setup/`, if it has one.
    folder: Option<String>,
    /// The shortcut itself, below `setup/`, if it is there.
    link: Option<String>,
    /// Whether the desktop has one of its name.
    is_on_desktop: bool,
}

impl Shortcut {
    fn read(path: &Path) -> Option<Self> {
        path.extension()
            .filter(|extension| *extension == SHORTCUT)?;
        let mut text = Vec::new();
        File::open(path)
            .and_then(|file| file.take(SHORTCUT_LIMIT).read_to_end(&mut text))
            .ok()?;
        Self::parse(&String::from_utf8_lossy(&text))
    }

    fn parse(text: &str) -> Option<Self> {
        let value = |key: &str| {
            text.lines()
                .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        };
        Some(Self {
            name: title::sanitize(value("Name")?),
            target: value("StartupWMClass")?.to_lowercase(),
            folder: value("Path")
                .and_then(|path| Some(path.split_once("/drive_c/")?.1))
                .map(|below| format!("drive_c/{}", below.trim_end_matches('/'))),
            link: value("Exec").and_then(link_of),
            is_on_desktop: false,
        })
    }

    /// Finds it among `links`, whatever the case in which it is noted. Proton keeps one note
    /// for all the shortcuts of a name, that of the last one made, which may be gone while
    /// that of the desktop is left.
    fn find_among(&mut self, links: &[String]) {
        let Some(noted) = self.link.take().map(|noted| noted.to_lowercase()) else {
            return;
        };
        let on_desktop = links.iter().find(|link| {
            let link = link.to_lowercase();
            let folder = link.rsplit_once('/').map_or("", |(folder, _)| folder);
            format::base_name(&link) == format::base_name(&noted)
                && format::base_name(folder) == DESKTOP
        });
        self.is_on_desktop = on_desktop.is_some();
        self.link = links
            .iter()
            .find(|link| link.to_lowercase() == noted)
            .or(on_desktop)
            .cloned();
    }

    /// Whether the installer puts the game forward with it.
    fn is_offered(&self) -> bool {
        self.is_on_desktop && !windows::is_beside_a_game(&self.name)
    }

    fn starts(&self, program: &Program) -> bool {
        format::base_name(&program.path).to_lowercase() == self.target
            && self
                .folder
                .as_ref()
                .is_none_or(|folder| Path::new(&program.path).starts_with(folder))
            && !self.name.is_empty()
    }
}

/// The path below `setup/` of the shortcut that the command `exec` starts, as in
/// `"C:\\\\users\\\\Public\\\\Desktop\\\\Quest.lnk"`. Proton writes four backslashes for one,
/// and fewer before what a command line would read otherwise.
fn link_of(exec: &str) -> Option<String> {
    let path = exec
        .trim_matches('"')
        .replace(r"\\\\", "/")
        .replace('\\', "");
    let below = path
        .strip_prefix("C:/")
        .or_else(|| path.strip_prefix("c:/"))?;
    Some(format!("drive_c/{below}"))
}
