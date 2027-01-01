//! Installs, supplies and removes the engines that the player brings, off the UI thread, and
//! reports as it goes.
//!
//! The state asks for one of these at a time. An engine leaves those in use before its files
//! go, and joins them once it is installed.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread;

use async_channel::Receiver;
use bathynomos_games::PlayerEngine;
use bathynomos_library::{
    CatalogueAddress, DriveFolder, EngineFiles, FoundEngine, ImportEnd, Interrupt, Interruption,
    Library, NotCopied, NotInstalled, Reason, list_folder,
};
use bathynomos_recipe::Download;
use tracing::{error, info, warn};

use crate::drives::DriveId;
use crate::engine_downloads;
use crate::engines::InUse;
use crate::io_priority;
use crate::state::Input;
use crate::throttle::{PROGRESS_INTERVAL, Throttle};

/// A request to list a folder: another may be made before it ends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct ListingId(pub u32);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Installs the engine found on the drive, in place of the one with its id.
    Install {
        drive: DriveId,
        found: Box<FoundEngine>,
    },
    /// Asks for the transfer that downloads an engine of the catalogue at `address`, whose
    /// name is `catalogue`. [`Input::TransferAdded`] answers it, or [`Report::NotAsked`].
    Download {
        found: Box<FoundEngine>,
        address: CatalogueAddress,
        catalogue: String,
    },
    /// Copies `files` of the drive where `engine` wants them.
    Supply {
        drive: DriveId,
        engine: Box<PlayerEngine>,
        files: Vec<PathBuf>,
    },
    /// Lists this folder of a drive.
    List(ListingId, PathBuf),
    /// Removes the engine of this id.
    Remove(String),
    /// Measures what the engine of this id takes.
    Measure(String),
    /// Stops the copy.
    Stop,
    /// The drive is gone.
    Forget(DriveId),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// `copied` of the `total` bytes of what is installed or supplied are copied.
    Progress {
        copied: u64,
        total: u64,
    },
    Installed(Result<(), Failure>),
    /// No transfer downloads the engine of this name.
    NotAsked(String, Failure),
    Supplied(EngineFiles),
    /// What the folder of this request holds; none when it cannot be read.
    Listed(ListingId, Option<DriveFolder>),
    /// Whether the engine is gone. If not, removing it again completes that.
    Removed {
        gone: bool,
    },
    /// The bytes that an engine takes with what it keeps.
    Measured {
        id: String,
        /// None when they could not be measured.
        size: Option<u64>,
    },
}

/// Why an engine was not installed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Failure {
    Interrupted(Interruption),
    /// No file of the drive is this download of its recipe, by its name.
    LacksDownload(String),
    /// The engine of this name takes the same games.
    TakesGamesOf(String),
    Refused(Reason),
}

impl Failure {
    pub(crate) fn of(end: NotInstalled, found: &FoundEngine) -> Self {
        let recipe = found.recipe.as_ref().map(|found| &found.recipe);
        match end {
            NotInstalled::Interrupted(interruption) => Self::Interrupted(interruption),
            NotInstalled::LacksDownload(index) => {
                let download = recipe.and_then(|recipe| recipe.downloads.get(index));
                let name = download.map_or("", Download::file_name);
                Self::LacksDownload(name.to_owned())
            }
            NotInstalled::TakesGamesOf(name) => Self::TakesGamesOf(name),
            NotInstalled::Failed(reason) => Self::Refused(reason),
            failed => {
                error!(?failed, "the console could not keep an engine");
                Self::Refused(Reason::NotCopied)
            }
        }
    }
}

/// What the commands work with, on the thread of each.
#[derive(Clone)]
struct Work<R, T, A, C> {
    library: Arc<Library>,
    engines: InUse,
    /// Takes what the engines in use run, each time they change.
    report: R,
    tell: T,
    /// Keeps the console awake until what it returns is dropped.
    stay_awake: A,
    /// Where the games of an engine keep their cache, by its id.
    cache_dir: C,
}

/// Serves `commands` until their channel closes.
pub async fn serve<R, T, A, H, C>(
    library: Arc<Library>,
    engines: InUse,
    commands: Receiver<Command>,
    report: R,
    tell: T,
    stay_awake: A,
    cache_dir: C,
) where
    R: Fn(Input) + Clone + Send + 'static,
    T: Fn(Report) + Clone + Send + 'static,
    A: Fn() -> H + Clone + Send + 'static,
    C: Fn(&str) -> PathBuf + Clone + Send + 'static,
{
    let work = Work {
        library,
        engines,
        report,
        tell,
        stay_awake,
        cache_dir,
    };
    let mut copy: Option<(DriveId, Arc<Interrupt>)> = None;
    while let Ok(command) = commands.recv().await {
        match command {
            Command::Install { drive, found } => {
                let interrupt = Arc::new(Interrupt::new());
                copy = Some((drive, Arc::clone(&interrupt)));
                work.copy(
                    move |work| Report::Installed(work.install(&found, &interrupt)),
                    || Report::Installed(Err(Failure::Refused(Reason::NotCopied))),
                );
            }
            Command::Download {
                found,
                address,
                catalogue,
            } => {
                let work = work.clone();
                blocking::unblock(move || {
                    match engine_downloads::ask(
                        &work.library,
                        &work.engines.get(),
                        &found,
                        address,
                        catalogue,
                    ) {
                        Ok(transfer) => (work.report)(Input::TransferAdded(transfer)),
                        Err(failure) => {
                            let recipe = found.recipe.map(|found| found.recipe.title);
                            (work.tell)(Report::NotAsked(recipe.unwrap_or_default(), failure));
                        }
                    }
                })
                .detach();
            }
            Command::Supply {
                drive,
                engine,
                files,
            } => {
                let interrupt = Arc::new(Interrupt::new());
                copy = Some((drive, Arc::clone(&interrupt)));
                let not_copied = files.iter().cloned().map(|path| NotCopied {
                    path,
                    reason: Reason::NotCopied,
                });
                let failed = EngineFiles {
                    end: ImportEnd::Completed,
                    copied: 0,
                    not_copied: not_copied.collect(),
                };
                work.copy(
                    move |work| Report::Supplied(work.supply(&engine, &files, &interrupt)),
                    || Report::Supplied(failed),
                );
            }
            Command::List(id, folder) => {
                let tell = work.tell.clone();
                blocking::unblock(move || {
                    let listed = list_folder(&folder)
                        .inspect_err(|error| warn!(%error, "cannot read a folder of a drive"));
                    tell(Report::Listed(id, listed.ok()));
                })
                .detach();
            }
            Command::Measure(id) => {
                let (library, tell) = (Arc::clone(&work.library), work.tell.clone());
                blocking::unblock(move || {
                    let size = library.engine_size(&id).inspect_err(
                        |error| error!(engine = id, %error, "cannot measure a player engine"),
                    );
                    tell(Report::Measured {
                        id,
                        size: size.ok(),
                    });
                })
                .detach();
            }
            Command::Remove(id) => {
                let work = work.clone();
                blocking::unblock(move || {
                    let awake = (work.stay_awake)();
                    let gone = work.remove(&id);
                    drop(awake);
                    (work.tell)(Report::Removed { gone });
                })
                .detach();
            }
            Command::Stop => {
                if let Some((_, copy)) = &copy {
                    copy.stop();
                }
            }
            Command::Forget(drive) => {
                if let Some((_, copy)) = copy.as_ref().filter(|(from, _)| *from == drive) {
                    copy.drive_removed();
                }
            }
        }
    }
}

impl<R, T, A, H, C> Work<R, T, A, C>
where
    R: Fn(Input) + Clone + Send + 'static,
    T: Fn(Report) + Clone + Send + 'static,
    A: Fn() -> H + Clone + Send + 'static,
    C: Fn(&str) -> PathBuf + Clone + Send + 'static,
{
    /// Reports the end of `copy`, which gets a thread of its own: its idle I/O priority does
    /// not slow a game played meanwhile. `failed` stands for it when it cannot start.
    fn copy(
        &self,
        copy: impl FnOnce(&Self) -> Report + Send + 'static,
        failed: impl FnOnce() -> Report,
    ) {
        let work = self.clone();
        let spawned = thread::Builder::new()
            .name("engine copy".into())
            .spawn(move || {
                if let Err(error) = io_priority::set_idle() {
                    warn!(%error, "an engine is copied at the normal I/O priority");
                }
                let awake = (work.stay_awake)();
                let end = copy(&work);
                drop(awake);
                (work.tell)(end);
            });
        if let Err(error) = spawned {
            error!(%error, "cannot start to copy an engine");
            (self.tell)(failed());
        }
    }

    fn progress(&self) -> impl FnMut(u64, u64) {
        let mut throttle = Throttle::new(PROGRESS_INTERVAL);
        move |copied, total| {
            if copied >= total || throttle.ready() {
                (self.tell)(Report::Progress { copied, total });
            }
        }
    }

    fn install(&self, found: &FoundEngine, interrupt: &Interrupt) -> Result<(), Failure> {
        let in_use = self.engines.get();
        self.library
            .install_engine(found, &in_use, interrupt, self.progress())
            .map_err(|end| Failure::of(end, found))?;
        self.engines.reload(&self.library, &self.report);
        Ok(())
    }

    fn supply(
        &self,
        engine: &PlayerEngine,
        files: &[PathBuf],
        interrupt: &Interrupt,
    ) -> EngineFiles {
        let supplied = self
            .library
            .import_engine_files(engine, files, interrupt, self.progress());
        info!(files = supplied.copied, "files imported for an engine");
        supplied
    }

    /// Whether the engine is gone.
    fn remove(&self, id: &str) -> bool {
        self.engines
            .leave_out(Some(id), &self.library, &self.report);
        let removed = self
            .library
            .remove_engine(id, &(self.cache_dir)(id))
            .inspect_err(|error| error!(engine = id, %error, "cannot remove a player engine"));
        self.engines.leave_out(None, &self.library, &self.report);
        removed.is_ok()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::ffi::OsStr;
    use std::fs::{self, File};
    use std::io::Write as _;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use bathynomos_games::Engines;
    use bathynomos_library::{DriveContents, ENGINE_EXTENSION, GameTypes, RECIPE_EXTENSION};
    use futures_util::future::{self, Either};
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use super::*;
    use crate::engines::tests::{MANIFEST, declared, developer_mode, library};
    use crate::importer::Found;
    use crate::importer::Place;
    use crate::state::ScanId;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A drive with an engine that runs a system of its own, after what `found` holds.
    pub(crate) fn with_engine(found: &Found) -> Result<Arc<Found>, Box<dyn std::error::Error>> {
        with_engine_of(found, MANIFEST)
    }

    /// A drive with the engine of `manifest`, after what `found` holds.
    pub(crate) fn with_engine_of(
        found: &Found,
        manifest: &str,
    ) -> Result<Arc<Found>, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("runner").with_extension(ENGINE_EXTENSION);
        write_engine(&path, manifest)?;
        Ok(Arc::new(Found {
            place: found.place,
            scan: found.scan,
            contents: DriveContents {
                engines: scan(dir.path())?.engines,
                ..found.contents.clone()
            },
        }))
    }

    /// A drive that holds nothing but the recipe of that engine, and `runner.bin`, its
    /// download, if `whole`.
    pub(crate) fn with_engine_recipe(
        scanned: ScanId,
        whole: bool,
    ) -> Result<Arc<Found>, Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let recipe = format!(
            "format = 1\nid = \"example-runner\"\nrevision = 1\ntype = \"engine\"\n\
             title = \"Example Runner\"\nversion = \"1.0\"\nlicence = \"MIT\"\n\
             sources = \"https://example.org/runner\"\nbuild = \"official\"\nprocessors = [\"x86_64\", \"aarch64\"]\n\
             [[download]]\nurl = \"https://example.org/runner.bin\"\nsize = 7\n\
             sha256 = \"{}\"\nkind = \"file\"\nname = \"runner\"\nexecutable = true\n",
            "0".repeat(64)
        );
        let path = dir.path().join("runner").with_extension(RECIPE_EXTENSION);
        write_archive(
            &path,
            &[
                (bathynomos_recipe::RECIPE, &recipe, 0o644),
                (bathynomos_games::ENGINE_MANIFEST, MANIFEST, 0o644),
            ],
        )?;
        if whole {
            fs::write(dir.path().join("runner.bin"), "program")?;
        }
        Ok(Arc::new(Found {
            place: Place::Drive(DriveId(1)),
            scan: scanned,
            contents: scan(dir.path())?,
        }))
    }

    /// What the console finds on a drive at `drive`.
    fn scan(drive: &Path) -> Result<DriveContents, Box<dyn std::error::Error>> {
        let console = tempfile::tempdir()?;
        let scanned = library(console.path())?.scan(
            &[drive.to_owned()],
            &GameTypes::default(),
            &Interrupt::new(),
            |_| {},
        )?;
        Ok(scanned.ok_or("interrupted")?)
    }

    fn write_engine(path: &Path, manifest: &str) -> TestResult {
        let files = [
            (bathynomos_games::ENGINE_MANIFEST, manifest, 0o644),
            ("runner", "program", 0o755),
        ];
        write_archive(path, &files)
    }

    fn write_archive(path: &Path, files: &[(&str, &str, u32)]) -> TestResult {
        let mut archive = ZipWriter::new(File::create(path)?);
        for (name, content, mode) in files {
            let options = SimpleFileOptions::default().unix_permissions(*mode);
            archive.start_file(*name, options)?;
            archive.write_all(content.as_bytes())?;
        }
        archive.finish()?;
        Ok(())
    }

    #[test]
    fn an_engine_is_installed_supplied_then_removed() -> TestResult {
        const DRIVE: DriveId = DriveId(1);
        let dir = tempfile::tempdir()?;
        let library = Arc::new(library(dir.path())?);
        let drive = dir.path().join("drive");
        fs::create_dir(&drive)?;
        write_engine(
            &drive.join("runner").with_extension(ENGINE_EXTENSION),
            MANIFEST,
        )?;
        let scanned = library.scan(
            std::slice::from_ref(&drive),
            &GameTypes::default(),
            &Interrupt::new(),
            |_| {},
        )?;
        let found = scanned.ok_or("interrupted")?.engines.pop();
        let found = found.ok_or("no engine was found")?;
        let engine = found
            .engine
            .as_ref()
            .map_err(|reason| format!("{reason:?}"))?;
        let player = engine.player().ok_or("not a player engine")?.clone();
        let cache = dir.path().join("cache");
        fs::create_dir(&cache)?;

        let engines = InUse::load(Engines::default(), developer_mode(), &library);
        // How many times the console was kept awake.
        let holds = Arc::new(AtomicUsize::new(0));
        let (sender, commands) = async_channel::unbounded();
        let (reports, received) = async_channel::unbounded();
        let served = serve(
            Arc::clone(&library),
            engines.clone(),
            commands,
            |_| {},
            move |report| {
                if !matches!(report, Report::Progress { .. }) {
                    // The test may have ended.
                    let _ = reports.try_send(report);
                }
            },
            {
                let holds = Arc::clone(&holds);
                move || {
                    holds.fetch_add(1, Ordering::Relaxed);
                }
            },
            {
                let cache = cache.clone();
                move |_: &str| cache.clone()
            },
        );
        let asked = async |command| -> Result<Report, Box<dyn std::error::Error>> {
            sender.try_send(command)?;
            let limit = async_io::Timer::after(Duration::from_secs(10));
            match future::select(Box::pin(received.recv()), limit).await {
                Either::Left((report, _)) => Ok(report?),
                Either::Right(_) => Err("no answer".into()),
            }
        };
        let steps = async {
            let install = Command::Install {
                drive: DRIVE,
                found: Box::new(found),
            };
            assert_eq!(asked(install).await?, Report::Installed(Ok(())));
            assert_eq!(declared(&engines), ["exa"], "in use at once");

            let needed = drive.join("needed.bin");
            fs::write(&needed, "needed")?;
            fs::create_dir(drive.join("folder"))?;
            fs::write(drive.join(".hidden"), "")?;
            std::os::unix::fs::symlink(&needed, drive.join("link"))?;
            let list = Command::List(ListingId(1), drive.clone());
            let Report::Listed(ListingId(1), Some(DriveFolder { entries, .. })) =
                asked(list).await?
            else {
                return Err("the drive is not read".into());
            };
            let names: Vec<_> = entries.iter().map(|it| it.path.file_name()).collect();
            let expected = ["folder", "needed.bin", "runner.bathynomos-engine"];
            assert_eq!(names, expected.map(|name| Some(OsStr::new(name))));
            assert_eq!((entries[0].folder, entries[1].size), (true, 6));

            let supply = Command::Supply {
                drive: DRIVE,
                engine: Box::new(player.clone()),
                files: vec![needed],
            };
            let supplied = asked(supply).await?;
            assert!(
                matches!(&supplied, Report::Supplied(files) if files.copied == 1),
                "{supplied:?}"
            );
            let supplied = Path::new(player.data_dir()).join("files/needed.bin");
            assert!(supplied.exists());

            let measure = Command::Measure("example-runner".into());
            assert!(
                matches!(asked(measure).await?, Report::Measured { size: Some(size), .. } if size > 0),
                "it is on the storage"
            );

            let held = holds.load(Ordering::Relaxed);
            let remove = Command::Remove("example-runner".into());
            assert_eq!(asked(remove).await?, Report::Removed { gone: true });
            assert_eq!(holds.load(Ordering::Relaxed), held + 1, "kept awake");
            assert!(declared(&engines).is_empty());
            assert!(!supplied.exists() && !cache.exists());
            Ok(())
        };
        async_io::block_on(async {
            match future::select(Box::pin(served), Box::pin(steps)).await {
                Either::Left(_) => Err("no longer serves".into()),
                Either::Right((tested, _)) => tested,
            }
        })
    }
}
