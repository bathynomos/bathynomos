//! Runs the installers of Windows games and the programs of stores, and for
//! recipes downloads and unpacks what they need and prepares the player's files,
//! each in a unit of its own, for the library.

use std::fs;
use std::path::Path;
use std::time::Duration;

use futures_util::stream;
use hearth_games::{
    Engine, Engines, Error, Fetch, Games, Installation, Pace, Preparation, StoreRequest, SystemId,
    Unpacking,
};
use hearth_library::{
    FetchFailed, Fetcher, InstallerFailed, InstallerRun, InstallerRunner, PreparationFailed,
    Preparer, StoreNotRun, StoreQuestion, StoreRunner, UnpackFailed, Unpacker,
};
use tracing::{error, info, warn};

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

impl InstallerRunner for Installers {
    fn run(
        &self,
        run: InstallerRun<'_>,
        progress: &mut dyn FnMut(u32),
        is_stopped: &dyn Fn() -> bool,
    ) -> Result<(), InstallerFailed> {
        let installation = Installation {
            engine: &self.engine,
            kind: run.kind,
            installer: run.installer,
            files: run.files,
            staging_dir: run.staging_dir,
        };
        let stopped = once(is_stopped, STOP_INTERVAL);
        let installed = async_io::block_on(self.games.install(installation, progress, stopped));
        installed.map_err(|error| {
            match error {
                Error::Cancelled => info!("an installer was stopped"),
                Error::InstallerRefused => warn!("an installer failed, or asked for something"),
                error => error!(%error, "cannot run an installer"),
            }
            InstallerFailed
        })
    }
}
