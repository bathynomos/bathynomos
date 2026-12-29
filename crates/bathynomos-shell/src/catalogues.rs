//! Serves the pages of the catalogues, off the UI thread: asks their servers, keeps
//! those that the player adds and downloads the recipes chosen
//! ([ADR 0053](../../../docs/adr/0053-catalogues-for-every-player.md)).

use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_games::PlayerEngineDirs;
use bathynomos_library::{
    Answer, Catalogue, CatalogueAddress, CatalogueError, Catalogues, DriveContents, FetchFailed,
    Fetcher, FoundEngine, Interrupt, RecipeFileError,
};
use bathynomos_recipe::{Listed, ListedEngine, RecipeError};
use tracing::{error, info, warn};

use crate::importer::{Finds, Found, Place};
use crate::state::{Input, ScanId};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    /// Reads those that the console has.
    Read,
    /// Asks the server at an address, for the player to add its catalogue or not.
    Ask(CatalogueAddress),
    /// The player no longer waits for the answer.
    StopAsking,
    /// With what its server answered, if it was asked.
    Add(CatalogueAddress, Option<Arc<Answer>>),
    /// Asks the server of a catalogue whether it offers something else.
    Renew(CatalogueAddress),
    Remove(CatalogueAddress),
    /// Brings the recipe of a program that a catalogue offers, found as the scan `scan`.
    Open {
        address: CatalogueAddress,
        listed: Listed,
        scan: ScanId,
    },
    /// The same for an engine.
    OpenEngine {
        address: CatalogueAddress,
        listed: ListedEngine,
        scan: ScanId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// The catalogues that the console now has.
    All(Vec<Catalogue>),
    /// One that the player added or removed was, or could not be. [`Report::All`] follows.
    Changed,
    Answered(CatalogueAddress, Result<Arc<Answer>, NoCatalogue>),
    /// The server of a catalogue of the console answered. [`Report::All`] follows if it offers
    /// something else.
    Renewed(CatalogueAddress),
    /// What a catalogue of the console offers stays as it was.
    NotRenewed(CatalogueAddress, NoCatalogue),
    /// The console could not keep a catalogue that the player added.
    NotAdded,
    /// The recipe asked for as `scan`.
    Opened(ScanId, Result<Arc<Found>, NoRecipe>),
    OpenedEngine(ScanId, Result<Box<FoundEngine>, NoRecipe>),
}

/// Why there is no catalogue at an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoCatalogue {
    /// The server does not answer.
    Unanswered,
    /// It has none, or one that cannot be read.
    Missing,
    /// It passes itself off as BathynomOS's.
    NotBathynomos,
    NeedsNewerBathynomos,
    /// The console could not download it.
    NotDownloaded,
}

impl NoCatalogue {
    fn of(error: &CatalogueError) -> Self {
        match error {
            CatalogueError::NotBathynomos(_) => Self::NotBathynomos,
            CatalogueError::Index(RecipeError::NewerFormat(_)) => Self::NeedsNewerBathynomos,
            CatalogueError::Fetch(FetchFailed::NotGiven)
            | CatalogueError::Index(_)
            | CatalogueError::Text
            | CatalogueError::Recipe(_)
            | CatalogueError::OtherRecipe => Self::Missing,
            CatalogueError::Fetch(FetchFailed::Unreachable) => Self::Unanswered,
            CatalogueError::Fetch(FetchFailed::Stopped | FetchFailed::Failed)
            | CatalogueError::Io(_) => Self::NotDownloaded,
        }
    }
}

/// Why the recipe of a catalogue does not come.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoRecipe {
    Unanswered,
    /// The server does not have it, or has another in its place.
    NotGiven,
    NeedsNewerBathynomos,
    /// The console could not download it.
    NotDownloaded,
}

impl NoRecipe {
    fn of(error: &CatalogueError) -> Self {
        match error {
            CatalogueError::Fetch(FetchFailed::Unreachable) => Self::Unanswered,
            CatalogueError::Recipe(RecipeFileError::Recipe(RecipeError::NewerFormat(_))) => {
                Self::NeedsNewerBathynomos
            }
            CatalogueError::Fetch(FetchFailed::Stopped | FetchFailed::Failed)
            | CatalogueError::Io(_) => Self::NotDownloaded,
            CatalogueError::Fetch(FetchFailed::NotGiven)
            | CatalogueError::Recipe(_)
            | CatalogueError::OtherRecipe
            | CatalogueError::Index(_)
            | CatalogueError::Text
            | CatalogueError::NotBathynomos(_) => Self::NotGiven,
        }
    }
}

/// Serves commands until the channel closes. A console that cannot keep catalogues, without
/// `catalogues`, has none and says so.
pub async fn serve<R>(
    catalogues: Option<Catalogues>,
    fetcher: impl Fetcher + 'static,
    finds: Finds,
    engine_dirs: PlayerEngineDirs,
    commands: async_channel::Receiver<Command>,
    report: R,
) where
    R: Fn(Input) + Clone + Send + 'static,
{
    let Some(catalogues) = catalogues else {
        while let Ok(command) = commands.recv().await {
            for told in refusal(command) {
                report(Input::Catalogue(told));
            }
        }
        return;
    };
    let shelf = Arc::new(Shelf {
        catalogues,
        fetcher,
        finds,
        engine_dirs,
        renewing: Mutex::default(),
        last: Mutex::new(()),
    });
    let mut asking = Arc::new(Interrupt::new());
    let mut opening = Arc::new(Interrupt::new());
    while let Ok(command) = commands.recv().await {
        // The player waits for the last answer and the last recipe alone.
        let last = match command {
            Command::Ask(_) | Command::StopAsking => &mut asking,
            Command::Open { .. } | Command::OpenEngine { .. } => &mut opening,
            _ => &mut Arc::new(Interrupt::new()),
        };
        last.stop();
        *last = Arc::new(Interrupt::new());
        let (shelf, report, interrupt) = (Arc::clone(&shelf), report.clone(), Arc::clone(last));
        blocking::unblock(move || {
            shelf.execute(command, &interrupt, &|told| report(Input::Catalogue(told)));
        })
        .detach();
    }
}

/// What a console that cannot keep catalogues answers.
fn refusal(command: Command) -> Vec<Report> {
    match command {
        Command::Ask(address) => {
            vec![Report::Answered(address, Err(NoCatalogue::NotDownloaded))]
        }
        Command::Add(..) => vec![Report::NotAdded, Report::Changed, Report::All(Vec::new())],
        Command::Open { scan, .. } => vec![Report::Opened(scan, Err(NoRecipe::NotDownloaded))],
        Command::OpenEngine { scan, .. } => {
            vec![Report::OpenedEngine(scan, Err(NoRecipe::NotDownloaded))]
        }
        Command::Read | Command::StopAsking | Command::Renew(_) | Command::Remove(_) => Vec::new(),
    }
}

struct Shelf<F> {
    catalogues: Catalogues,
    fetcher: F,
    finds: Finds,
    /// Where the engines of the player are.
    engine_dirs: PlayerEngineDirs,
    /// The catalogues whose servers are asked, once at a time each, with whether they were to
    /// be asked again meanwhile.
    renewing: Mutex<BTreeMap<CatalogueAddress, bool>>,
    /// Held so that the last catalogues reported are the last ones read.
    last: Mutex<()>,
}

impl<F: Fetcher> Shelf<F> {
    fn execute(&self, command: Command, interrupt: &Interrupt, report: &dyn Fn(Report)) {
        let is_the_players = matches!(command, Command::Add(..) | Command::Remove(_));
        let changed = match command {
            Command::Read => Ok(true),
            Command::StopAsking => Ok(false),
            Command::Ask(address) => {
                let answer = self.ask(&address, interrupt);
                if !interrupt.is_stopped() {
                    report(Report::Answered(address, answer));
                }
                Ok(false)
            }
            Command::Add(address, answer) => {
                let added = self.catalogues.add(&address, answer.as_deref());
                if added.is_err() {
                    report(Report::NotAdded);
                }
                added.map(|()| true)
            }
            Command::Renew(address) => {
                let mut renewing = self.renewing();
                if let Some(is_asked_again) = renewing.get_mut(&address) {
                    *is_asked_again = true;
                    return;
                }
                renewing.insert(address.clone(), false);
                drop(renewing);
                self.renew(&address, report)
            }
            Command::Remove(address) => self.catalogues.remove(&address).map(|()| true),
            Command::Open {
                address,
                listed,
                scan,
            } => {
                let opened = self.open(&address, &listed, scan, interrupt);
                report(Report::Opened(scan, opened));
                Ok(false)
            }
            Command::OpenEngine {
                address,
                listed,
                scan,
            } => {
                let opened = self.open_engine(&address, &listed, interrupt);
                report(Report::OpenedEngine(scan, opened));
                Ok(false)
            }
        };
        match changed {
            Ok(false) => {}
            Ok(true) => self.report_all(is_the_players, report),
            Err(error) => {
                error!(%error, "cannot change the catalogues");
                self.report_all(is_the_players, report);
            }
        }
    }

    fn renewing(&self) -> MutexGuard<'_, BTreeMap<CatalogueAddress, bool>> {
        (self.renewing.lock()).unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the catalogue now offers something else. A server that failed is asked once more
    /// when the player, or a network that came back, asked for it meanwhile.
    fn renew(&self, address: &CatalogueAddress, report: &dyn Fn(Report)) -> io::Result<bool> {
        let answer = loop {
            let answer = (self.catalogues).ask(address, &self.fetcher, &|| false);
            let mut renewing = self.renewing();
            if answer.is_ok() || renewing.get(address) != Some(&true) {
                renewing.remove(address);
                break answer;
            }
            renewing.insert(address.clone(), false);
        };
        match answer {
            Ok(answer) => {
                let taken = self.catalogues.take(address, &answer);
                report(match &taken {
                    Ok(_) => Report::Renewed(address.clone()),
                    Err(_) => Report::NotRenewed(address.clone(), NoCatalogue::NotDownloaded),
                });
                taken
            }
            Err(error) => {
                warn!(%address, %error, "a catalogue stays as it was");
                let why = NoCatalogue::of(&error);
                report(Report::NotRenewed(address.clone(), why));
                Ok(false)
            }
        }
    }

    fn report_all(&self, has_changed: bool, report: &dyn Fn(Report)) {
        let _last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        if has_changed {
            report(Report::Changed);
        }
        match self.catalogues.all() {
            Ok(catalogues) => report(Report::All(catalogues)),
            Err(error) => error!(%error, "cannot read the catalogues"),
        }
    }

    fn ask(
        &self,
        address: &CatalogueAddress,
        asking: &Interrupt,
    ) -> Result<Arc<Answer>, NoCatalogue> {
        let answer = (self.catalogues).ask(address, &self.fetcher, &|| asking.is_stopped());
        let answer = answer.inspect(|_| info!(%address, "a catalogue is offered"));
        answer.map(Arc::new).map_err(|error| {
            warn!(%address, %error, "no catalogue");
            NoCatalogue::of(&error)
        })
    }

    fn open(
        &self,
        address: &CatalogueAddress,
        listed: &Listed,
        scan: ScanId,
        opening: &Interrupt,
    ) -> Result<Arc<Found>, NoRecipe> {
        let is_stopped = || opening.is_stopped();
        let recipe = (self.catalogues).recipe(address, listed, &self.fetcher, &is_stopped);
        let recipe = recipe.map_err(|error| {
            warn!(%address, id = listed.id, %error, "no recipe");
            NoRecipe::of(&error)
        })?;
        let found = Arc::new(Found {
            place: Place::Catalogue,
            scan,
            contents: DriveContents {
                recipes: vec![recipe],
                ..DriveContents::default()
            },
        });
        self.finds.keep(&found);
        info!(%address, id = listed.id, "a catalogue gave a recipe");
        Ok(found)
    }

    fn open_engine(
        &self,
        address: &CatalogueAddress,
        listed: &ListedEngine,
        opening: &Interrupt,
    ) -> Result<Box<FoundEngine>, NoRecipe> {
        let is_stopped = || opening.is_stopped();
        let dirs = &self.engine_dirs;
        let engine = (self.catalogues).engine(address, listed, dirs, &self.fetcher, &is_stopped);
        let engine = engine.map_err(|error| {
            warn!(%address, id = listed.id, %error, "no recipe");
            NoRecipe::of(&error)
        })?;
        info!(%address, id = listed.id, "a catalogue gave the recipe of an engine");
        Ok(Box::new(engine))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Stands for a server that cannot be reached, and says so when told to.
    struct Lost {
        asked: mpsc::Sender<()>,
        go_on: Mutex<mpsc::Receiver<()>>,
    }

    impl Fetcher for Lost {
        fn fetch(
            &self,
            _url: &str,
            _file: &Path,
            _limit: u64,
            _progress: &mut dyn FnMut(u64),
            _is_stopped: &dyn Fn() -> bool,
        ) -> Result<(), FetchFailed> {
            let go_on = self.go_on.lock().map_err(|_| FetchFailed::Failed)?;
            self.asked.send(()).map_err(|_| FetchFailed::Failed)?;
            go_on.recv().map_err(|_| FetchFailed::Failed)?;
            Err(FetchFailed::Unreachable)
        }
    }

    #[test]
    fn a_console_that_cannot_keep_a_catalogue_says_so() -> TestResult {
        let address = CatalogueAddress::parse("example.org").ok_or("no address")?;
        let none = Err(NoCatalogue::NotDownloaded);
        assert_eq!(
            refusal(Command::Ask(address.clone())),
            [Report::Answered(address.clone(), none)]
        );
        assert_eq!(
            refusal(Command::Add(address, None)),
            [Report::NotAdded, Report::Changed, Report::All(Vec::new())]
        );
        Ok(())
    }

    #[test]
    fn a_catalogue_asked_again_while_its_server_fails_is_asked_once_more() -> TestResult {
        let dir = tempfile::tempdir()?;
        let (asked, asks) = mpsc::channel();
        let (go_on, goes_on) = mpsc::channel();
        let shelf = Shelf {
            catalogues: Catalogues::open(dir.path())?,
            fetcher: Lost {
                asked,
                go_on: Mutex::new(goes_on),
            },
            finds: Finds::default(),
            engine_dirs: PlayerEngineDirs {
                engines: dir.path().join("engines"),
                data: dir.path().join("engine-data"),
            },
            renewing: Mutex::default(),
            last: Mutex::new(()),
        };
        let address = CatalogueAddress::parse("example.org").ok_or("no address")?;
        let renew = || {
            let told = Mutex::new(Vec::new());
            let report = |report| {
                let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                told.push(report);
            };
            let command = Command::Renew(address.clone());
            shelf.execute(command, &Interrupt::new(), &report);
            told.into_inner().unwrap_or_else(PoisonError::into_inner)
        };
        let failed = [Report::NotRenewed(address.clone(), NoCatalogue::Unanswered)];
        thread::scope(|scope| {
            let first = scope.spawn(renew);
            asks.recv()?;
            assert_eq!(renew(), []);
            go_on.send(())?;
            asks.recv()?;
            go_on.send(())?;
            assert_eq!(first.join().map_err(|_| "panicked")?, failed);

            go_on.send(())?;
            assert_eq!(renew(), failed);
            asks.recv()?;
            assert!(asks.try_recv().is_err(), "once each time");
            Ok(())
        })
    }
}
