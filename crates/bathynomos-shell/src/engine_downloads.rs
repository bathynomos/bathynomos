//! Brings the engines that catalogues offer: the transfer that downloads one, and its
//! installation, once the transfer has its turn
//! ([ADR 0053](../../../docs/adr/0053-catalogues-for-every-player.md)).

use std::sync::Arc;

use bathynomos_games::{Engine, Engines};
use bathynomos_library::{
    Carrier, CatalogueAddress, Error, FoundEngine, Game, Interrupt, Library, NotInstalled, Place,
    Reason, RecipeOrigin, Transfer, TransferFailure, TransferRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use crate::engines::InUse;
use crate::player_engines::Failure;
use crate::recipes::{failure_of, not_downloaded, received};
use crate::state::{Input, TransferStep, TransferStopped};
use crate::transfers::Origin;

/// What the transfer of an engine asks for, as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Subject {
    /// The id of the engine.
    pub engine: String,
    /// The SHA-256 of its recipe file.
    pub digest: [u8; 32],
    pub origin: RecipeOrigin,
}

impl Subject {
    /// None for a transfer that brings no engine.
    pub fn of(transfer: &Transfer) -> Option<Self> {
        serde_json::from_str(&transfer.subject).ok()
    }
}

/// Asks for the transfer that downloads `found`, an engine of the catalogue at `address`,
/// whose name is `catalogue`, beside `engines`, those of the image.
pub fn ask(
    library: &Library,
    engines: &Engines,
    found: &FoundEngine,
    address: CatalogueAddress,
    catalogue: String,
) -> Result<Transfer, Failure> {
    let id = found.engine.as_ref().map(Engine::id);
    if id.is_ok_and(|id| engines.has_engine(id)) {
        return Err(Failure::Refused(Reason::NotRecognised));
    }
    match request(library, found, address, catalogue) {
        Ok(Some(transfer)) => Ok(transfer),
        Ok(None) => Err(Failure::Refused(Reason::NotEnoughSpace)),
        Err(end) => Err(Failure::of(end, found)),
    }
}

/// None when the engine does not fit.
fn request(
    library: &Library,
    found: &FoundEngine,
    address: CatalogueAddress,
    catalogue: String,
) -> Result<Option<Transfer>, NotInstalled> {
    let (Ok(engine), Some(recipe)) = (&found.engine, &found.recipe) else {
        return Err(NotInstalled::Failed(Reason::NotRecognised));
    };
    // One that was held back gives way.
    let transfers = library.transfers()?;
    let before: Vec<_> = transfers
        .iter()
        .filter(|before| before.hold.is_some())
        .filter(|before| Subject::of(before).is_some_and(|before| before.engine == engine.id()))
        .map(|before| before.id)
        .collect();
    let subject = Subject {
        engine: engine.id().to_owned(),
        digest: recipe.digest,
        origin: RecipeOrigin::Catalogue(address),
    };
    let sizes = found.download_sizes();
    let request = TransferRequest {
        title: recipe.recipe.title.clone(),
        cover: None,
        origin: catalogue,
        subject: serde_json::to_string(&subject).map_err(|error| Error::Io(error.into()))?,
        carrier: Carrier::Network,
        resumable: true,
        place: Place::Console,
        size: sizes.copied,
        room: sizes.room,
        hold: None,
    };
    library.add_engine_download(&request, &before, found)
}

/// Downloads the engines that the player asked for, and has another origin bring the rest.
pub struct EngineDownloads<O, R> {
    library: Arc<Library>,
    engines: InUse,
    /// Takes what the engines in use run, each time they change.
    report: R,
    others: O,
}

impl<O, R: Fn(Input) + Clone + Send + 'static> EngineDownloads<O, R> {
    pub fn new(library: Arc<Library>, engines: InUse, report: R, others: O) -> Self {
        Self {
            library,
            engines,
            report,
            others,
        }
    }

    /// Installs the engine as one of a drive is. An earlier run may have installed it already,
    /// and was cut before it could tell.
    fn download(
        &self,
        transfer: &Transfer,
        subject: &Subject,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<(), NotInstalled> {
        let library = &self.library;
        let mut found = library.kept_engine(transfer)?;
        if !(found.recipe.as_ref()).is_some_and(|recipe| recipe.digest == subject.digest) {
            return Err(NotInstalled::Failed(Reason::Damaged));
        }
        let progress = |bytes| tell(received(transfer, bytes));
        library.download_engine(transfer, &mut found, interrupt, progress)?;
        tell(TransferStep::Installing);
        let in_use = self.engines.get();
        library.install_engine(&found, &in_use, interrupt, |_, _| {})?;
        self.engines.reload(library, &self.report);
        info!(engine = subject.engine, "a catalogue gave an engine");
        Ok(())
    }
}

impl<O, R> Origin for EngineDownloads<O, R>
where
    O: Origin,
    R: Fn(Input) + Clone + Send + Sync + 'static,
{
    fn bring(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Option<Game>, TransferStopped> {
        let Some(subject) = Subject::of(transfer) else {
            return self.others.bring(transfer, interrupt, tell);
        };
        let brought = self.download(transfer, &subject, interrupt, tell);
        brought.map(|()| None).map_err(|end| {
            warn!(id = %transfer.id.number(), ?end, "an engine is not installed");
            match end {
                NotInstalled::NotDownloaded(failed) => not_downloaded(failed),
                NotInstalled::TakesGamesOf(_) => {
                    TransferStopped::Failed(TransferFailure::SameGames)
                }
                NotInstalled::Failed(reason) => TransferStopped::Failed(failure_of(reason)),
                _ => TransferStopped::Failed(TransferFailure::CannotPrepare),
            }
        })
    }
}
