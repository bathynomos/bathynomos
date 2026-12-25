//! Runs the installers of Windows games and the programs of stores, and for
//! recipes downloads and unpacks what they need and prepares the player's files,
//! each in a unit of its own, for the library. An installer that needs the player
//! becomes a transfer, which opens it.

use std::fs;
use std::path::Path;
use std::pin::pin;
use std::time::Duration;

use async_channel::Sender;
use futures_util::future::{self, Either};
use futures_util::stream;
use hearth_games::{
    Engine, Engines, Error, Fetch, Games, Installation, OpenInstaller, Pace, Preparation,
    StoreRequest, SystemId, Unpacking,
};
use hearth_library::{
    Candidate, Carrier, FetchFailed, Fetcher, Hold, InstallerFailed, InstallerRun, InstallerRunner,
    Library, NotInstalled, Place, PreparationFailed, Preparer, Reason, StoreNotRun, StoreQuestion,
    StoreRunner, Transfer, TransferFailure, TransferRequest, UnpackFailed, Unpacker,
};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::state::TransferStopped;

/// Between two looks at whether the import still wants the installer.
const STOP_INTERVAL: Duration = Duration::from_millis(200);

/// The same for a program whose writes are measured each time.
const MEASURE_INTERVAL: Duration = Duration::from_millis(100);

/// Completes once `is_stopped` is true.
async fn once(mut is_stopped: impl FnMut() -> bool, interval: Duration) {
    while !is_stopped() {
        async_io::Timer::after(interval).await;
    }
}

pub struct Fetchers(pub Games);

impl Fetchers {
    fn run(&self, fetch: Fetch<'_>, is_stopped: impl FnMut() -> bool) -> Result<(), FetchFailed> {
        let stopped = once(is_stopped, STOP_INTERVAL);
        async_io::block_on(self.0.fetch(fetch, stopped)).map_err(|error| {
            warn!(%error, url = fetch.url, "a file was not downloaded");
            match error {
                Error::Cancelled => FetchFailed::Stopped,
                Error::Unreachable => FetchFailed::Unreachable,
                Error::NotGiven => FetchFailed::NotGiven,
                _ => FetchFailed::Failed,
            }
        })
    }
}

impl Fetcher for Fetchers {
    fn fetch(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        progress: &mut dyn FnMut(u64),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), FetchFailed> {
        let fetch = Fetch {
            url,
            file,
            limit,
            origin: None,
        };
        self.run(fetch, || {
            // It is not there at first.
            if let Ok(metadata) = fs::metadata(file) {
                progress(metadata.len());
            }
            is_stopped()
        })
    }

    fn fetch_index(
        &self,
        url: &str,
        file: &Path,
        limit: u64,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<String, FetchFailed> {
        let origin = file.with_extension("origin");
        let fetch = Fetch {
            url,
            file,
            limit,
            origin: Some(&origin),
        };
        self.run(fetch, is_stopped)?;
        fs::read_to_string(origin).map_err(|error| {
            warn!(%error, url, "the origin of an index is not known");
            FetchFailed::Failed
        })
    }
}

pub struct Unpackers(pub Games);

impl Unpacker for Unpackers {
    fn unpack(
        &self,
        unpacking: Unpacking<'_>,
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), UnpackFailed> {
        let stopped = once(is_stopped, MEASURE_INTERVAL);
        async_io::block_on(self.0.unpack(unpacking, stopped)).map_err(|error| {
            warn!(%error, "an archive was not unpacked");
            UnpackFailed
        })
    }
}

pub struct Preparers {
    games: Games,
    engine: Engine,
}

impl Preparers {
    /// None when the engine for native programs prepares nothing.
    pub fn new(games: Games, engines: &Engines) -> Option<Self> {
        let engine = engines.for_system(SystemId::Native)?;
        engine.prepares().then(|| Self {
            games,
            engine: engine.clone(),
        })
    }
}

impl Preparer for Preparers {
    fn prepare(
        &self,
        content: &Path,
        content_dir: &Path,
        progress: &mut dyn FnMut(u32),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), PreparationFailed> {
        let preparation = Preparation {
            engine: &self.engine,
            content,
            content_dir,
        };
        let stopped = once(is_stopped, MEASURE_INTERVAL);
        async_io::block_on(self.games.prepare(preparation, progress, stopped)).map_err(|error| {
            warn!(%error, "a program did not prepare the player's files");
            match error {
                Error::PreparationRefused(output) => PreparationFailed::Refused(output),
                _ => PreparationFailed::Failed,
            }
        })
    }
}

pub struct Stores {
    games: Games,
    engine: Engine,
}

impl Stores {
    /// None when the engine for native programs runs no store.
    pub fn new(games: Games, engines: &Engines) -> Option<Self> {
        let engine = engines.for_system(SystemId::Native)?;
        engine.runs_stores().then(|| Self {
            games,
            engine: engine.clone(),
        })
    }
}

impl StoreRunner for Stores {
    fn ask(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreNotRun> {
        let request = StoreRequest {
            engine: &self.engine,
            content: question.content,
            content_dir: question.content_dir,
            state_dir: question.state_dir,
            request_dir: question.request_dir,
            updated: question.updated,
            text: question.text,
        };
        let paces = stream::unfold((), |()| async {
            async_io::Timer::after(MEASURE_INTERVAL).await;
            Some((pace(), ()))
        });
        async_io::block_on(self.games.ask_store(request, answered, paces)).map_err(|error| {
            match error {
                Error::Cancelled => info!("a request to a store was stopped"),
                error => warn!(%error, "the program of a store did not run"),
            }
            StoreNotRun
        })
    }
}

pub struct Installers {
    games: Games,
    engine: Engine,
}

impl Installers {
    /// None when the engine for Windows games installs none.
    pub fn new(games: Games, engines: &Engines) -> Option<Self> {
        let engine = engines.for_system(SystemId::Pc)?;
        engine.installs().then(|| Self {
            games,
            engine: engine.clone(),
        })
    }
}

fn installation<'a>(engine: &'a Engine, run: InstallerRun<'a>) -> Installation<'a> {
    Installation {
        engine,
        kind: run.kind,
        installer: run.installer,
        files: run.files,
        staging_dir: run.staging_dir,
    }
}

fn failed(error: Error) -> InstallerFailed {
    match error {
        Error::Cancelled => {
            info!("an installer was stopped");
            InstallerFailed::Ended
        }
        Error::InstallerAsks => {
            info!("an installer waits for an answer");
            InstallerFailed::Asks
        }
        Error::InstallerFailed => {
            warn!("an installer failed");
            InstallerFailed::Failed
        }
        error => {
            error!(%error, "cannot run an installer");
            InstallerFailed::Ended
        }
    }
}

impl InstallerRunner for Installers {
    fn run(
        &self,
        run: InstallerRun<'_>,
        progress: &mut dyn FnMut(u32),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), InstallerFailed> {
        let stopped = once(is_stopped, STOP_INTERVAL);
        let installation = installation(&self.engine, run);
        async_io::block_on(self.games.install(installation, progress, stopped)).map_err(failed)
    }
}

/// Runs an installer that the player answers, and hands it over once it is open.
pub struct Opener {
    pub games: Games,
    pub engine: Engine,
    pub opened: Sender<OpenInstaller>,
}

impl InstallerRunner for Opener {
    fn run(
        &self,
        run: InstallerRun<'_>,
        _: &mut dyn FnMut(u32),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), InstallerFailed> {
        let answered = async {
            let installation = installation(&self.engine, run);
            let installer = self.games.open_installer(installation).await?;
            // Whoever waited for it may have ended: it is closed as any other.
            let handed = self.opened.send(installer.clone()).await;
            let stopped = async {
                if handed.is_ok() {
                    once(is_stopped, STOP_INTERVAL).await;
                }
            };
            match future::select(pin!(installer.ended()), pin!(stopped)).await {
                Either::Left((ended, _)) => ended,
                Either::Right(((), ended)) => {
                    installer.close().await?;
                    ended.await
                }
            }
        };
        async_io::block_on(answered).map_err(failed)
    }
}

/// Why the transfer of an installer that the player answered stops without its game.
pub fn stopped(end: NotInstalled) -> TransferStopped {
    match end {
        NotInstalled::Interrupted(_) | NotInstalled::Closed => TransferStopped::Closed,
        NotInstalled::Failed(Reason::NotEnoughSpace) => {
            TransferStopped::Failed(TransferFailure::NotEnoughSpace)
        }
        NotInstalled::Failed(Reason::Unreadable | Reason::Damaged) => {
            TransferStopped::Failed(TransferFailure::UnreadableDrive)
        }
        end => {
            warn!(?end, "the installer that the player answered left no game");
            TransferStopped::Failed(TransferFailure::NotInstalled)
        }
    }
}

/// What the transfer of an installer that needs the player asks for, as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Subject {
    /// The name of its file.
    installer: String,
    /// Bytes of all its files.
    size: u64,
}

impl Subject {
    /// None for any other transfer.
    pub fn of(transfer: &Transfer) -> Option<Self> {
        serde_json::from_str(&transfer.subject).ok()
    }

    fn of_candidate(candidate: &Candidate) -> Self {
        Self {
            installer: candidate.file_name().file,
            size: candidate.size(),
        }
    }

    pub fn is_of(&self, candidate: &Candidate) -> bool {
        *self == Self::of_candidate(candidate)
    }
}

/// Puts the installer `candidate` of the drive `drive`, whose game goes to `place`, in the
/// transfers, held back until the player opens it. One that is there already keeps its place.
pub fn hold(
    library: &Library,
    candidate: &Candidate,
    hold: Hold,
    drive: &str,
    place: Place,
) -> Result<Option<Transfer>, hearth_library::Error> {
    let subject = Subject::of_candidate(candidate);
    let transfers = library.transfers()?;
    let there = transfers
        .into_iter()
        .find(|transfer| Subject::of(transfer).as_ref() == Some(&subject));
    if let Some(there) = there {
        library.record_transfer(there.id, there.carrier, Some(hold))?;
        return library.transfer(there.id);
    }
    let request = TransferRequest {
        title: candidate.title().to_owned(),
        cover: candidate.read_cover(),
        origin: drive.to_owned(),
        subject: serde_json::to_string(&subject)
            .map_err(|error| hearth_library::Error::Io(error.into()))?,
        carrier: Carrier::Drive,
        resumable: false,
        place,
        size: candidate.size(),
        // It is known, and checked, once the installer opens.
        room: 0,
        hold: Some(hold),
    };
    library.add_transfer(&request, &[])
}

#[cfg(test)]
pub(crate) mod tests {
    use hearth_library::Candidate;

    use super::Subject;

    /// What the transfer of the installer `candidate` asks for.
    pub(crate) fn subject(candidate: &Candidate) -> String {
        serde_json::to_string(&Subject::of_candidate(candidate)).unwrap_or_default()
    }
}
