//! Installs the programs of the recipes on the USB drives and of BathynomOS's own
//! apps: what the console has for one, the transfer that asks for it, and the
//! installation, once the transfer has its turn
//! ([ADR 0041](../../../docs/adr/0041-recipes.md)).

use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

use bathynomos_library::{
    Carrier, DriveContents, Error, FetchFailed, FoundRecipe, Game, InstallProgress, Interrupt,
    Interruption, Library, Need, NotInstalled, Place as GamesPlace, Prospect, Reason, RecipeOrigin,
    Transfer, TransferFailure, TransferId, TransferProgress, TransferRequest,
};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};

use crate::importer::{Finds, Found, Place};
use crate::state::{Input, ScanId, TransferStep, TransferStopped};
use crate::transfers::Origin;

/// A recipe that a scan found.
#[derive(Debug, Clone)]
pub struct Find {
    pub found: Arc<Found>,
    /// Its position among the recipes found.
    pub position: usize,
}

impl Find {
    pub fn recipe(&self) -> Option<&FoundRecipe> {
        self.found.contents.recipes.get(self.position)
    }
}

impl PartialEq for Find {
    fn eq(&self, other: &Self) -> bool {
        (self.found.scan, self.position) == (other.found.scan, other.position)
    }
}

impl Eq for Find {}

impl Hash for Find {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.found.scan, self.position).hash(state);
    }
}

/// A look at what the console has for a recipe.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Look {
    pub find: Find,
    /// Where its program is to go.
    pub place: GamesPlace,
    /// It tells its answer from that of an earlier one, which may come later.
    pub number: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Command {
    Look(Look),
    /// Asks for the transfer that installs its program.
    Ask {
        find: Find,
        /// What the player supplies, by the ids of the recipe.
        files: BTreeMap<String, PathBuf>,
        title: String,
        /// The label of the drive, empty without one, or who offers the recipe.
        origin: String,
        /// Where new programs go.
        place: GamesPlace,
    },
    /// Reads the recipe that was kept for a transfer, found as the scan `scan`.
    ReadKept {
        transfer: Transfer,
        subject: Subject,
        scan: ScanId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Report {
    /// What the console has for the recipe; none when it cannot be read.
    Prospect(Look, Option<Prospect>),
    NotAsked(Find, NotAsked),
    /// The recipe that was asked for as this scan; none when it cannot be read.
    Kept(ScanId, Option<Find>),
    /// Its program refused the files of the player, and said why.
    Refused(TransferId, String),
}

/// Why a program cannot be asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAsked {
    NoRoom,
    /// The drive or the storage cannot be read, or a file has gone.
    Unreadable,
}

/// An installed version of a program.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Version {
    pub revision: u64,
    /// When it was installed, which tells it from the same revision with other files.
    pub added: SystemTime,
}

/// What the transfer of a program asks for, as the library keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Subject {
    /// The id of the recipe.
    pub id: String,
    pub revision: u64,
    /// The SHA-256 of the recipe file.
    pub digest: [u8; 32],
    pub origin: RecipeOrigin,
    /// What the player supplies.
    pub files: BTreeMap<String, PathBuf>,
    /// How much of what it needs its drive had, as [`FoundRecipe::brings`] counts it.
    pub brought: usize,
    /// The version that was installed when it was asked for.
    pub replaces: Option<Version>,
}

impl Subject {
    /// None for a transfer that installs no program.
    pub fn of(transfer: &Transfer) -> Option<Self> {
        serde_json::from_str(&transfer.subject).ok()
    }

    /// `found`, which is its recipe, from where the player asked for it and not from what
    /// carries it.
    pub fn asked_from(&self, found: FoundRecipe) -> FoundRecipe {
        FoundRecipe {
            origin: self.origin.clone(),
            ..found
        }
    }

    pub fn is_in(&self, found: &FoundRecipe) -> bool {
        found.digest == self.digest
    }

    /// Whether a drive has its recipe with as much of what it needs as the one it was asked
    /// from.
    pub fn is_whole_in(&self, found: &FoundRecipe) -> bool {
        self.is_in(found) && found.brings(&self.files) >= self.brought
    }
}

/// Serves commands until the channel closes.
pub async fn serve<R>(
    library: Arc<Library>,
    finds: Finds,
    commands: async_channel::Receiver<Command>,
    report: R,
) where
    R: Fn(Input) + Clone + Send + 'static,
{
    let mut looking = Arc::new(Interrupt::new());
    while let Ok(command) = commands.recv().await {
        if let Command::Look(_) = command {
            // The page waits for the last look alone.
            looking.stop();
            looking = Arc::new(Interrupt::new());
        }
        let (library, finds, report) = (Arc::clone(&library), finds.clone(), report.clone());
        let interrupt = Arc::clone(&looking);
        blocking::unblock(move || {
            if let Some(answer) = answer(&library, &finds, command, &interrupt) {
                report(answer);
            }
        })
        .detach();
    }
}

/// None for a look that `interrupt` stopped.
fn answer(
    library: &Library,
    finds: &Finds,
    command: Command,
    interrupt: &Interrupt,
) -> Option<Input> {
    Some(match command {
        Command::Look(look) => {
            // A drive that has the recipe has the files too.
            let mounts = match look.find.found.place {
                Place::Drive(_) => Vec::new(),
                Place::BathynomosApps | Place::Catalogue | Place::Transfer => finds.mounts(),
            };
            let found = look.find.recipe();
            let prospect =
                found.map(|found| library.prospect(&found.recipe, look.place, &mounts, interrupt));
            let prospect = match prospect {
                Some(Ok(None)) => return None,
                Some(Ok(prospect)) => prospect,
                Some(Err(error)) => {
                    error!(%error, "cannot read what the console has");
                    None
                }
                None => None,
            };
            Input::Recipe(Report::Prospect(look, prospect))
        }
        Command::Ask {
            find,
            files,
            title,
            origin,
            place,
        } => match ask(library, &find, files, title, origin, place) {
            Ok(Some(transfer)) => Input::TransferAdded(transfer),
            Ok(None) => Input::Recipe(Report::NotAsked(find, NotAsked::NoRoom)),
            Err(error) => {
                error!(?error, "cannot ask for a program");
                Input::Recipe(Report::NotAsked(find, NotAsked::Unreadable))
            }
        },
        Command::ReadKept {
            transfer,
            subject,
            scan,
        } => {
            let kept = library.kept_recipe(&transfer);
            let kept = kept.inspect_err(|error| warn!(?error, "no recipe is kept for a transfer"));
            let find = kept.ok().map(|kept| {
                let found = Arc::new(kept_as(scan, subject.asked_from(kept)));
                finds.keep(&found);
                Find { found, position: 0 }
            });
            Input::Recipe(Report::Kept(scan, find))
        }
    })
}

/// The recipe of a transfer, as if it was just found.
fn kept_as(scan: ScanId, recipe: FoundRecipe) -> Found {
    Found {
        place: Place::Transfer,
        scan,
        contents: DriveContents {
            recipes: vec![recipe],
            ..DriveContents::default()
        },
    }
}

/// None when the program does not fit.
fn ask(
    library: &Library,
    find: &Find,
    files: BTreeMap<String, PathBuf>,
    title: String,
    origin: String,
    place: GamesPlace,
) -> Result<Option<Transfer>, NotInstalled> {
    let found = find
        .recipe()
        .ok_or(NotInstalled::Failed(Reason::Unreadable))?;
    let (place, sizes) = library.install_sizes(&found.recipe, &files, place)?;
    let installed = library.installed_program(&found.recipe.id)?;
    // Those that the player held back, or that need them, give way.
    let transfers = library.transfers()?;
    let before: Vec<_> = transfers
        .iter()
        .filter(|before| before.hold.is_some())
        .filter(|before| Subject::of(before).is_some_and(|before| before.id == found.recipe.id))
        .map(|before| before.id)
        .collect();
    let is_from_a_drive = files.values().any(|path| !library.is_ours(path));
    let subject = Subject {
        id: found.recipe.id.clone(),
        revision: found.recipe.revision,
        digest: found.digest,
        brought: found.brings(&files),
        origin: found.origin.clone(),
        files,
        replaces: installed.map(|(game, revision)| Version {
            revision,
            added: game.added,
        }),
    };
    let is_downloaded = match find.found.place {
        Place::Drive(_) => false,
        Place::BathynomosApps | Place::Catalogue | Place::Transfer => true,
    };
    let request = TransferRequest {
        title,
        cover: found.read_cover(),
        origin,
        subject: serde_json::to_string(&subject).map_err(|error| Error::Io(error.into()))?,
        // The player's files are copied before anything is downloaded.
        carrier: match is_downloaded && !is_from_a_drive {
            true => Carrier::Network,
            false => Carrier::Drive,
        },
        resumable: is_downloaded,
        place,
        size: sizes.copied,
        room: sizes.room,
        hold: None,
    };
    match is_downloaded {
        true => library.add_download(&request, &before, found),
        false => Ok(library.add_transfer(&request, &before)?),
    }
}

/// Installs programs from the recipes of the connected drives and over the network.
pub struct Recipes<R> {
    library: Arc<Library>,
    finds: Finds,
    report: R,
}

impl<R: Fn(Input)> Recipes<R> {
    pub fn new(library: Arc<Library>, finds: Finds, report: R) -> Self {
        Self {
            library,
            finds,
            report,
        }
    }

    /// What an earlier run installed for `subject`, which was cut before it could tell.
    fn brought(&self, subject: &Subject) -> Option<Game> {
        let installed = self.library.installed_program(&subject.id);
        let (game, revision) = installed
            .inspect_err(|error| error!(%error, "cannot read what the console has"))
            .ok()??;
        let added = game.added;
        let is_new = subject.replaces != Some(Version { revision, added });
        (is_new && revision == subject.revision).then_some(game)
    }

    fn is_away(&self, place: GamesPlace) -> bool {
        matches!(self.library.free_space(place), Ok(None))
    }

    fn bring_from_a_drive(
        &self,
        transfer: &Transfer,
        subject: &Subject,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Game, TransferStopped> {
        let Some((scan, found)) = self.finds.recipe(subject) else {
            return Err(TransferStopped::OriginGone);
        };
        self.install(transfer, &subject.files, &found, interrupt, tell)
            .map_err(|end| self.end(transfer, Some(scan), end))
    }

    /// Copies the player's files from their drives; the network brings what is left.
    fn copy_files(
        &self,
        transfer: &Transfer,
        subject: &Subject,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> TransferStopped {
        let library = &self.library;
        let mut scan = None;
        for path in subject.files.values().filter(|path| !library.is_ours(path)) {
            scan = self.finds.drive_with(path);
            if scan.is_none() {
                return TransferStopped::Needs(Need::Drive);
            }
        }
        let progress = |bytes| tell(received(transfer, bytes));
        let copied = library.kept_recipe(transfer).and_then(|kept| {
            library.keep_supplied(transfer, &kept.recipe, &subject.files, interrupt, progress)
        });
        match copied {
            Ok(()) => TransferStopped::Carrier(Carrier::Network),
            Err(end) => self.end(transfer, scan, end),
        }
    }

    /// Installs the program from what a drive has, with the player's `files`.
    fn install(
        &self,
        transfer: &Transfer,
        files: &BTreeMap<String, PathBuf>,
        found: &FoundRecipe,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Game, NotInstalled> {
        let tell = |progress| match progress {
            InstallProgress::Copying { copied, .. } => tell(received(transfer, copied)),
            InstallProgress::Assembling => tell(TransferStep::Installing),
            InstallProgress::Preparing(_) => {}
        };
        self.library
            .install_program(found, files, transfer.place, interrupt, tell)
    }

    fn bring_from_a_network(
        &self,
        transfer: &Transfer,
        subject: &Subject,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Game, TransferStopped> {
        let files = self.library.kept_supplied(transfer, &subject.files);
        let files = files.map_err(|end| self.end(transfer, None, end))?;
        let files = files.ok_or(TransferStopped::Carrier(Carrier::Drive))?;
        // A drive that has everything is faster, and needs no network.
        let on_a_drive = self.finds.recipe(subject).filter(|(_, found)| {
            let mut downloads = found.parts.downloads.iter();
            downloads.all(|files| !files.is_empty())
        });
        if let Some((_, found)) = on_a_drive {
            let end = match self.install(transfer, &files, &found, interrupt, tell) {
                Ok(game) => return Ok(game),
                Err(end) => end,
            };
            // What the drive gave does not stay.
            if let Ok(Some(there)) = self.library.received(transfer) {
                tell(received(transfer, there));
            }
            match end {
                NotInstalled::Failed(Reason::Unreadable | Reason::Damaged)
                | NotInstalled::LacksDownload(_)
                | NotInstalled::Interrupted(Interruption::DriveRemoved) => {
                    warn!(id = %transfer.id.number(), "a drive does not give what it has");
                }
                end => return Err(self.end(transfer, None, end)),
            }
        }
        let kept = self.library.kept_recipe(transfer);
        let kept = kept.map_err(|end| self.end(transfer, None, end))?;
        let mut found = Some(kept)
            .filter(|kept| subject.is_in(kept))
            .map(|kept| subject.asked_from(kept))
            .ok_or(TransferStopped::Failed(TransferFailure::CannotPrepare))?;
        let progress = |bytes| tell(received(transfer, bytes));
        self.library
            .download(transfer, &mut found, interrupt, progress)
            .and_then(|()| {
                let installing = |_| tell(TransferStep::Installing);
                let library = &self.library;
                library.install_program(&found, &files, transfer.place, interrupt, installing)
            })
            .map_err(|end| self.end(transfer, None, end))
    }

    /// What stops a transfer whose installation, from the drive of `scan` if it was from one,
    /// ended without its program.
    fn end(&self, transfer: &Transfer, scan: Option<ScanId>, end: NotInstalled) -> TransferStopped {
        warn!(id = %transfer.id.number(), ?end, "a program is not installed");
        if self.is_away(transfer.place) {
            return TransferStopped::Needs(Need::GamesDrive);
        }
        let drive_went = scan.is_some_and(|scan| !self.finds.has(scan));
        match end {
            NotInstalled::NotDownloaded(failed) => not_downloaded(failed),
            NotInstalled::Outdated => TransferStopped::Failed(TransferFailure::Outdated),
            NotInstalled::Withdrawn => TransferStopped::Failed(TransferFailure::Withdrawn),
            NotInstalled::LacksDownload(_)
            | NotInstalled::DriveLacksFile(_)
            | NotInstalled::Interrupted(Interruption::DriveRemoved) => {
                TransferStopped::Needs(Need::Drive)
            }
            NotInstalled::LacksFile(_) => TransferStopped::Needs(Need::OtherFiles),
            NotInstalled::Refused(said) => {
                (self.report)(Input::Recipe(Report::Refused(transfer.id, said)));
                TransferStopped::Needs(Need::OtherFiles)
            }
            NotInstalled::Failed(Reason::Unreadable | Reason::Damaged) if drive_went => {
                TransferStopped::Needs(Need::Drive)
            }
            NotInstalled::Failed(reason) => TransferStopped::Failed(failure_of(reason)),
            NotInstalled::Interrupted(_)
            | NotInstalled::Closed
            | NotInstalled::TakesGamesOf(_)
            | NotInstalled::Library(_) => TransferStopped::Failed(TransferFailure::CannotPrepare),
        }
    }
}

impl<R: Fn(Input) + Send + Sync + 'static> Origin for Recipes<R> {
    fn bring(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        tell: &dyn Fn(TransferStep),
    ) -> Result<Option<Game>, TransferStopped> {
        let Some(subject) = Subject::of(transfer) else {
            error!("a transfer asks for nothing that can be installed");
            return Err(TransferStopped::Failed(TransferFailure::CannotPrepare));
        };
        if let Some(game) = self.brought(&subject) {
            return Ok(Some(game));
        }
        let brought = match transfer.carrier {
            // Only what is downloaded goes on from where it stopped.
            Carrier::Drive if transfer.resumable => {
                Err(self.copy_files(transfer, &subject, interrupt, tell))
            }
            Carrier::Drive => self.bring_from_a_drive(transfer, &subject, interrupt, tell),
            Carrier::Network => self.bring_from_a_network(transfer, &subject, interrupt, tell),
        };
        let brought = brought.inspect(|game| info!(game = %game.id, "a program is installed"));
        brought.map(Some)
    }
}

/// How a transfer whose download `failed` stops.
pub(crate) fn not_downloaded(failed: FetchFailed) -> TransferStopped {
    match failed {
        FetchFailed::Unreachable => TransferStopped::OriginGone,
        _ => TransferStopped::Failed(TransferFailure::NotDownloaded),
    }
}

/// What a transfer that cannot be installed for `reason` says.
pub(crate) fn failure_of(reason: Reason) -> TransferFailure {
    match reason {
        Reason::Damaged => TransferFailure::DamagedFile,
        Reason::NotEnoughSpace => TransferFailure::NotEnoughSpace,
        Reason::NeedsNewerBathynomos => TransferFailure::NeedsNewerBathynomos,
        Reason::Unreadable => TransferFailure::UnreadableDrive,
        _ => TransferFailure::CannotPrepare,
    }
}

/// How far `transfer` is once `bytes` are there.
pub(crate) fn received(transfer: &Transfer, bytes: u64) -> TransferStep {
    let room = transfer.progress.received + transfer.progress.to_write;
    TransferStep::Progress(TransferProgress {
        received: bytes,
        to_write: room.saturating_sub(bytes),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::fs::{self, File};
    use std::io::Write as _;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, Ordering};

    use bathynomos_games::SystemId;
    use bathynomos_library::{DISC_READER, Fetcher, GameTypes, GamesDriveId, Hold, Offer, Parts};
    use bathynomos_recipe::Recipe;
    use tempfile::TempDir;
    use zip::ZipWriter;
    use zip::write::SimpleFileOptions;

    use crate::drives::DriveId;

    use super::*;

    type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    /// The recipe of a game that needs a copy of the player's and takes a patch.
    const QUEST: &str = r#"
format = 1
id = "example-quest"
revision = 2
type = "game"
title = { en = "Example Quest", fr = "Quête exemple" }
version = "1.4"
licence = "GPL-3.0-or-later"
sources = "https://quest.example/sources"
build = "official"
processors = ["x86_64", "aarch64"]
exec = ["{program}/quest", "{file:original}", "{file:patch}"]

[[download]]
url = "https://quest.example/quest.tar"
size = 5
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"
kind = "tar"
unpacked = 10

[[file]]
id = "original"
label = "Your copy"
extensions = ["exa"]

[[file]]
id = "patch"
label = "Its patch"
extensions = ["pat"]
optional = true
"#;

    /// A drive with a recipe whose copy is to choose among two, and one that needs
    /// nothing of the player, after the games of `found`.
    pub(crate) fn with_recipes(found: &Found) -> Result<Arc<Found>> {
        let files = QUEST.find("[[file]]").ok_or("no file")?;
        let app = QUEST[..files]
            .replace("example-quest", "example-films")
            .replace("Example Quest", "Example Films")
            .replace(", \"{file:original}\", \"{file:patch}\"", "")
            .replace("\"game\"", "\"app\"");
        let drive = Path::new("/run/media/drive");
        let recipe = |position, text: &str, offered| {
            Ok::<_, bathynomos_recipe::RecipeError>(FoundRecipe {
                path: drive.join("quest.bathynomos-recipe"),
                digest: [position; 32],
                recipe: Recipe::parse(text)?,
                origin: RecipeOrigin::Drive,
                parts: Parts {
                    downloads: vec![vec![drive.join("quest.tar")]],
                    offered,
                },
                offer: Offer::Current,
            })
        };
        let copies = vec![drive.join("Quest.exa"), drive.join("Quest 2.exa")];
        Ok(Arc::new(Found {
            place: found.place,
            scan: found.scan,
            contents: DriveContents {
                recipes: vec![
                    recipe(1, QUEST, vec![copies, Vec::new()])?,
                    recipe(2, &app, Vec::new())?,
                ],
                ..found.contents.clone()
            },
        }))
    }
    /// A library, and drives with the recipe `example-notes`, whose only download is the
    /// file "notes".
    struct Bench {
        dir: TempDir,
        library: Arc<Library>,
    }

    /// Downloads the file "notes", while there is a network.
    struct Notes(Arc<AtomicBool>);

    impl Fetcher for Notes {
        fn fetch(
            &self,
            url: &str,
            file: &Path,
            limit: u64,
            _: &mut dyn FnMut(u64),
            _: &dyn Fn() -> bool,
        ) -> std::result::Result<(), FetchFailed> {
            assert_eq!((url, limit), ("https://notes.example/notes", 5));
            if !self.0.load(Ordering::Relaxed) {
                return Err(FetchFailed::Unreachable);
            }
            fs::write(file, "quest").map_err(|_| FetchFailed::Failed)
        }
    }

    impl Bench {
        fn new() -> Result<Self> {
            Self::with_network(Arc::default())
        }

        fn with_network(connected: Arc<AtomicBool>) -> Result<Self> {
            let dir = tempfile::tempdir()?;
            let library = Library::open(
                &dir.path().join("library"),
                &dir.path().join("catalog"),
                Path::new(DISC_READER),
            )?
            .with_fetcher(Notes(connected));
            Ok(Self {
                dir,
                library: Arc::new(library),
            })
        }

        fn drive(&self) -> PathBuf {
            self.dir.path().join("drive")
        }

        /// Reads the drive, on which the recipe has this version.
        fn found(&self, version: &str) -> Result<Arc<Found>> {
            let drive = self.drive();
            fs::create_dir_all(&drive)?;
            fs::write(drive.join("notes"), "quest")?;
            fs::write(drive.join("one.pat"), "one")?;
            fs::write(drive.join("two.pat"), "two")?;
            let recipe = format!(
                r#"
format = 1
id = "example-notes"
revision = 1
type = "app"
title = "Example Notes"
version = "{version}"
licence = "MIT"
sources = "https://notes.example/sources"
build = "official"
processors = ["x86_64", "aarch64"]
exec = ["{{program}}/notes"]

[[download]]
url = "https://notes.example/notes"
size = 5
sha256 = "ac1a1c7143cb2199eb400993a5db42bc2f6d98f6769bb696d04b48d84c68a56f"
kind = "file"
name = "notes"

[[file]]
id = "patch"
label = "Its patch"
extensions = ["pat"]
optional = true
"#
            );
            let file = File::create(drive.join("notes.bathynomos-recipe"))?;
            let mut archive = ZipWriter::new(file);
            archive.start_file("recipe.toml", SimpleFileOptions::default())?;
            archive.write_all(recipe.as_bytes())?;
            archive.finish()?;
            let contents = self
                .library
                .scan(
                    &[drive],
                    &GameTypes::known(&[SystemId::Native]),
                    &Interrupt::new(),
                    |_| {},
                )?
                .ok_or("interrupted")?;
            assert_eq!(contents.recipes.len(), 1);
            Ok(Arc::new(Found {
                place: Place::Drive(DriveId(0)),
                scan: ScanId(0),
                contents,
            }))
        }

        fn ask(&self, found: &Arc<Found>, patch: &str) -> Result<Transfer> {
            let patch = self.drive().join(patch);
            self.ask_with(found, BTreeMap::from([("patch".to_owned(), patch)]))
        }

        fn ask_with(
            &self,
            found: &Arc<Found>,
            files: BTreeMap<String, PathBuf>,
        ) -> Result<Transfer> {
            let find = Find {
                found: Arc::clone(found),
                position: 0,
            };
            let asked = ask(
                &self.library,
                &find,
                files,
                "Example Notes".to_owned(),
                "A drive".to_owned(),
                bathynomos_library::Place::Console,
            );
            let asked = asked.map_err(|error| format!("{error:?}"))?;
            Ok(asked.ok_or("no room")?)
        }

        fn bring(
            &self,
            transfer: &Transfer,
            drives: &[&Arc<Found>],
        ) -> std::result::Result<Option<Game>, TransferStopped> {
            let finds = Finds::of(drives.iter().copied().cloned());
            let recipes = Recipes::new(Arc::clone(&self.library), finds, |_| {});
            recipes.bring(transfer, &Interrupt::new(), &|_| {})
        }

        fn patch(&self) -> Result<String> {
            let (game, _) = self
                .library
                .installed_program("example-notes")?
                .ok_or("not installed")?;
            let files = game.files.ok_or("its drive is away")?;
            let content = files.content_dir.ok_or("no directory")?;
            Ok(fs::read_to_string(content.join("files/given/patch.pat"))?)
        }
    }

    #[test]
    fn a_run_cut_after_its_program_was_installed_needs_no_drive() -> Result {
        let bench = Bench::new()?;
        let found = bench.found("1.0")?;
        let first = bench.ask(&found, "one.pat")?;
        assert_eq!(bench.bring(&first, &[]), Err(TransferStopped::OriginGone));
        let game = bench
            .bring(&first, &[&found])
            .map_err(|stopped| format!("{stopped:?}"))?;
        assert_eq!(bench.bring(&first, &[]), Ok(game));
        Ok(())
    }

    #[test]
    fn the_same_revision_is_installed_again_with_other_files() -> Result {
        let bench = Bench::new()?;
        let found = bench.found("1.0")?;
        let first = bench.ask(&found, "one.pat")?;
        assert!(bench.bring(&first, &[&found]).is_ok());
        assert_eq!(bench.patch()?, "one");

        let second = bench.ask(&found, "two.pat")?;
        assert_eq!(bench.bring(&second, &[]), Err(TransferStopped::OriginGone));
        assert!(bench.bring(&second, &[&found]).is_ok());
        assert_eq!(bench.patch()?, "two");
        Ok(())
    }

    #[test]
    fn only_the_recipe_that_was_asked_for_is_installed() -> Result {
        let bench = Bench::new()?;
        let asked = bench.found("1.0")?;
        let transfer = bench.ask(&asked, "one.pat")?;
        let other = bench.found("1.1")?;
        let gone = Err(TransferStopped::OriginGone);
        assert_eq!(bench.bring(&transfer, &[&other]), gone);
        Ok(())
    }

    #[test]
    fn an_app_of_a_list_is_downloaded_once_there_is_a_network() -> Result {
        let connected = Arc::default();
        let bench = Bench::with_network(Arc::clone(&connected))?;
        let mut contents = bench.found("1.0")?.contents.clone();
        contents.recipes[0].parts.downloads = vec![Vec::new()];
        let list = Arc::new(Found {
            place: Place::BathynomosApps,
            scan: ScanId(1),
            contents,
        });
        let transfer = bench.ask_with(&list, BTreeMap::new())?;
        assert_eq!(transfer.carrier, Carrier::Network);
        assert!(transfer.resumable);
        // A newer list may take the place of the recipe meanwhile.
        fs::remove_file(bench.drive().join("notes.bathynomos-recipe"))?;
        let kept = Command::ReadKept {
            transfer: transfer.clone(),
            subject: Subject::of(&transfer).ok_or("no subject")?,
            scan: ScanId(7),
        };
        let finds = Finds::default();
        let Input::Recipe(Report::Kept(ScanId(7), Some(find))) =
            answer(&bench.library, &finds, kept, &Interrupt::new()).ok_or("no answer")?
        else {
            return Err("no recipe was kept".into());
        };
        let subject = Subject::of(&transfer).ok_or("no subject")?;
        assert!(find.recipe().is_some_and(|found| subject.is_in(found)));
        assert!(finds.has(ScanId(7)));
        assert_eq!(
            bench.bring(&transfer, &[]),
            Err(TransferStopped::OriginGone)
        );
        connected.store(true, Ordering::Relaxed);
        let drive = GamesPlace::Drive(GamesDriveId::from_bytes([7; 16]));
        let to_a_drive = Transfer {
            place: drive,
            ..transfer.clone()
        };
        assert_eq!(
            bench.bring(&to_a_drive, &[]),
            Err(TransferStopped::Needs(Need::GamesDrive))
        );
        let game = bench
            .bring(&transfer, &[])
            .map_err(|stopped| format!("{stopped:?}"))?
            .ok_or("no game")?;
        assert_eq!(game.title, "Example Notes");
        Ok(())
    }

    #[test]
    fn a_download_takes_what_a_drive_has_and_the_rest_from_the_network() -> Result {
        let connected = Arc::default();
        let bench = Bench::with_network(Arc::clone(&connected))?;
        let drive = bench.found("1.0")?;
        let list = Arc::new(Found {
            place: Place::BathynomosApps,
            scan: ScanId(1),
            contents: drive.contents.clone(),
        });
        let ask = || bench.ask_with(&list, BTreeMap::new());
        assert!(
            bench.bring(&ask()?, &[&drive]).is_ok(),
            "no network is needed"
        );

        let bench = Bench::with_network(Arc::clone(&connected))?;
        let drive = bench.found("1.0")?;
        let transfer = bench.ask_with(&list, BTreeMap::new())?;
        let file = bench.drive().join("notes");
        fs::write(&file, "wrong")?;
        let gone = Err(TransferStopped::OriginGone);
        assert_eq!(bench.bring(&transfer, &[&drive]), gone);
        fs::remove_file(&file)?;
        assert_eq!(bench.bring(&transfer, &[&drive]), gone);
        connected.store(true, Ordering::Relaxed);
        assert!(bench.bring(&transfer, &[&drive]).is_ok());
        Ok(())
    }

    /// What a list or a catalogue offers brings nothing of the player's: any drive may.
    #[test]
    fn a_file_on_a_drive_is_copied_before_the_rest_comes_over_the_network() -> Result {
        let bench = Bench::with_network(Arc::new(AtomicBool::new(true)))?;
        let mut contents = bench.found("1.0")?.contents.clone();
        let mounts = std::mem::take(&mut contents.mounts);
        contents.recipes[0].parts = Parts {
            downloads: vec![Vec::new()],
            offered: vec![Vec::new()],
        };
        let list = Arc::new(Found {
            place: Place::BathynomosApps,
            scan: ScanId(1),
            contents,
        });
        let drive = Arc::new(Found {
            place: Place::Drive(DriveId(0)),
            scan: ScanId(2),
            contents: DriveContents {
                mounts,
                ..DriveContents::default()
            },
        });
        let look = |finds| {
            let look = Look {
                find: Find {
                    found: Arc::clone(&list),
                    position: 0,
                },
                place: GamesPlace::Console,
                number: 1,
            };
            let command = Command::Look(look);
            match answer(&bench.library, &finds, command, &Interrupt::new()) {
                Some(Input::Recipe(Report::Prospect(_, Some(prospect)))) => {
                    Ok(prospect.on_drives.concat())
                }
                other => Err(format!("{other:?}")),
            }
        };
        assert!(look(Finds::default())?.is_empty());
        let patches = ["one.pat", "two.pat"].map(|name| bench.drive().join(name));
        assert_eq!(look(Finds::of([Arc::clone(&drive)]))?, patches);

        let transfer = bench.ask(&list, "two.pat")?;
        assert_eq!(
            (transfer.carrier, transfer.resumable),
            (Carrier::Drive, true)
        );
        assert!(drive.has_origin_of(&transfer));
        let needs = Err(TransferStopped::Needs(Need::Drive));
        assert_eq!(bench.bring(&transfer, &[]), needs);
        let over = Err(TransferStopped::Carrier(Carrier::Network));
        assert_eq!(bench.bring(&transfer, &[&drive]), over);

        fs::remove_dir_all(bench.drive())?;
        let over_the_network = Transfer {
            carrier: Carrier::Network,
            ..transfer
        };
        assert!(bench.bring(&over_the_network, &[]).is_ok());
        assert_eq!(bench.patch()?, "two");
        Ok(())
    }

    #[test]
    fn what_a_drive_failed_to_give_does_not_count_as_received() -> Result {
        let bench = Bench::new()?;
        let drive = bench.found("1.0")?;
        let list = Arc::new(Found {
            place: Place::BathynomosApps,
            scan: ScanId(1),
            contents: drive.contents.clone(),
        });
        let transfer = bench.ask_with(&list, BTreeMap::new())?;
        fs::write(bench.drive().join("notes"), "wrong")?;
        let recipes = Recipes::new(Arc::clone(&bench.library), Finds::of([drive]), |_| {});
        let told = Mutex::new(Vec::new());
        let stopped = recipes.bring(&transfer, &Interrupt::new(), &|step| {
            if let (TransferStep::Progress(progress), Ok(mut told)) = (step, told.lock()) {
                told.push(progress.received);
            }
        });
        assert_eq!(stopped, Err(TransferStopped::OriginGone));
        let told = told.into_inner()?;
        assert!(told.contains(&5), "{told:?}");
        assert_eq!(told.last(), Some(&0));
        Ok(())
    }

    #[test]
    fn a_drive_with_all_that_a_program_needs_comes_first() -> Result {
        let bench = Bench::new()?;
        let whole = bench.found("1.0")?;
        let transfer = bench.ask(&whole, "one.pat")?;
        let mut contents = whole.contents.clone();
        contents.recipes[0].parts.downloads = vec![Vec::new()];
        let lacking = Arc::new(Found {
            place: Place::Drive(DriveId(1)),
            scan: ScanId(1),
            contents,
        });
        let needs = Err(TransferStopped::Needs(Need::Drive));
        assert_eq!(bench.bring(&transfer, &[&lacking]), needs);
        assert!(bench.bring(&transfer, &[&lacking, &whole]).is_ok());
        Ok(())
    }

    #[test]
    fn a_file_chosen_from_a_drive_that_is_not_there_waits_for_it() -> Result {
        let bench = Bench::new()?;
        let whole = bench.found("1.0")?;
        let transfer = bench.ask(&whole, "one.pat")?;
        let mut contents = whole.contents.clone();
        contents.recipes[0].parts.offered = vec![Vec::new()];
        let scan = ScanId(1);
        let lacking = Arc::new(Found {
            place: Place::Drive(DriveId(1)),
            scan,
            contents,
        });
        let needs = Err(TransferStopped::Needs(Need::Drive));
        assert_eq!(bench.bring(&transfer, &[&lacking]), needs);
        assert!(!lacking.has_origin_of(&transfer));
        assert!(whole.has_origin_of(&transfer));
        Ok(())
    }

    #[test]
    fn a_program_asked_for_again_replaces_what_the_player_held_back() -> Result {
        let bench = Bench::new()?;
        let found = bench.found("1.0")?;
        let held = bench.ask(&found, "one.pat")?;
        let hold = Some(Hold::Needs(Need::OtherFiles));
        bench
            .library
            .record_transfer(held.id, Carrier::Drive, hold)?;
        let again = bench.ask(&found, "two.pat")?;
        assert_eq!(bench.library.transfers()?, [again]);
        Ok(())
    }

    #[test]
    fn what_the_program_says_of_the_files_it_refuses_is_told() -> Result {
        let bench = Bench::new()?;
        let found = bench.found("1.0")?;
        let transfer = bench.ask(&found, "one.pat")?;
        let told = Mutex::new(Vec::new());
        let report = |input| {
            if let Ok(mut told) = told.lock() {
                told.push(input);
            }
        };
        let finds = Finds::of([Arc::clone(&found)]);
        let recipes = Recipes::new(Arc::clone(&bench.library), finds, report);
        let end = |end| recipes.end(&transfer, Some(found.scan), end);

        let refused = NotInstalled::Refused("Not this copy".to_owned());
        let other_files = TransferStopped::Needs(Need::OtherFiles);
        assert_eq!(end(refused), other_files);
        let lacks = NotInstalled::LacksFile("patch".to_owned());
        assert_eq!(end(lacks), other_files);
        let unreadable = NotInstalled::Failed(Reason::Unreadable);
        let failure = TransferFailure::UnreadableDrive;
        assert_eq!(end(unreadable), TransferStopped::Failed(failure));
        let removed = NotInstalled::Interrupted(Interruption::DriveRemoved);
        assert_eq!(end(removed), TransferStopped::Needs(Need::Drive));
        let unreadable = NotInstalled::Failed(Reason::Unreadable);
        assert_eq!(
            recipes.end(&transfer, Some(ScanId(7)), unreadable),
            TransferStopped::Needs(Need::Drive),
            "another drive took its place"
        );
        let told = told.into_inner()?;
        let said = Report::Refused(transfer.id, "Not this copy".to_owned());
        assert_eq!(told, [Input::Recipe(said)]);
        Ok(())
    }
}
