//! The engines that the player brings
//! ([ADR 0020](../../../docs/adr/0020-offline-first-and-player-engines.md#player-engines)):
//! installing one, removing it, and copying the files it needs.
//!
//! `bathynomos-games` reads their manifests and runs them. Nothing here looks at what the files
//! of an engine are.

use std::collections::{BTreeSet, HashMap, hash_map};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::fd::OwnedFd;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use bathynomos_games::{
    ENGINE_MANIFEST, Engine, Engines, ManifestError, PlayerEngine, PlayerEngineDirs,
    PlayerEngineError, PlayerEngines, is_storable,
};
use bathynomos_recipe::{Download, EngineRecipe, Processor};
use rustix::fs::{AtFlags, CWD, FileType, Mode, OFlags, ResolveFlags};
use rustix::io::Errno;
use tracing::{error, info, warn};

use crate::format::{GameTypes, known_extensions};
use crate::import::{COPY_STAGING, CopyFailure, Failure, ImportEnd, Space, Staging, copy, space};
use crate::interrupt::{DriveReads, Interrupt, Interruption};
use crate::library::{Library, lock, remove_tree, sync_dir};
use crate::limits::{ENTRIES_LIMIT, FILES_RESERVE};
use crate::package::{self, Archive, PackageError};
use crate::parts::{self, Copying, Parts};
use crate::places::Place;
use crate::programs::{InstallProgress, InstallSizes, NotInstalled};
use crate::recipe::{self, RecipeFile, RecipeFileError};
use crate::scan::Reason;
use crate::tree::{self, Unreadable};

/// Largest total of what such a file holds, in bytes.
const CONTENT_LIMIT: u64 = 4 << 30;

/// The type of a file in its Unix mode.
const TYPE_MASK: u32 = 0o170_000;
const REGULAR: u32 = 0o100_000;

/// A file that holds an engine, or the recipe of one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FoundEngine {
    pub path: PathBuf,
    /// Bytes that are copied to install it; 0 for one that cannot be.
    pub size: u64,
    /// The engine, or why it cannot be installed.
    pub engine: Result<Engine, Reason>,
    /// What brings its files, when the file does not hold them.
    pub recipe: Option<FoundEngineRecipe>,
}

/// The recipe of an engine, on a drive or from a catalogue.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct FoundEngineRecipe {
    /// The SHA-256 of its file.
    pub digest: [u8; 32],
    pub recipe: EngineRecipe,
    pub parts: Parts,
}

impl FoundEngine {
    /// The engine whose recipe is at `path`, to be installed where `dirs` says. Its parts are
    /// yet to be looked for.
    pub(crate) fn read_recipe(
        path: PathBuf,
        dirs: &PlayerEngineDirs,
    ) -> Result<Self, RecipeFileError> {
        let (recipe, engine) = RecipeFile::open(&path)?.engine(dirs)?;
        let recipe = recipe.on(Processor::HERE);
        let recipe = recipe.ok_or(RecipeFileError::OtherProcessor)?;
        if let Some(claim) = recipe.claim_to_be_bathynomos() {
            return Err(RecipeFileError::Content(format!(
                "only a recipe of BathynomOS's own may bear its name: {claim}"
            )));
        }
        Ok(Self {
            size: parts::size(&recipe.downloads),
            engine: Ok(engine),
            recipe: Some(FoundEngineRecipe {
                digest: recipe::digest(&path)?,
                recipe,
                parts: Parts::default(),
            }),
            path,
        })
    }

    /// The bytes that installing it from its recipe takes, all of which it downloads.
    pub fn download_sizes(&self) -> InstallSizes {
        let recipe = self.recipe.as_ref();
        let downloads = recipe.map_or(&[][..], |found| &found.recipe.downloads);
        InstallSizes {
            copied: parts::size(downloads),
            room: parts::room(downloads),
        }
    }

    /// The first download of its recipe that its drive lacks.
    pub fn lacks_download(&self) -> Option<&Download> {
        let found = self.recipe.as_ref()?;
        found.parts.lacking(&found.recipe.downloads)
    }
}

/// The games that `engines` run.
pub fn game_types(engines: &Engines) -> GameTypes {
    let declared = engines
        .player_engines()
        .engines()
        .iter()
        .filter_map(|engine| engine.player())
        .flat_map(PlayerEngine::systems)
        .flat_map(|console| {
            let extensions = console.extensions.iter().cloned();
            extensions.map(|extension| (extension, console.system))
        });
    GameTypes::new(engines.systems().collect(), declared)
}

/// Why an engine with such a manifest is not taken.
pub(crate) fn refusal(error: &ManifestError) -> PackageError {
    match error {
        ManifestError::Player(PlayerEngineError::NeedsNewerBathynomos) => {
            PackageError::NeedsNewerBathynomos
        }
        _ => PackageError::NotRecognised,
    }
}

/// The path of the program of an engine of the player, in the directory of the engine.
fn program_of(engine: &Engine) -> Option<&Path> {
    let program = Path::new(engine.program());
    program.strip_prefix(engine.player()?.dir()).ok()
}

/// What came of the files copied for an engine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EngineFiles {
    pub end: ImportEnd,
    pub copied: usize,
    pub not_copied: Vec<NotCopied>,
}

/// A file that was not copied for an engine.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NotCopied {
    pub path: PathBuf,
    pub reason: Reason,
}

/// A file or a folder of a drive, among which the player picks what an engine needs.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DriveEntry {
    pub path: PathBuf,
    pub folder: bool,
    /// Bytes of a file; 0 for a folder.
    pub size: u64,
}

/// What a folder of a drive holds.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct DriveFolder {
    pub entries: Vec<DriveEntry>,
    /// Whether it holds more than these.
    pub cut: bool,
}

/// The most entries of a folder that are listed.
const MOST_LISTED: usize = 1000;

/// What `folder` of a drive holds: the folders, then the files, each by name. The hidden
/// ones are left out, and so are links, which are never followed, and what cannot be read.
pub fn list_folder(folder: &Path) -> io::Result<DriveFolder> {
    list_at_most(folder, MOST_LISTED)
}

fn list_at_most(folder: &Path, most: usize) -> io::Result<DriveFolder> {
    // In order, so that the last goes when there are too many.
    let mut kept = BTreeSet::new();
    let mut cut = false;
    for entry in fs::read_dir(folder)? {
        let read = entry.and_then(|entry| Ok((entry.file_type()?, entry)));
        let (kind, entry) = match read {
            Ok(read) => read,
            Err(error) => {
                warn!(%error, "an entry of a folder of a drive cannot be read");
                continue;
            }
        };
        let name = entry.file_name();
        if name.as_encoded_bytes().starts_with(b".") || !(kind.is_dir() || kind.is_file()) {
            continue;
        }
        let order = name.to_string_lossy().to_lowercase();
        kept.insert((kind.is_file(), order, entry.path()));
        if kept.len() > most {
            kept.pop_last();
            cut = true;
        }
    }
    let entries = kept.into_iter().filter_map(|(file, _, path)| {
        let size = if file {
            let found = fs::symlink_metadata(&path)
                .inspect_err(|error| warn!(%error, "a file of a drive cannot be read"));
            found.ok()?.len()
        } else {
            0
        };
        Some(DriveEntry {
            path,
            folder: !file,
            size,
        })
    });
    Ok(DriveFolder {
        entries: entries.collect(),
        cut,
    })
}

/// An engine's file, open and checked.
struct EngineFile {
    engine: Engine,
    archive: Archive,
    /// The directories it names, by path.
    directories: Vec<String>,
    files: Vec<Entry>,
    /// How many files and directories it makes.
    entries: u64,
}

struct Entry {
    index: usize,
    path: String,
    size: u64,
    is_program: bool,
}

impl EngineFile {
    fn open(path: &Path, dirs: &PlayerEngineDirs) -> Result<Self, PackageError> {
        let mut archive = package::open(path)?;
        let mut directories = Vec::new();
        let mut files = Vec::new();
        for index in 0..archive.len() {
            let entry = archive.by_index_raw(index).map_err(package::from_zip)?;
            let name = str::from_utf8(entry.name_raw()).map_err(|_| PackageError::Damaged)?;
            if let Some(directory) = name.strip_suffix('/') {
                directories.push(directory.to_owned());
                continue;
            }
            let mode = entry.unix_mode().unwrap_or(REGULAR);
            package::check_readable(&entry)?;
            if !matches!(mode & TYPE_MASK, 0 | REGULAR) {
                return Err(PackageError::Damaged);
            }
            files.push(Entry {
                index,
                path: name.to_owned(),
                size: entry.size(),
                is_program: mode & 0o111 != 0,
            });
        }
        let paths = files.iter().map(|file| file.path.as_str());
        let entries = count_entries(paths, directories.iter().map(String::as_str))
            .ok_or(PackageError::Damaged)?;
        let total = files.iter().map(|file| file.size);
        if total.fold(0, u64::saturating_add) > CONTENT_LIMIT {
            return Err(PackageError::Damaged);
        }

        let text = package::read_manifest(&mut archive, ENGINE_MANIFEST)?;
        let engine = Engine::parse_player(&text, dirs, &known_extensions()).map_err(|error| {
            warn!(path = %path.display(), "player engine refused: {error}");
            refusal(&error)
        })?;
        let program = program_of(&engine);
        let has_program = files.iter().any(|file| {
            file.is_program && program.is_some_and(|program| program == Path::new(&file.path))
        });
        if !has_program {
            warn!(path = %path.display(), "player engine refused: it lacks its program");
            return Err(PackageError::NotRecognised);
        }
        Ok(Self {
            engine,
            archive,
            directories,
            files,
            entries,
        })
    }

    fn size(&self) -> u64 {
        self.files.iter().map(|file| file.size).sum()
    }

    /// Bytes it takes on a storage, directories included.
    fn room(&self, space: &Space) -> u64 {
        let files = self.files.iter().map(|file| space.taken_by(file.size));
        let directories = self.entries - self.files.len() as u64;
        files.fold(
            space.taken_by(1).saturating_mul(directories),
            u64::saturating_add,
        )
    }

    /// Copies everything of the archive, which is at `path`, into `directory`, not synced.
    fn unpack(
        &mut self,
        path: &Path,
        directory: &Path,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), NotInstalled> {
        let fail = |failure: CopyFailure| failure.at(path);
        for path in &self.directories {
            tree::create(directory, path)?;
        }
        let mut done = 0;
        for file in &self.files {
            let (parent, name) = tree::split(&file.path);
            let target = tree::create(directory, parent)?.join(name);
            let mut destination =
                File::create_new(&target).map_err(|error| fail(CopyFailure::Write(error)))?;
            let mut source = self
                .archive
                .by_index(file.index)
                .map_err(|error| fail(package::from_zip(error).into()))?;
            let mut progress = |copied| progress(done + copied);
            copy(
                &mut source,
                &mut destination,
                file.size,
                interrupt,
                &mut progress,
            )
            .map_err(fail)?;
            tree::set_file_mode(&target, file.is_program)?;
            done += file.size;
        }
        Ok(())
    }
}

/// How many files and directories these paths make, those they imply included. None if there
/// are too many, or if they cannot be kept together: each names one file or one directory,
/// and is spelled one way wherever it is.
fn count_entries<'a>(
    files: impl Iterator<Item = &'a str>,
    directories: impl Iterator<Item = &'a str>,
) -> Option<u64> {
    struct Node<'a> {
        id: u64,
        name: &'a str,
        is_directory: bool,
    }
    // By the directory that holds it and its name whatever the case. The root is 0.
    let mut nodes: HashMap<(u64, String), Node<'a>> = HashMap::new();
    let mut count = 0;
    let paths = files.map(|path| (path, false));
    for (path, is_directory) in paths.chain(directories.map(|path| (path, true))) {
        if !is_storable(path) {
            return None;
        }
        let mut parent = 0;
        let mut names = path.split('/').peekable();
        while let Some(name) = names.next() {
            let is_directory = is_directory || names.peek().is_some();
            parent = match nodes.entry((parent, name.to_lowercase())) {
                hash_map::Entry::Vacant(place) => {
                    count += 1;
                    if count > ENTRIES_LIMIT {
                        return None;
                    }
                    place.insert(Node {
                        id: count,
                        name,
                        is_directory,
                    });
                    count
                }
                hash_map::Entry::Occupied(node) => {
                    let node = node.get();
                    if node.name != name || !(node.is_directory && is_directory) {
                        return None;
                    }
                    node.id
                }
            };
        }
    }
    Some(count)
}

impl Library {
    /// Where the engines of the player are.
    pub fn engine_dirs(&self) -> PlayerEngineDirs {
        PlayerEngineDirs {
            engines: self.data().join("engines"),
            data: self.data().join("engine-data"),
        }
    }

    pub(crate) fn read_engine(&self, path: PathBuf) -> FoundEngine {
        let file = EngineFile::open(&path, &self.engine_dirs());
        FoundEngine {
            size: file.as_ref().map_or(0, EngineFile::size),
            engine: file.map(|file| file.engine).map_err(Reason::from),
            recipe: None,
            path,
        }
    }

    /// The engine whose recipe is at `path`. Its parts are yet to be looked for.
    pub(crate) fn read_engine_recipe(&self, path: PathBuf) -> FoundEngine {
        FoundEngine::read_recipe(path.clone(), &self.engine_dirs()).unwrap_or_else(|error| {
            warn!(path = %path.display(), %error, "cannot take the recipe of an engine");
            FoundEngine {
                size: 0,
                engine: Err(error.into()),
                recipe: None,
                path,
            }
        })
    }

    /// Installs an engine found on a drive, or downloaded for a transfer, in place of an
    /// earlier one of the same id, none of whose games runs. `progress` gets the bytes copied
    /// and their total. Waits for the import that runs.
    pub fn install_engine(
        &self,
        found: &FoundEngine,
        shipped: &Engines,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<(), NotInstalled> {
        let engine = found.engine.as_ref();
        let engine = engine.map_err(|&reason| NotInstalled::Failed(reason))?;
        if shipped.has_engine(engine.id()) {
            return Err(NotInstalled::Failed(Reason::NotRecognised));
        }
        let _import = self
            .wait_for_import(interrupt)
            .map_err(NotInstalled::Interrupted)?;
        // Another may have come since the player was asked.
        let there = PlayerEngines::load(
            &self.engine_dirs(),
            shipped,
            &known_extensions(),
            HashMap::new(),
            None,
        );
        let there = there?;
        if let Some(other) = there.conflicting_with(engine) {
            let name = other.player().map_or(other.id(), PlayerEngine::name);
            return Err(NotInstalled::TakesGamesOf(name.to_owned()));
        }
        let installed = match &found.recipe {
            None => self.unpack_engine(&found.path, engine, interrupt, &mut progress),
            Some(recipe) => {
                self.assemble_engine(&found.path, recipe, engine, interrupt, &mut progress)
            }
        };
        installed.map_err(|end| end.or_removal(Place::Console, interrupt))
    }

    fn unpack_engine(
        &self,
        path: &Path,
        engine: &Engine,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), NotInstalled> {
        let fail = |failure: CopyFailure| failure.at(path);
        let mut file =
            EngineFile::open(path, &self.engine_dirs()).map_err(|error| fail(error.into()))?;
        if file.engine != *engine {
            return Err(NotInstalled::Failed(Reason::Damaged));
        }
        let total = file.size();
        let space = space(self.data())?;
        let console = self.console();
        self.make_room(&console, file.room(&space))?;
        if space
            .files
            .is_some_and(|files| files < file.entries + FILES_RESERVE)
        {
            return Err(NotInstalled::Failed(Reason::NotEnoughSpace));
        }
        let staging = Staging::create(&console.incoming_dir(), COPY_STAGING)?;
        file.unpack(path, staging.path(), interrupt, &mut |copied| {
            progress(copied, total);
        })?;
        self.move_engine_in(staging, engine, interrupt)
    }

    /// Puts together the engine whose recipe is at `path`, in a directory beside the one that
    /// holds its downloads.
    fn assemble_engine(
        &self,
        path: &Path,
        found: &FoundEngineRecipe,
        engine: &Engine,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), NotInstalled> {
        let downloads = &found.recipe.downloads;
        self.check_unpacks(downloads)?;
        let console = self.console();
        let downloaded = found.parts.downloaded(downloads, &console);
        self.make_room(&console, parts::room(downloads).saturating_sub(downloaded))?;
        let whole = Staging::create(&console.incoming_dir(), COPY_STAGING)?;
        let work = whole.path().join("work");
        fs::create_dir(&work)?;
        let staging = Staging::of(whole.path().join("engine"));
        fs::create_dir(staging.path())?;

        let mut file = parts::take_recipe(path, found.digest, &work)?;
        let refuse = |error: RecipeFileError| NotInstalled::Failed(error.into());
        let (recipe, manifest) = file.engine(&self.engine_dirs()).map_err(refuse)?;
        if recipe != found.recipe || manifest != *engine {
            return Err(NotInstalled::Failed(Reason::Damaged));
        }
        let mut copying = Copying {
            interrupt,
            progress: &mut |step| {
                if let InstallProgress::Copying { copied, total } = step {
                    progress(copied, total);
                }
            },
            copied: 0,
            total: parts::size(downloads),
        };
        let files = parts::fetch(downloads, &found.parts, &console, &work, &mut copying)?;
        self.bring(downloads, &files, Place::Console, staging.path(), interrupt)?;
        parts::lay_own_files(&mut file, |_| staging.path().to_owned(), &work)?;
        let manifest = work.join(ENGINE_MANIFEST);
        fs::write(&manifest, file.manifest().map_err(refuse)?)?;
        tree::set_file_mode(&manifest, false)?;
        tree::put(&manifest, staging.path(), ENGINE_MANIFEST)?;
        remove_tree(&work)?;

        let program = program_of(engine).map(|program| staging.path().join(program));
        let runs = program.is_some_and(|program| {
            fs::metadata(program)
                .is_ok_and(|found| found.is_file() && found.permissions().mode() & 0o111 != 0)
        });
        if !runs {
            warn!(
                engine = engine.id(),
                "player engine refused: it lacks its program"
            );
            return Err(NotInstalled::Failed(Reason::NotRecognised));
        }
        self.move_engine_in(staging, engine, interrupt)
    }

    /// Moves an engine that is whole where the engines are, in place of an earlier one.
    fn move_engine_in(
        &self,
        staging: Staging,
        engine: &Engine,
        interrupt: &Interrupt,
    ) -> Result<(), NotInstalled> {
        let dirs = self.engine_dirs();
        tree::set_directory_mode(staging.path())?;
        staging.sync_all()?;
        if interrupt.is_stopped() {
            return Err(NotInstalled::Interrupted(Interruption::Stopped));
        }
        fs::create_dir_all(&dirs.engines)?;
        let place = dirs.engines.join(engine.id());
        if place.exists() {
            staging.exchange(&place)?;
            sync_dir(&dirs.engines)?;
        } else {
            staging.commit(&place, &self.console().incoming_dir())?;
            sync_dir(self.data())?;
        }
        info!(engine = engine.id(), "player engine installed");
        Ok(())
    }

    /// Bytes that the engine `id` takes, with what it keeps.
    pub fn engine_size(&self, id: &str) -> io::Result<u64> {
        let dirs = self.engine_dirs();
        let measure = |dir: PathBuf| tree::measure(&dir.join(id), Unreadable::LeaveOut);
        Ok(measure(dirs.engines)?.bytes + measure(dirs.data)?.bytes)
    }

    /// Removes the engine `id`, none of whose games runs, with what it keeps and its cache,
    /// the directory `cache`. The saves of its games stay. A removal cut short is completed
    /// by calling this again, or by [`Library::clear_leftovers`] once the engine has left
    /// where the engines are. Waits for the import that runs.
    pub fn remove_engine(&self, id: &str, cache: &Path) -> io::Result<()> {
        let _import = lock(&self.import_lock);
        let dirs = self.engine_dirs();
        let removed = self.console().incoming_dir().join("removed-engine");
        remove_if_there(&removed)?;
        remove_if_there(cache)?;
        // The engine leaves first: it is never listed without its files.
        match fs::rename(dirs.engines.join(id), &removed) {
            Ok(()) => {
                sync_dir(&dirs.engines)?;
                info!(engine = id, "player engine removed");
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        // It is gone, whatever becomes of its files: the next start takes what is left.
        let deleted = remove_if_there(&removed).and_then(|()| remove_if_there(&dirs.data.join(id)));
        if let Err(error) = deleted {
            error!(engine = id, %error, "files of a removed engine are left");
        }
        Ok(())
    }

    /// Deletes what an engine that is no longer there kept, which a removal cut short left.
    pub(crate) fn clear_engine_data(&self) -> io::Result<()> {
        let dirs = self.engine_dirs();
        let kept = match fs::read_dir(&dirs.data) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            kept => kept?,
        };
        for entry in kept {
            let entry = entry?;
            if !dirs.engines.join(entry.file_name()).try_exists()? {
                info!(path = %entry.path().display(), "deleting what a removed engine kept");
                remove_tree(&entry.path())?;
            }
        }
        Ok(())
    }

    /// Copies `files` of a drive where `engine` wants the files that the player brings it,
    /// under their names there, in place of files of the same names. `progress` gets the
    /// bytes copied and their total. When the console's own storage is full or fails, the
    /// files left are not copied for that reason; so are all of them if the engine wants none.
    /// Waits for the import that runs.
    pub fn import_engine_files(
        &self,
        engine: &PlayerEngine,
        files: &[PathBuf],
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64, u64),
    ) -> EngineFiles {
        let _import = lock(&self.import_lock);
        let mut report = EngineFiles {
            end: ImportEnd::Completed,
            copied: 0,
            not_copied: Vec::new(),
        };
        let not_copied = |files: &[PathBuf], reason| -> Vec<_> {
            let left = files.iter().cloned();
            left.map(|path| NotCopied { path, reason }).collect()
        };
        let directory = engine
            .import_dir()
            .ok_or_else(|| io::ErrorKind::Unsupported.into())
            .and_then(|path| open_directory(self.data(), Path::new(engine.data_dir()), path));
        let directory = match directory {
            Ok(directory) => directory,
            Err(error) => {
                error!(%error, "cannot open where an engine wants its files");
                report.not_copied = not_copied(files, Reason::NotCopied);
                return report;
            }
        };
        let size_of = |path: &PathBuf| fs::symlink_metadata(path).map_or(0, |found| found.len());
        let sizes: Vec<_> = files.iter().map(size_of).collect();
        let total = sizes.iter().copied().fold(0, u64::saturating_add);
        let mut reads = DriveReads::default();
        let mut done = 0u64;
        for (index, (path, size)) in files.iter().zip(sizes).enumerate() {
            let outcome = self.import_engine_file(&directory, path, interrupt, &mut |copied| {
                reads.succeeded();
                progress(done.saturating_add(copied), total);
            });
            done = done.saturating_add(size);
            if !matches!(outcome, Err(Failure::Skip(Reason::Unreadable))) {
                reads.succeeded();
            } else if let Some(interruption) = reads.failed(interrupt) {
                report.end = ImportEnd::Interrupted(interruption);
                break;
            }
            match outcome {
                Ok(()) => report.copied += 1,
                Err(Failure::Skip(reason)) => {
                    warn!(?reason, "a file was not copied for an engine");
                    report.not_copied.push(NotCopied {
                        path: path.clone(),
                        reason,
                    });
                }
                // Only an installer waits for the player.
                Err(Failure::Hold(_)) => report.not_copied.push(NotCopied {
                    path: path.clone(),
                    reason: Reason::NotCopied,
                }),
                Err(Failure::End(end, reason)) => {
                    let failed = reason.map(|reason| not_copied(&files[index..], reason));
                    report.not_copied.extend(failed.into_iter().flatten());
                    report.end = end;
                    break;
                }
                Err(Failure::Library(error)) => {
                    error!(%error, "the console's storage failed: no more files are copied");
                    report
                        .not_copied
                        .extend(not_copied(&files[index..], Reason::NotCopied));
                    break;
                }
            }
        }
        report
    }

    fn import_engine_file(
        &self,
        directory: &OwnedFd,
        path: &Path,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), Failure> {
        let fail = |failure: CopyFailure| failure.at(path);
        let name = path
            .file_name()
            .ok_or(Failure::Skip(Reason::NotRecognised))?;
        let mut source = open_plain_file(path).map_err(fail)?;
        let size = source
            .metadata()
            .map_err(|error| fail(CopyFailure::Read(error)))?
            .len();
        if !is_free_for_a_file(directory, name)? {
            return Err(Failure::Skip(Reason::NotCopied));
        }
        let console = self.console();
        self.make_room(&console, size)?;
        let staging = Staging::create(&console.incoming_dir(), COPY_STAGING)?;
        let staged = staging.path().join("file");
        let mut destination = File::create_new(&staged)?;
        copy(&mut source, &mut destination, size, interrupt, progress).map_err(fail)?;
        tree::set_file_mode(&staged, false).map_err(io::Error::other)?;
        destination
            .sync_all()
            .map_err(|error| fail(CopyFailure::Write(error)))?;
        rustix::fs::renameat(CWD, &staged, directory, name).map_err(io::Error::from)?;
        rustix::fs::fsync(directory).map_err(io::Error::from)?;
        Ok(())
    }
}

/// Opens a file that the player picked on a drive. A link there could lead to what the
/// console keeps from engines, so none is followed.
fn open_plain_file(path: &Path) -> Result<File, CopyFailure> {
    let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let opened = rustix::fs::openat2(CWD, path, flags, Mode::empty(), ResolveFlags::NO_SYMLINKS);
    let file = match opened {
        Ok(file) => File::from(file),
        Err(Errno::LOOP) => return Err(PackageError::NotRecognised.into()),
        Err(error) => return Err(CopyFailure::Read(error.into())),
    };
    if !file.metadata().map_err(CopyFailure::Read)?.is_file() {
        return Err(PackageError::NotRecognised.into());
    }
    Ok(file)
}

/// Whether `directory` has nothing called `name`, or a file that another can replace.
fn is_free_for_a_file(directory: &OwnedFd, name: &OsStr) -> io::Result<bool> {
    match rustix::fs::statat(directory, name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(found) => Ok(FileType::from_raw_mode(found.st_mode) == FileType::RegularFile),
        Err(Errno::NOENT) => Ok(true),
        Err(error) => Err(error.into()),
    }
}

/// Opens the directory `path` below `root`, creating and syncing what is missing up to
/// `player_data`. The engine writes in `root`: a link there is not followed, so that nothing
/// is copied elsewhere.
fn open_directory(player_data: &Path, root: &Path, path: &Path) -> io::Result<OwnedFd> {
    let flags = OFlags::DIRECTORY | OFlags::CLOEXEC;
    let resolve = ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS;
    fs::create_dir_all(root)?;
    for parent in root.ancestors().skip(1) {
        sync_dir(parent)?;
        if parent == player_data {
            break;
        }
    }
    let mut directory = rustix::fs::open(root, flags, Mode::empty())?;
    for name in path.components() {
        let name = name.as_os_str();
        match rustix::fs::mkdirat(&directory, name, Mode::from_raw_mode(0o755)) {
            Ok(()) => rustix::fs::fsync(&directory)?,
            Err(Errno::EXIST) => {}
            Err(error) => return Err(error.into()),
        }
        directory = rustix::fs::openat2(&directory, name, flags, Mode::empty(), resolve)?;
    }
    Ok(directory)
}

fn remove_if_there(directory: &Path) -> io::Result<()> {
    match remove_tree(directory) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_one_file_or_one_directory_spelled_one_way() {
        for (files, directories, count) in [
            (
                &["bin/run", "bin/lib/a"][..],
                &["bin", "empty/inner"][..],
                Some(6),
            ),
            (&["a", "a"], &[], None),
            (&["a", "A"], &[], None),
            (&["bin/run", "Bin/lib"], &[], None),
            (&["a/b", "a/B/c"], &[], None),
            (&["a/b"], &["A"], None),
            (&["a"], &["a"], None),
            (&["a"], &["A/b"], None),
            (&["../a"], &[], None),
            (&["a"], &["/b"], None),
        ] {
            let paths = files.iter().copied();
            assert_eq!(
                count_entries(paths, directories.iter().copied()),
                count,
                "{files:?} {directories:?}"
            );
        }
    }

    #[test]
    fn directories_that_paths_imply_count() {
        let deep = |file: u64| format!("{file}/{}f", "d/".repeat(499));
        let paths: Vec<_> = (0..200).map(deep).collect();
        let count = |files: usize| {
            let paths = paths[..files].iter().map(String::as_str);
            count_entries(paths, std::iter::empty())
        };
        assert_eq!(count(100), Some(50_100));
        assert_eq!(count(200), None);
    }

    #[test]
    fn a_folder_with_too_much_shows_the_first_by_name() -> io::Result<()> {
        let folder = tempfile::tempdir()?;
        for name in ["c", "A", "b", ".hidden"] {
            fs::write(folder.path().join(name), name)?;
        }
        fs::create_dir(folder.path().join("z"))?;
        for (most, names, cut) in [
            (4, &["z", "A", "b", "c"][..], false),
            (2, &["z", "A"], true),
        ] {
            let listed = list_at_most(folder.path(), most)?;
            let shown: Vec<_> = listed
                .entries
                .iter()
                .map(|it| it.path.file_name())
                .collect();
            let names: Vec<_> = names.iter().map(|name| Some(OsStr::new(name))).collect();
            assert_eq!((shown, listed.cut), (names, cut));
        }
        Ok(())
    }
}
