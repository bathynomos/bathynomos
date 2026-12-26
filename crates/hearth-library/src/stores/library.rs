//! The stores of the console and the games they put in its library
//! ([ADR 0063](../../../../docs/adr/0063-stores-installed-apart.md)).
//!
//! A store is a program of the library, never one of its games. What it keeps is apart, in
//! `<data>/stores/<id of its program>/`, and goes with it. A game that it installed is a
//! Windows game of the library with one more file:
//!
//! ```text
//! games/<game id>/content/    the files of the game
//! games/<game id>/store.json  the store, its name for the game, and what it said of it
//! games/<game id>/record      what the store noted of the files
//! ```
//!
//! It is brought in the directory of its transfer:
//!
//! ```text
//! transfers/<id>/request/   all that the store can write: `game`, `record`, …
//! transfers/<id>/whole/     the directory of the game, whose `content/` comes last
//! transfers/<id>/replacing  the digest of `store.json` in `whole/`, before it takes the place
//!                           of the older version
//! ```
//!
//! A newer version is brought beside the older one, which can be played meanwhile and stays as
//! it is: what the store does not change is linked. The two then change places in one step,
//! after which `whole/` holds the older one: `replacing` tells which of the two is there.

use std::cell::Cell;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use hearth_games::{GameId, Pace, ProfileId, SystemId};
use rustix::fs::OFlags;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tracing::{error, info, warn};

use super::account::{clear_covers, clear_session, remove_file};
use super::answers::StoreInstall;
use super::{
    NOTES_LIMIT, RECORD, Store, StoreDestination, StoreError, StoreProgress, remove_if_there, turn,
};
use crate::cover::ArtFormat;
use crate::downloads::transfer_dir;
use crate::import::{CopyFailure, Staging};
use crate::interrupt::{Interrupt, Interruption};
use crate::library::{
    CONTENT_DIR, Error, Game, Installed, Library, Result, lock, remove_tree, sync_dir,
};
use crate::places::{Place, Root};
use crate::programs::NotInstalled;
use crate::recipe::read_recipe;
use crate::scan::Reason;
use crate::transfers::{Carrier, Transfer, TransferProgress, TransferRequest};
use crate::tree::{self, Unreadable};
use crate::whole::{digest, hexadecimal, read_whole, write_new};
use crate::windows;

const REQUEST_DIR: &str = "request";
const WHOLE_DIR: &str = "whole";
const REPLACING: &str = "replacing";
const RECORD_FILE: &str = "store.json";

/// Largest [`RECORD_FILE`]: that of an answer, and a little more.
const RECORD_LIMIT: u64 = 17 * 1024 * 1024;

/// A game by its store.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub struct InStore {
    /// The id of the recipe of the store.
    pub store: String,
    /// The store's name for the game.
    pub game: String,
}

impl InStore {
    /// The game that `transfer` brings; `None` for one that brings no game of a store.
    pub fn of(transfer: &Transfer) -> Option<Self> {
        Some(Asked::of(transfer)?.game)
    }

    pub fn id(&self) -> GameId {
        GameId::of_store(&self.store, &self.game)
    }
}

/// What a store installed of a game.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FromStore {
    pub game: InStore,
    /// The store's name for that version.
    pub version: String,
}

/// Who plays a game of a store.
#[derive(Clone, Copy, Debug)]
pub struct StorePlayer<'a> {
    pub profile: ProfileId,
    /// The name of that profile.
    pub name: &'a str,
    pub language: &'a str,
}

/// How a store starts one of its games.
#[derive(Clone, PartialEq, Eq)]
pub struct StoreStart {
    /// They may hold a secret.
    pub arguments: Vec<String>,
    /// Where it starts, by its path in the directory of the game; `None` for the directory of
    /// its program.
    pub working_directory: Option<String>,
    /// The file that proves its ownership, which is there until the next start.
    pub proof: Option<PathBuf>,
}

impl fmt::Debug for StoreStart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("StoreStart(..)")
    }
}

/// What the transfer of a game asks for. It is installed in the language of the console at that
/// time, however long it takes and whatever its next versions are.
#[derive(Serialize, Deserialize)]
struct Asked {
    #[serde(flatten)]
    game: InStore,
    language: String,
    /// The address of its cover.
    #[serde(default)]
    cover: Option<String>,
    /// Whether it brings a newer version of a game that the console has.
    #[serde(default)]
    updates: bool,
}

impl Asked {
    fn of(transfer: &Transfer) -> Option<Self> {
        serde_json::from_str(&transfer.subject).ok()
    }
}

/// How far the transfer of a game is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct StoreTransferProgress {
    /// Bytes to receive in all, which a store tells only once it began.
    pub size: u64,
    pub progress: TransferProgress,
}

impl StoreTransferProgress {
    /// That of a transfer of `size` bytes as far as was known, once its store is at `told`.
    fn of(size: u64, told: &StoreProgress) -> Self {
        let left = told.left;
        let part = |bytes: u64| (bytes as f64 * (1.0 - told.done)) as u64;
        // The store may have published a larger version meanwhile.
        let size = size.max(left.download);
        Self {
            size,
            progress: TransferProgress {
                received: size - part(left.download).min(size),
                to_write: part(left.written),
            },
        }
    }
}

/// What the file of a game says.
#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    asked: Asked,
    title: String,
    answer: Map<String, Value>,
}

impl Record {
    /// That of the game in `directory`; `None` for another game, or one that is damaged.
    fn read(id: &GameId, directory: &Path) -> Option<(Self, StoreInstall)> {
        let text = read_whole(&directory.join(RECORD_FILE), RECORD_LIMIT).ok()?;
        let record: Self = serde_json::from_slice(&text)
            .inspect_err(|error| warn!(game = %id, %error, "cannot read what a store said"))
            .ok()?;
        let install = StoreInstall::read(record.answer.clone(), &directory.join(CONTENT_DIR));
        let install = install
            .inspect_err(|wrong| warn!(game = %id, "{wrong}"))
            .ok()?;
        (record.asked.game.id() == *id).then_some((record, install))
    }
}

/// What starts the game `title` in `directory`, by its path there.
fn program_of(install: &StoreInstall, title: &str, directory: &Path) -> io::Result<Option<String>> {
    match &install.program {
        Some(program) => Ok(Some(program.path.clone())),
        None => windows::program_of(directory, title),
    }
}

/// Where a transfer makes the directory of its game. It is whole once it has its
/// [`CONTENT_DIR`].
fn whole_dir(transfer: &Transfer, root: &Root) -> PathBuf {
    transfer_dir(root, transfer.id).join(WHOLE_DIR)
}

/// Copies what the program of a store noted at `from`, where it can have put anything, to the
/// new file `to`. False when it noted nothing.
fn copy_notes(from: &Path, to: &Path) -> io::Result<bool> {
    let flags = OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let flags = i32::try_from(flags.bits()).unwrap_or_default();
    let notes = match File::options().read(true).custom_flags(flags).open(from) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        notes => notes?,
    };
    if !notes.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let copied = io::copy(&mut notes.take(NOTES_LIMIT + 1), &mut File::create_new(to)?)?;
    if copied > NOTES_LIMIT {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    Ok(true)
}

/// The directory of a game that a store installed.
struct StoreGameDir {
    record: Record,
    version: String,
    program: String,
    cover: Option<ArtFormat>,
    size: u64,
}

impl StoreGameDir {
    /// `None` when `directory` does not hold the game `id`, or nothing starts it.
    fn read(id: &GameId, directory: &Path) -> Result<Option<Self>> {
        let Some((record, install)) = Record::read(id, directory) else {
            return Ok(None);
        };
        let content = directory.join(CONTENT_DIR);
        let Some(program) = program_of(&install, &record.title, &content)? else {
            return Ok(None);
        };
        let cover = [ArtFormat::Png, ArtFormat::Jpeg]
            .into_iter()
            .find(|art| directory.join(art.file_name()).is_file());
        let size = tree::measure(&content, Unreadable::Fail)?.bytes;
        Ok(Some(Self {
            record,
            version: install.version,
            program,
            cover,
            size,
        }))
    }

    /// The record of the game in the library.
    fn installed(&self, added: SystemTime) -> Installed<'_> {
        Installed {
            id: self.record.asked.game.id(),
            system: SystemId::Pc,
            title: &self.record.title,
            extension: windows::PROGRAM_EXTENSION,
            entry: Some(&self.program),
            is_setup: false,
            cover: self.cover,
            size: self.size,
            added,
            disc_files: &[],
            program: None,
            store: Some(FromStore {
                game: self.record.asked.game.clone(),
                version: self.version.clone(),
            }),
        }
    }
}

/// How a request to a store goes on during work that `interrupt` ends.
pub(crate) fn pace(interrupt: &Interrupt) -> Pace {
    match interrupt.is_stopped() {
        true => Pace::Stop,
        false => Pace::Run,
    }
}

impl Library {
    /// The store of the recipe `store`; `None` when it is not on the console, or nothing runs
    /// it.
    pub fn store(&self, store: &str) -> Result<Option<Arc<Store>>> {
        let id = GameId::of_recipe(store);
        let program = self.game(&id)?.filter(Game::is_store);
        let files = program.and_then(|game| game.files);
        let (Some(runner), Some(files)) = (&self.store_runner, files) else {
            return Ok(None);
        };
        let Some(content_dir) = &files.content_dir else {
            return Ok(None);
        };
        let mut stores = lock(&self.stores);
        if let Some(store) = stores.get(&id) {
            return Ok(Some(Arc::clone(store)));
        }
        let directory = self.stores_dir.join(id.to_string());
        let store = Store::new(Arc::clone(runner), &files.content, content_dir, &directory)?;
        let store = Arc::new(store);
        stores.insert(id, Arc::clone(&store));
        Ok(Some(store))
    }

    /// The id of the recipe of the store whose program is `id`; `None` when it is not on the
    /// console.
    pub fn store_of(&self, id: &GameId) -> Result<Option<String>> {
        let program = self.game(id)?.filter(Game::is_store);
        let Some(files) = program.and_then(|game| game.files) else {
            return Ok(None);
        };
        let recipe = read_recipe(&files.content);
        Ok(recipe
            .inspect_err(|error| error!(store = %id, %error, "cannot read the recipe of a store"))
            .map(|recipe| recipe.id)
            .ok())
    }

    /// The store whose program is `id`, if it was asked something since the library opened.
    pub(crate) fn known_store(&self, id: &GameId) -> Option<Arc<Store>> {
        lock(&self.stores).get(id).cloned()
    }

    /// Signs out of the store of the recipe `store` and removes it, with all that it keeps. Its
    /// games stay. The transfer of one of them that runs is waited for: interrupt it before.
    /// False when it is not on the console.
    pub fn remove_store(
        &self,
        store: &str,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<bool, StoreError> {
        let id = GameId::of_recipe(store);
        let Some(store) = self.store(store)? else {
            return Ok(self.remove(&id, |_| {})?);
        };
        if let Err(error) = store.sign_out(language, pace) {
            warn!(%error, "a store is removed without having signed out");
        }
        let _turn = turn(&store.installing, pace)?;
        Ok(self.remove(&id, |_| {})?)
    }

    /// Deletes what the store whose program was `id` kept, if it was one.
    pub(crate) fn forget_store(&self, id: &GameId) -> io::Result<()> {
        lock(&self.stores).remove(id);
        match remove_tree(&self.stores_dir.join(id.to_string())) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Completes the removals of stores that were cut short.
    pub(crate) fn clear_stores(&self) -> Result<()> {
        let stores: Vec<_> = self.stores()?.into_iter().map(|store| store.id).collect();
        for entry in fs::read_dir(&self.stores_dir)? {
            let entry = entry?;
            let name = entry.file_name();
            match name.to_str().and_then(|name| name.parse::<GameId>().ok()) {
                Some(id) if stores.contains(&id) => {
                    clear_covers(&entry.path())?;
                    clear_session(&entry.path())?;
                }
                Some(id) => {
                    info!(store = %id, "deleting what a removed store left");
                    self.forget_store(&id)?;
                }
                None => warn!(?name, "not the directory of a store; left in place"),
            }
        }
        Ok(())
    }

    /// Asks for the transfer that brings `game`, which its store calls `title`, to `place`.
    /// `None` when nothing fits there. `cover` is the address of its cover, which comes with
    /// the game unless the page of the store showed it before.
    pub fn ask_store_for(
        &self,
        game: &InStore,
        title: &str,
        cover: Option<&str>,
        language: &str,
        place: Place,
    ) -> Result<Option<Transfer>> {
        let asked = Asked {
            game: game.clone(),
            language: language.to_owned(),
            cover: cover.map(str::to_owned),
            updates: false,
        };
        let kept = cover.map(|address| self.kept_store_cover(&game.store, address));
        let kept = kept.transpose()?.flatten();
        self.add_store_transfer(&asked, title, kept, place)
    }

    /// Asks for the transfer that brings the version that its store has now of the game `id`.
    /// `None` when nothing fits where the game is.
    pub fn ask_store_to_update(&self, id: &GameId) -> Result<Option<Transfer>> {
        let game = self.game(id)?.ok_or(Error::DriveAway)?;
        let root = self.root_of(game.place).ok_or(Error::DriveAway)?;
        let (record, _) = Record::read(id, &root.game_dir(id)).ok_or(Error::DriveAway)?;
        let asked = Asked {
            updates: true,
            ..record.asked
        };
        let cover = game.cover.as_deref().map(fs::read).transpose()?;
        self.add_store_transfer(&asked, &game.title, cover, game.place)
    }

    fn add_store_transfer(
        &self,
        asked: &Asked,
        title: &str,
        cover: Option<Vec<u8>>,
        place: Place,
    ) -> Result<Option<Transfer>> {
        let store = self.game(&GameId::of_recipe(&asked.game.store))?;
        let request = TransferRequest {
            title: title.to_owned(),
            cover,
            origin: store.map(|store| store.title).unwrap_or_default(),
            subject: serde_json::to_string(asked).map_err(io::Error::from)?,
            carrier: Carrier::Network,
            resumable: true,
            place,
            size: 0,
            room: 0,
            hold: None,
        };
        self.add_transfer(&request, &[])
    }

    /// Brings the game that `transfer` asks its store for into the library, from where an
    /// earlier run stopped. `None` once all of a newer version is there:
    /// [`Self::replace_from_store`] puts it in the place of the older one, which nothing may
    /// run then. Blocks for as long as it takes: call it off the UI thread.
    pub fn install_from_store(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        mut progress: impl FnMut(StoreTransferProgress),
    ) -> Result<Option<Game>, NotInstalled> {
        let mut bring = || {
            let asked = Asked::of(transfer).ok_or(NotInstalled::Failed(Reason::NotInstalled))?;
            let known = self.game(&asked.game.id())?;
            let known = known.filter(|game| game.files.is_some());
            // An earlier run may have been cut before it could tell.
            if !asked.updates && known.is_some() {
                return Ok(known);
            }
            let (updates, root) = (asked.updates, self.root_of_transfer(transfer)?);
            if updates && has_replaced(transfer, &root, &asked.game.id())? {
                return Ok(self.game(&asked.game.id())?);
            }
            if !whole_dir(transfer, &root).join(CONTENT_DIR).exists() {
                self.bring_from_store(transfer, asked, known, &root, interrupt, &mut progress)?;
            }
            if updates {
                return Ok(None);
            }
            self.take_from_store(transfer, &root).map(Some)
        };
        bring().map_err(|failure: NotInstalled| failure.or_removal(transfer.place, interrupt))
    }

    /// Puts the version that [`Self::install_from_store`] brought in the place of the older
    /// one. The game must not run.
    pub fn replace_from_store(&self, transfer: &Transfer) -> Result<Game, NotInstalled> {
        let replaced = self
            .root_of_transfer(transfer)
            .and_then(|root| self.take_from_store(transfer, &root));
        replaced.map_err(|failure| failure.or_removal(transfer.place, &Interrupt::new()))
    }

    fn root_of_transfer(&self, transfer: &Transfer) -> Result<Root, NotInstalled> {
        Ok(self.root_of(transfer.place).ok_or(Error::DriveAway)?)
    }

    /// Has the store write the game in the directory of the transfer, and makes of it a whole
    /// directory for the library.
    fn bring_from_store(
        &self,
        transfer: &Transfer,
        asked: Asked,
        known: Option<Game>,
        root: &Root,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(StoreTransferProgress),
    ) -> Result<(), NotInstalled> {
        let id = asked.game.id();
        let store = self.store(&asked.game.store)?.ok_or(StoreError::Missing)?;
        let directory = transfer_dir(root, transfer.id);
        let request_dir = directory.join(REQUEST_DIR);
        fs::create_dir_all(&request_dir)?;
        let record = request_dir.join(RECORD);
        let older = match (asked.updates, known) {
            (false, _) => None,
            (true, Some(game)) if game.place == root.place => Some(root.game_dir(&id)),
            (true, _) => {
                warn!(game = %id, "the game to update is no longer there");
                return Err(NotInstalled::Failed(Reason::NotInstalled));
            }
        };
        // Without it the store reads all of the older version.
        if let Some(noted) = older.as_ref().map(|older| older.join(RECORD))
            && fs::symlink_metadata(&record).is_err()
        {
            let copied = directory.join(RECORD);
            remove_file(&copied)?;
            if copy_notes(&noted, &copied)? {
                fs::rename(copied, &record)?;
            }
        }
        let has_room = |bytes: u64| {
            let of_others = self.promised_beside(transfer.id, root.place);
            of_others.is_ok_and(|others| {
                let room = bytes.saturating_add(others);
                self.make_room_beside_import(root, room).is_ok()
            })
        };
        let content = older.map(|older| older.join(CONTENT_DIR));
        let destination = StoreDestination {
            directory: &request_dir,
            updated: content.as_deref(),
            place: root.place,
            has_room: &has_room,
        };
        let size = Cell::new(transfer.size);
        let (install, game_dir) = store.install(
            &asked.game.game,
            destination,
            &asked.language,
            &mut |told| {
                let told = StoreTransferProgress::of(size.get(), &told);
                size.set(told.size);
                progress(told);
            },
            &|| pace(interrupt),
        )?;
        tree::settle(&game_dir)?;
        windows::files_in(&game_dir, interrupt)
            .map_err(|error| NotInstalled::from(CopyFailure::Package(error).at(&game_dir)))?
            .ok_or(NotInstalled::Interrupted(Interruption::Stopped))?;
        if program_of(&install, &transfer.title, &game_dir)?.is_none() {
            warn!(game = %id, "a store installed nothing that starts a game");
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        }

        if !install.needs.is_empty() {
            warn!(game = %id, "the store names programs that the game needs, which are not run");
        }

        let whole = whole_dir(transfer, root);
        remove_if_there(&whole)?;
        fs::create_dir(&whole)?;
        if let Some(image) = self.cover_from_store(transfer, &asked, interrupt)?
            && let Some(art) = ArtFormat::of(&image)
        {
            fs::write(whole.join(art.file_name()), image)?;
        }
        let said = Record {
            asked,
            title: transfer.title.clone(),
            answer: install.answer,
        };
        let said = serde_json::to_vec(&said).map_err(io::Error::from)?;
        fs::write(whole.join(RECORD_FILE), said)?;
        copy_notes(&record, &whole.join(RECORD))?;
        // This is long, and a power cut then costs nothing.
        rustix::fs::syncfs(File::open(&game_dir)?).map_err(io::Error::from)?;
        if interrupt.is_stopped() {
            return Err(NotInstalled::Interrupted(Interruption::Stopped));
        }
        Ok(fs::rename(&game_dir, whole.join(CONTENT_DIR))?)
    }

    /// The cover of the game that `transfer` brings, asked now if it had not come before.
    fn cover_from_store(
        &self,
        transfer: &Transfer,
        asked: &Asked,
        interrupt: &Interrupt,
    ) -> Result<Option<Vec<u8>>> {
        let kept = self.transfer_cover(transfer.id)?;
        let (None, Some(address)) = (&kept, &asked.cover) else {
            return Ok(kept);
        };
        let is_stopped = || interrupt.is_stopped();
        let cover = self.store_cover(&asked.game.store, address, &is_stopped);
        Ok(cover.unwrap_or_else(|error| {
            warn!(%error, "a game of a store comes without its cover");
            None
        }))
    }

    /// Puts in the library the game that is whole in the directory of the transfer.
    fn take_from_store(&self, transfer: &Transfer, root: &Root) -> Result<Game, NotInstalled> {
        let whole = whole_dir(transfer, root);
        let id = InStore::of(transfer).map(|game| game.id());
        if let Some(id) = &id
            && has_replaced(transfer, root, id)?
        {
            let game = self.game(id)?;
            return game.ok_or(NotInstalled::Failed(Reason::NotInstalled));
        }
        let read = id.and_then(|id| StoreGameDir::read(&id, &whole).transpose());
        let brought = read
            .transpose()?
            .ok_or(NotInstalled::Failed(Reason::NotInstalled))?;
        let id = brought.record.asked.game.id();

        let _commit = lock(&self.commit_lock);
        let known = self.game(&id)?;
        let older = known.as_ref().filter(|game| game.files.is_some());
        if brought.record.asked.updates && older.is_none_or(|game| game.place != root.place) {
            warn!(game = %id, "the game to update is no longer there");
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        }
        let added = older.map_or_else(SystemTime::now, |game| game.added);
        if older.is_some() {
            mark_replacing(transfer, root)?;
        }
        let staging = Staging::of(whole);
        if let (Place::Drive(_), Some(art)) = (root.place, brought.cover) {
            staging.move_cover(art, &self.cover_path(&id, art))?;
        }
        Ok(self.put_in_place(
            &brought.installed(added),
            None,
            root,
            staging,
            known.as_ref(),
        )?)
    }

    /// What the store of `game` said when it installed it; `None` for another game, and for one
    /// that is damaged or whose drive is away.
    pub fn store_install(&self, game: &Game) -> Option<StoreInstall> {
        game.store.as_ref()?;
        let directory = self.root_of(game.place)?.game_dir(&game.id);
        Some(Record::read(&game.id, &directory)?.1)
    }

    /// How the store of `game` starts it for `player`; `None` for a game that no store
    /// installed. With a network the store is asked, for the profile that signed in there, which
    /// `pace` can end: the game then starts as without one. It sees the file that proves its
    /// ownership at `proof`.
    pub fn store_start(
        &self,
        game: &Game,
        player: StorePlayer<'_>,
        proof: &str,
        has_network: bool,
        pace: &dyn Fn() -> Pace,
    ) -> Option<StoreStart> {
        let of = &game.store.as_ref()?.game;
        let install = self.store_install(game)?;
        let is_asked = || {
            let account = self.store_account(&of.store);
            has_network && account.is_some_and(|account| account.profile == player.profile)
        };
        let told = install.token.as_ref().filter(|_| is_asked());
        let told = told.and_then(|token| {
            let asked = || {
                let store = self.store(&of.store)?.ok_or(StoreError::Missing)?;
                store.token(token, player.language, pace)
            };
            asked()
                .inspect_err(|error| warn!(game = %game.id, %error, "it starts without its store"))
                .ok()
        });
        let (added, written) = told.unwrap_or((install.offline_arguments, None));
        let (program, working_directory) = (install.program, install.working_directory);
        let mut arguments = program.map_or_else(Vec::new, |program| program.arguments);
        let added = added.iter();
        arguments.extend(added.map(|argument| argument.fill(player.name, player.language, proof)));
        Some(StoreStart {
            arguments,
            working_directory,
            proof: written,
        })
    }

    /// Records again the game `id` in `directory`, which has no row. False when no store
    /// installed it.
    pub(crate) fn record_store_game(&self, id: GameId, directory: &Path) -> Result<bool> {
        let Some(game) = StoreGameDir::read(&id, directory)? else {
            return Ok(false);
        };
        let added = fs::metadata(directory)?.modified()?;
        self.record(&game.installed(added))?;
        Ok(true)
    }

    /// Makes the record of a game that a store installed under `root` that of the version in its
    /// directory: an update cut short may have put it there. `is_present` tells whether the
    /// program that starts the recorded version is there.
    pub(crate) fn record_store_version(
        &self,
        game: &Game,
        is_present: bool,
        root: &Root,
    ) -> Result<()> {
        let directory = root.game_dir(&game.id);
        let Some((_, install)) = Record::read(&game.id, &directory) else {
            return Ok(());
        };
        let known = game.store.as_ref().map(|store| &store.version);
        if is_present && known == Some(&install.version) {
            return Ok(());
        }
        let Some(found) = StoreGameDir::read(&game.id, &directory)? else {
            return Ok(());
        };
        info!(game = %game.id, version = install.version, "recording a game of a store again");
        self.record(&found.installed(game.added))?;
        self.set_place(&game.id, Some(root.place))
    }
}

/// Notes which version `whole/` holds, just before it changes places with the older one.
fn mark_replacing(transfer: &Transfer, root: &Root) -> io::Result<()> {
    let record = read_whole(&whole_dir(transfer, root).join(RECORD_FILE), RECORD_LIMIT)?;
    let directory = transfer_dir(root, transfer.id);
    let beside = directory.join("replacing.new");
    remove_file(&beside)?;
    write_new(&beside, hexadecimal(&digest(&record)).as_bytes())?;
    fs::rename(beside, directory.join(REPLACING))?;
    sync_dir(&directory)
}

/// Whether an earlier run put the version that `transfer` brings in the place of the older one,
/// and was cut before it could tell. `whole/` then holds the older one, or what is left of it.
fn has_replaced(transfer: &Transfer, root: &Root, id: &GameId) -> io::Result<bool> {
    let mark = match fs::read(transfer_dir(root, transfer.id).join(REPLACING)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        mark => mark?,
    };
    let record = read_whole(&root.game_dir(id).join(RECORD_FILE), RECORD_LIMIT);
    Ok(record.is_ok_and(|record| hexadecimal(&digest(&record)).as_bytes() == mark))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use rustix::fs::{CWD, FileType, Mode, mknodat};

    use super::*;

    #[test]
    fn notes_are_a_file_that_no_link_leads_to() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = |name: &str| root.path().join(name);
        fs::write(path("notes"), "notes")?;
        symlink("notes", path("link"))?;
        mknodat(CWD, path("pipe"), FileType::Fifo, Mode::RUSR, 0)?;
        assert!(copy_notes(&path("notes"), &path("copy"))?);
        assert_eq!(fs::read(path("copy"))?, b"notes");
        assert!(copy_notes(&path("link"), &path("other")).is_err());
        assert!(copy_notes(&path("pipe"), &path("other")).is_err());
        assert!(!copy_notes(&path("missing"), &path("other"))?);
        assert!(!path("other").exists());
        Ok(())
    }
}
