//! The computers of the player whose games are played on the console, and the games they offer
//! that the player added ([ADR 0066](../../../docs/adr/0066-games-of-a-computer.md)).
//!
//! ```text
//! <data>/computers/<computer id>/  a paired computer, as `hearth-computer` wrote it
//! <data>/computers/incoming/       pairings under way, and computers being removed
//! <data>/library/games/<game id>/game.toml  which game of which computer an entry is
//! ```
//!
//! An entry is a game like any other, of the system `remote`, always on the console: nothing
//! of the computer is copied but the cover. Its `game.toml` alone says which game it is, so
//! that a library that lost its database has it again.
//!
//! Removing a computer moves its directory out first: from then on its games go too, those
//! that a power cut left when the library next opens.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read as _, Write as _};
use std::net::SocketAddr;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

use hearth_games::{GameId, SystemId};
use rusqlite::params;
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::{Deserialize, Serialize};
use tracing::{error, info, warn};
use uuid::{Uuid, Variant, Version};

use crate::cover::{ArtFormat, COVER_LIMIT, PARTIAL_COVER};
use crate::import::Staging;
use crate::library::Game;
use crate::library::{Error, Installed, Library, Result, lock, remove_tree, sync_dir};
use crate::places::{Place, remove_if_there};
use crate::title::sanitize;

/// What `hearth-computer` keeps of a computer, and who the computer is.
const RECORD: &str = "computer.toml";
const CERTIFICATE: &str = "computer.pem";

/// Which game an entry is, in the directory of the entry.
const CONTENT: &str = "game.toml";
const CONTENT_EXTENSION: &str = "toml";

/// The directory of the pairings under way and of the computers being removed; no id has this
/// form.
const INCOMING: &str = "incoming";

/// Most bytes read of a file that describes a computer or an entry.
const TEXT_LIMIT: u64 = 64 * 1024;

/// The id of a paired computer, which names its directory: random, and never given again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ComputerId(Uuid);

impl ComputerId {
    pub fn generate() -> Self {
        Self(Uuid::new_v4())
    }
}

impl fmt::Display for ComputerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.simple().fmt(f)
    }
}

impl fmt::Debug for ComputerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ComputerId({self})")
    }
}

#[derive(Clone, PartialEq, Eq, Debug, thiserror::Error)]
#[error("invalid computer id {0:?}: a random UUID in 32 lowercase hexadecimal digits expected")]
pub struct InvalidComputerId(pub String);

impl FromStr for ComputerId {
    type Err = InvalidComputerId;

    /// Accepts only what `Display` writes, so that an id has one directory name.
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Uuid::try_parse(s)
            .ok()
            .filter(|id| {
                id.get_version() == Some(Version::Random)
                    && id.get_variant() == Variant::RFC4122
                    && id.simple().to_string() == s
            })
            .map(Self)
            .ok_or_else(|| InvalidComputerId(s.to_owned()))
    }
}

/// A computer that the console is paired with.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PairedComputer {
    pub id: ComputerId,
    pub name: String,
    /// Where it last answered.
    pub address: SocketAddr,
    /// Whether the console knows how to wake it.
    pub can_be_woken: bool,
}

/// What the library reads of [`RECORD`].
#[derive(Deserialize)]
struct Record {
    name: String,
    address: SocketAddr,
    hardware_address: Option<[u8; 6]>,
}

/// The directory of a pairing under way, deleted unless [`Library::keep_computer`] takes it.
#[derive(Debug)]
pub struct NewComputer {
    id: ComputerId,
    directory: PathBuf,
}

impl NewComputer {
    /// Empty at first, for `hearth-computer` to fill.
    pub fn directory(&self) -> &Path {
        &self.directory
    }
}

impl Drop for NewComputer {
    fn drop(&mut self) {
        if let Err(error) = remove_if_there(&self.directory) {
            warn!(%error, "what is left of a pairing stays until the next start");
        }
    }
}

/// A game that a computer offers, to add to the library.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ComputerGame {
    pub number: u32,
    pub title: String,
    /// An image as [`read_computer_cover`] accepts it; any other is left out.
    pub cover: Option<Vec<u8>>,
}

/// An entry of the library: which game of which computer it is.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ComputerEntry {
    pub game: GameId,
    pub computer: ComputerId,
    /// The number of the game there, which follows its title and its cover.
    pub number: u32,
    pub title: String,
}

/// [`CONTENT`], which the engine reads.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub(crate) struct Content {
    computer: String,
    number: u32,
    pub(crate) title: String,
}

impl Content {
    /// That of the entry whose directory is `dir`; none, logged, when it cannot be read.
    pub(crate) fn read(dir: &Path) -> Option<Self> {
        read_toml(&dir.join(CONTENT))
            .inspect_err(|error| {
                if error.kind() != io::ErrorKind::NotFound {
                    warn!(dir = %dir.display(), %error, "cannot tell which game of a computer it is");
                }
            })
            .ok()
    }

    pub(crate) fn computer(&self) -> Option<ComputerId> {
        self.computer.parse().ok()
    }

    /// The record of the entry `id`.
    pub(crate) fn installed(
        &self,
        id: GameId,
        cover: Option<ArtFormat>,
        added: SystemTime,
    ) -> Installed<'_> {
        Installed {
            id,
            system: SystemId::Remote,
            title: &self.title,
            extension: CONTENT_EXTENSION,
            entry: None,
            is_setup: false,
            cover,
            size: 0,
            added,
            disc_files: &[],
            program: None,
        }
    }
}

/// Reads the cover that a computer gave; none when it is not a PNG that the console shows.
pub fn read_computer_cover(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let mut cover = Vec::new();
    File::open(path)?
        .take(COVER_LIMIT + 1)
        .read_to_end(&mut cover)?;
    Ok(is_shown(&cover).then_some(cover))
}

fn is_shown(cover: &[u8]) -> bool {
    cover.len() as u64 <= COVER_LIMIT && ArtFormat::Png.accepts(cover)
}

impl Library {
    /// The paired computers, by name. One that cannot be read is logged and left out.
    pub fn computers(&self) -> Result<Vec<PairedComputer>> {
        let mut computers = Vec::new();
        for id in self.computer_ids()? {
            match self.computer(&id) {
                Ok(computer) => computers.extend(computer),
                Err(error) => error!(%id, %error, "cannot read a paired computer"),
            }
        }
        computers.sort_by_cached_key(|computer| (computer.name.to_lowercase(), computer.id));
        Ok(computers)
    }

    /// A paired computer.
    pub fn computer(&self, id: &ComputerId) -> Result<Option<PairedComputer>> {
        let record: Record = match read_toml(&self.computer_dir(id).join(RECORD)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            record => record?,
        };
        let name = sanitize(&record.name);
        Ok(Some(PairedComputer {
            id: *id,
            name: if name.is_empty() {
                record.address.ip().to_string()
            } else {
                name
            },
            address: record.address,
            can_be_woken: record.hardware_address.is_some(),
        }))
    }

    /// Where a paired computer is kept, which its key makes private.
    pub fn computer_dir(&self, id: &ComputerId) -> PathBuf {
        self.computers_dir().join(id.to_string())
    }

    /// A directory to pair with a computer in.
    pub fn new_computer(&self) -> Result<NewComputer> {
        let id = ComputerId::generate();
        let directory = self.incoming_computers().join(id.to_string());
        DirBuilder::new().mode(0o700).create(&directory)?;
        Ok(NewComputer { id, directory })
    }

    /// Keeps a computer whose pairing has ended. One that the console knows already, by its
    /// certificate or as the one paired `again`, keeps its id, and so its games.
    pub fn keep_computer(
        &self,
        new: NewComputer,
        again: Option<ComputerId>,
    ) -> Result<PairedComputer> {
        let _commit = lock(&self.commit_lock);
        let _: Record = read_toml(&new.directory.join(RECORD))?;
        let certificate = read_limited(&new.directory.join(CERTIFICATE))?;
        let mut known = again;
        for id in self.computer_ids()? {
            let other = self.computer_dir(&id).join(CERTIFICATE);
            if read_limited(&other).is_ok_and(|other| other == certificate) {
                known = Some(id);
            }
        }
        let known = known.filter(|id| self.computer_dir(id).is_dir());
        let id = known.unwrap_or(new.id);
        // Of a known one, the directory before is then deleted with `new`.
        let flags = match known {
            Some(_) => RenameFlags::EXCHANGE,
            None => RenameFlags::NOREPLACE,
        };
        let place = self.computer_dir(&id);
        sync_dir(&new.directory)?;
        renameat_with(CWD, &new.directory, CWD, &place, flags).map_err(io::Error::from)?;
        sync_dir(self.computers_dir())?;
        info!(%id, again = known.is_some(), "paired with a computer");
        self.computer(&id)?.ok_or(Error::NotPaired)
    }

    /// Records where a paired computer answers now, which its engine reads.
    pub fn set_computer_address(&self, id: &ComputerId, address: SocketAddr) -> Result<()> {
        let _commit = lock(&self.commit_lock);
        let dir = self.computer_dir(id);
        let mut record: toml::Table = match read_toml(&dir.join(RECORD)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Err(Error::NotPaired),
            record => record?,
        };
        record.insert("address".to_owned(), address.to_string().into());
        Ok(replace_file(&dir, RECORD, record.to_string().as_bytes())?)
    }

    /// Removes a computer, with the key made for it, and its games as [`Library::remove`]
    /// does, each of which `on_removed` gets before an import or a removal can change the
    /// library. False when the console is not paired with it.
    pub fn forget_computer(
        &self,
        id: &ComputerId,
        mut on_removed: impl FnMut(GameId),
    ) -> Result<bool> {
        let _commit = lock(&self.commit_lock);
        let removed = self.incoming_computers().join(id.to_string());
        remove_if_there(&removed)?;
        match fs::rename(self.computer_dir(id), &removed) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            moved => moved?,
        }
        sync_dir(self.computers_dir())?;
        if let Err(error) = remove_tree(&removed) {
            error!(%id, %error, "what is left of a removed computer stays until the next start");
        }
        for entry in self.computer_games(id)? {
            match self.uninstall(&entry.game) {
                Ok(_) => on_removed(entry.game),
                Err(error) => {
                    error!(game = %entry.game, %error, "a game of a removed computer stays until the next start");
                }
            }
        }
        Ok(true)
    }

    /// Adds games of a paired computer, and calls `on_added` with each, or with the entry that
    /// the library has of it already. Stops at the first that cannot be written.
    pub fn add_computer_games(
        &self,
        computer: &ComputerId,
        games: &[ComputerGame],
        mut on_added: impl FnMut(Game),
    ) -> Result<()> {
        let _commit = lock(&self.commit_lock);
        let added = SystemTime::now();
        let mut known: HashMap<u32, GameId> = self
            .computer_games(computer)?
            .into_iter()
            .map(|entry| (entry.number, entry.game))
            .collect();
        for game in games {
            let there = match known.get(&game.number) {
                Some(id) => self.game(id)?,
                None => None,
            };
            let entry = match there {
                Some(there) => there,
                None => self.add_computer_game(computer, game, added)?,
            };
            known.insert(game.number, entry.id);
            on_added(entry);
        }
        Ok(())
    }

    /// The caller holds `commit_lock`.
    fn add_computer_game(
        &self,
        computer: &ComputerId,
        game: &ComputerGame,
        added: SystemTime,
    ) -> Result<Game> {
        if !self.computer_dir(computer).try_exists()? {
            return Err(Error::NotPaired);
        }
        let content = Content {
            computer: computer.to_string(),
            number: game.number,
            title: sanitize(&game.title),
        };
        let cover = game.cover.as_deref().filter(|cover| is_shown(cover));
        let console = self.console();
        let size = cover.map_or(0, <[u8]>::len) as u64;
        if self.free_at(&console)? < size.saturating_add(Place::Console.reserve()) {
            return Err(io::Error::from(io::ErrorKind::StorageFull).into());
        }
        let staging = console.incoming_dir().join("computer");
        remove_if_there(&staging)?;
        fs::create_dir(&staging)?;
        let staging = Staging::of(staging);
        write_file(&staging.path().join(CONTENT), content.text()?.as_bytes())?;
        if let Some(cover) = cover {
            write_file(&staging.path().join(ArtFormat::Png.file_name()), cover)?;
        }
        let id = self.free_id(&content)?;
        let installed = content.installed(id, cover.map(|_| ArtFormat::Png), added);
        self.put_in_place(&installed, None, &console, staging, None)
    }

    /// The id for a new entry: that of its title, so that a game removed and added again has
    /// its history, unless another game of that title on the computer is in the library.
    fn free_id(&self, content: &Content) -> Result<GameId> {
        let mut copy = 0;
        loop {
            let id = GameId::of_computer_game(&content.computer, &content.title, copy);
            if !self.is_in_library(&id)? {
                return Ok(id);
            }
            copy += 1;
        }
    }

    /// The entries of the library that a computer runs, in no particular order.
    pub fn computer_games(&self, computer: &ComputerId) -> Result<Vec<ComputerEntry>> {
        let games = self.games()?.into_iter();
        Ok(games
            .filter(|game| game.computer == Some(*computer))
            .filter_map(|game| self.entry(game.id))
            .collect())
    }

    /// Which game of a computer an entry of the library is; none when it is of no computer.
    pub fn computer_game(&self, id: &GameId) -> Result<Option<ComputerEntry>> {
        let game = self.game(id)?;
        Ok(game
            .filter(|game| game.system == SystemId::Remote)
            .and_then(|game| self.entry(game.id)))
    }

    fn entry(&self, game: GameId) -> Option<ComputerEntry> {
        let content = Content::read(&self.console().game_dir(&game))?;
        Some(ComputerEntry {
            game,
            computer: content.computer()?,
            number: content.number,
            title: content.title,
        })
    }

    /// Follows what a computer offers now, by number and title: an entry whose number is gone
    /// takes that of the game with its title, if one game alone has it. Returns the entries
    /// that changed.
    pub fn follow_computer_games(
        &self,
        computer: &ComputerId,
        offered: &[(u32, &str)],
    ) -> Result<Vec<GameId>> {
        let _commit = lock(&self.commit_lock);
        let numbers: HashSet<u32> = offered.iter().map(|&(number, _)| number).collect();
        let (there, gone): (Vec<_>, Vec<_>) = self
            .computer_games(computer)?
            .into_iter()
            .partition(|entry| numbers.contains(&entry.number));
        let mut taken: HashSet<u32> = there.iter().map(|entry| entry.number).collect();
        let mut changed = Vec::new();
        for entry in gone {
            let mut same = offered
                .iter()
                .filter(|(_, title)| sanitize(title) == entry.title);
            let (Some(&(number, _)), None) = (same.next(), same.next()) else {
                continue;
            };
            if !taken.insert(number) {
                continue;
            }
            info!(game = %entry.game, number, "a game of a computer has another number");
            let content = Content {
                computer: entry.computer.to_string(),
                number,
                title: entry.title,
            };
            let dir = self.console().game_dir(&entry.game);
            replace_file(&dir, CONTENT, content.text()?.as_bytes())?;
            changed.push(entry.game);
        }
        Ok(changed)
    }

    /// Gives an entry the cover that its computer has now, and returns the game. None when it
    /// is no longer in the library, or when the console cannot show the cover.
    pub fn set_computer_cover(&self, id: &GameId, cover: &[u8]) -> Result<Option<Game>> {
        let _commit = lock(&self.commit_lock);
        if self.computer_game(id)?.is_none() || !is_shown(cover) {
            return Ok(None);
        }
        let dir = self.console().game_dir(id);
        replace_file(&dir, &ArtFormat::Png.file_name(), cover)?;
        self.db().execute(
            "UPDATE games SET cover = ?2 WHERE id = ?1",
            params![id.to_string(), ArtFormat::Png.extension()],
        )?;
        self.game(id)
    }

    /// Creates the directories of the computers, deletes what a power cut left of pairings and
    /// removals, and removes the games of a computer that is gone. What cannot be deleted is
    /// logged, and does not keep the library from opening.
    pub(crate) fn complete_computer_removals(&self) -> Result<()> {
        for entry in fs::read_dir(self.incoming_computers())? {
            let path = entry?.path();
            if let Err(error) = remove_if_there(&path) {
                error!(path = %path.display(), %error, "cannot delete what is left of a computer");
            }
        }
        for game in self.games()? {
            let Some(computer) = game.computer else {
                continue;
            };
            if self.computer_dir(&computer).try_exists()? {
                continue;
            }
            info!(game = %game.id, %computer, "completing the removal of a computer");
            if let Err(error) = self.uninstall(&game.id) {
                error!(game = %game.id, %error, "cannot remove a game of a removed computer");
            }
        }
        Ok(())
    }

    fn incoming_computers(&self) -> PathBuf {
        incoming(self.computers_dir())
    }

    /// The ids that name the directories of paired computers.
    fn computer_ids(&self) -> Result<Vec<ComputerId>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(self.computers_dir())? {
            let name = entry?.file_name();
            match name.to_str().map(str::parse) {
                Some(Ok(id)) => ids.push(id),
                _ if name == INCOMING => {}
                _ => warn!(?name, "not a paired computer; left in place"),
            }
        }
        Ok(ids)
    }
}

impl Content {
    fn text(&self) -> io::Result<String> {
        toml::to_string(self).map_err(io::Error::other)
    }
}

/// Creates the directory of the computers, `dir`, which holds private keys.
pub(crate) fn create_dirs(dir: &Path) -> io::Result<()> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(incoming(dir))
}

fn incoming(computers: &Path) -> PathBuf {
    computers.join(INCOMING)
}

fn read_limited(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?
        .take(TEXT_LIMIT)
        .read_to_string(&mut text)?;
    Ok(text)
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> io::Result<T> {
    let text = read_limited(path)?;
    toml::from_str(&text).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Writes a new file durably, but for its name, which only its owner reads.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Puts a file in the place of the one called `name` in `dir`, in one step.
fn replace_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let path = dir.join(name);
    let partial = path.with_extension(PARTIAL_COVER);
    write_file(&partial, bytes)?;
    fs::rename(&partial, &path)?;
    sync_dir(dir)
}
