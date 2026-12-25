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
//! ```
//!
//! It is brought in the directory of its transfer:
//!
//! ```text
//! transfers/<id>/game, record, …  what the store writes
//! transfers/<id>/whole/           the directory of the game, once it is all there
//! ```

use std::cell::Cell;
use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use hearth_games::{GameId, Pace, SystemId};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tracing::{error, info, warn};

use super::account::clear_covers;
use super::answers::StoreInstall;
use super::{Store, StoreDestination, StoreError, StoreProgress, turn};
use crate::cover::ArtFormat;
use crate::downloads::transfer_dir;
use crate::import::{CopyFailure, Staging};
use crate::interrupt::{Interrupt, Interruption};
use crate::library::{CONTENT_DIR, Error, Game, Installed, Library, Result, lock, remove_tree};
use crate::places::{Place, Root};
use crate::programs::NotInstalled;
use crate::recipe::read_recipe;
use crate::scan::Reason;
use crate::transfers::{Carrier, Transfer, TransferProgress, TransferRequest};
use crate::tree::{self, Unreadable};
use crate::whole::read_whole;
use crate::windows;

const WHOLE_DIR: &str = "whole";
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

/// What the transfer of a game asks for. It is installed in the language of the console at that
/// time, however long it takes and whatever its next versions are.
#[derive(Serialize, Deserialize)]
struct Asked {
    #[serde(flatten)]
    game: InStore,
    language: String,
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

/// The record of a game of a store that starts with `program`.
fn installed<'a>(
    of: &InStore,
    title: &'a str,
    program: &'a str,
    cover: Option<ArtFormat>,
    size: u64,
    added: SystemTime,
) -> Installed<'a> {
    Installed {
        id: of.id(),
        system: SystemId::Pc,
        title,
        extension: windows::PROGRAM_EXTENSION,
        entry: Some(program),
        is_setup: false,
        cover,
        size,
        added,
        disc_files: &[],
        program: None,
        store: Some(of.clone()),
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
                Some(id) if stores.contains(&id) => clear_covers(&entry.path())?,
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
    /// `None` when nothing fits there.
    pub fn ask_store_for(
        &self,
        game: &InStore,
        title: &str,
        cover: Option<Vec<u8>>,
        language: &str,
        place: Place,
    ) -> Result<Option<Transfer>> {
        let store = self.game(&GameId::of_recipe(&game.store))?;
        let asked = Asked {
            game: game.clone(),
            language: language.to_owned(),
        };
        let request = TransferRequest {
            title: title.to_owned(),
            cover,
            origin: store.map(|store| store.title).unwrap_or_default(),
            subject: serde_json::to_string(&asked).map_err(io::Error::from)?,
            carrier: Carrier::Network,
            resumable: true,
            place,
            size: 0,
            room: 0,
        };
        self.add_transfer(&request, &[])
    }

    /// Brings the game that `transfer` asks its store for into the library, from where an
    /// earlier run stopped. Blocks for as long as it takes: call it off the UI thread.
    pub fn install_from_store(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        mut progress: impl FnMut(StoreTransferProgress),
    ) -> Result<Game, NotInstalled> {
        self.bring_from_store(transfer, interrupt, &mut progress)
            .map_err(|failure| failure.or_removal(transfer.place, interrupt))
    }

    fn bring_from_store(
        &self,
        transfer: &Transfer,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(StoreTransferProgress),
    ) -> Result<Game, NotInstalled> {
        let asked = Asked::of(transfer).ok_or(NotInstalled::Failed(Reason::NotInstalled))?;
        let of = &asked.game;
        // An earlier run may have been cut before it could tell.
        if let Some(game) = self.game(&of.id())?.filter(|game| game.files.is_some()) {
            return Ok(game);
        }
        let root = self.root_of(transfer.place).ok_or(Error::DriveAway)?;
        let store = self.store(&of.store)?.ok_or(StoreError::Missing)?;
        let directory = transfer_dir(&root, transfer.id);
        fs::create_dir_all(&directory)?;
        let game_dir = Store::game_dir(&directory);
        let put_apart = directory.join(WHOLE_DIR).join(CONTENT_DIR);
        if put_apart.exists() && !game_dir.exists() {
            fs::rename(put_apart, &game_dir)?;
        }

        let has_room = |bytes: u64| {
            let of_others = self.promised_beside(transfer.id, root.place);
            of_others.is_ok_and(|others| {
                let room = bytes.saturating_add(others);
                self.make_room_beside_import(&root, room).is_ok()
            })
        };
        let destination = StoreDestination {
            directory: &directory,
            place: root.place,
            has_room: &has_room,
        };
        let size = Cell::new(transfer.size);
        let install = store.install(
            &of.game,
            destination,
            false,
            &asked.language,
            &mut |told| {
                let told = StoreTransferProgress::of(size.get(), &told);
                size.set(told.size);
                progress(told);
            },
            &|| pace(interrupt),
        )?;
        self.take_from_store(transfer, asked, install, &root, &directory, interrupt)
    }

    /// Puts in the library what the store wrote in `directory`.
    fn take_from_store(
        &self,
        transfer: &Transfer,
        asked: Asked,
        install: StoreInstall,
        root: &Root,
        directory: &Path,
        interrupt: &Interrupt,
    ) -> Result<Game, NotInstalled> {
        let of = asked.game.clone();
        let id = of.id();
        let title = &transfer.title;
        let game_dir = Store::game_dir(directory);
        let size = tree::settle(&game_dir)?.bytes;
        windows::files_in(&game_dir, interrupt)
            .map_err(|error| NotInstalled::from(CopyFailure::Package(error).at(&game_dir)))?
            .ok_or(NotInstalled::Interrupted(Interruption::Stopped))?;
        let Some(program) = program_of(&install, title, &game_dir)? else {
            warn!(game = %id, "a store installed nothing that starts a game");
            return Err(NotInstalled::Failed(Reason::NotInstalled));
        };

        let whole = directory.join(WHOLE_DIR);
        match remove_tree(&whole) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error.into()),
            _ => fs::create_dir(&whole)?,
        }
        let cover = self.transfer_cover(transfer.id)?;
        let cover = cover.and_then(|image| Some((ArtFormat::of(&image)?, image)));
        if let Some((art, image)) = &cover {
            fs::write(whole.join(art.file_name()), image)?;
        }
        let cover = cover.map(|(art, _)| art);
        let record = Record {
            asked,
            title: title.clone(),
            answer: install.answer,
        };
        fs::write(
            whole.join(RECORD_FILE),
            serde_json::to_vec(&record).map_err(io::Error::from)?,
        )?;
        // This is long, and a power cut then costs nothing.
        rustix::fs::syncfs(File::open(&game_dir)?).map_err(io::Error::from)?;
        if interrupt.is_stopped() {
            return Err(NotInstalled::Interrupted(Interruption::Stopped));
        }

        let _commit = lock(&self.commit_lock);
        fs::rename(&game_dir, whole.join(CONTENT_DIR))?;
        let staging = Staging::of(whole);
        if let (Place::Drive(_), Some(art)) = (root.place, cover) {
            staging.move_cover(art, &self.cover_path(&id, art))?;
        }
        let known = self.game(&id)?;
        let game = installed(&of, title, &program, cover, size, SystemTime::now());
        Ok(self.put_in_place(&game, None, root, staging, known.as_ref())?)
    }

    /// What the store of `game` said when it installed it; `None` for another game, and for one
    /// that is damaged or whose drive is away.
    pub fn store_install(&self, game: &Game) -> Option<StoreInstall> {
        game.store.as_ref()?;
        let directory = self.root_of(game.place)?.game_dir(&game.id);
        Some(Record::read(&game.id, &directory)?.1)
    }

    /// Records again the game `id` in `directory`, which has no row. False when no store
    /// installed it.
    pub(crate) fn record_store_game(&self, id: GameId, directory: &Path) -> Result<bool> {
        let Some((record, install)) = Record::read(&id, directory) else {
            return Ok(false);
        };
        let content = directory.join(CONTENT_DIR);
        let Some(program) = program_of(&install, &record.title, &content)? else {
            return Ok(false);
        };
        let cover = [ArtFormat::Png, ArtFormat::Jpeg]
            .into_iter()
            .find(|art| directory.join(art.file_name()).is_file());
        let size = tree::measure(&content, Unreadable::Fail)?.bytes;
        let added = fs::metadata(directory)?.modified()?;
        self.record(&installed(
            &record.asked.game,
            &record.title,
            &program,
            cover,
            size,
            added,
        ))?;
        Ok(true)
    }
}
