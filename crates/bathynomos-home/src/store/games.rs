//! The games, as other devices ask for them and send them: those of the service's own store
//! and those of the directory that its owner names.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Read as _};
use std::time::SystemTime;

use bathynomos_peer::{
    GameKey, GameOffer, ListedGame, SMALL_FILE, SMALL_FILES_BYTES, StoreError, StoreResult,
};
use bathynomos_save::{Contents, Digest, Entry};
use serde_json::{Map, Value};

use crate::games::{self, Description, Error, Games, Offer};
use crate::shelf::{self, OpenError, Shelf};

pub(super) fn own_key(key: &GameKey) -> games::GameKey {
    games::GameKey {
        id: key.game,
        version: key.version,
    }
}

pub(super) fn peer_key(key: &games::GameKey) -> GameKey {
    GameKey {
        game: key.id,
        version: key.version,
    }
}

/// The games that the service has, each once, the ones that only pass through left out. A game
/// of both places is told as the service keeps it.
pub(super) fn list(
    games: &Games,
    shelf: Option<&Shelf>,
    covers: &impl Fn(&GameKey) -> Option<Digest>,
) -> StoreResult<Vec<ListedGame>> {
    let mut listed = BTreeMap::new();
    if let Some(shelf) = shelf {
        for game in shelf.list().games() {
            let game = from_shelf(game, covers);
            listed.insert(game.key.clone(), game);
        }
    }
    for game in games.list()?.games {
        if !game.is_passing {
            let game = from_store(&game, covers);
            listed.insert(game.key.clone(), game);
        }
    }
    Ok(listed.into_values().collect())
}

/// What goes to another device of a game, one that passes through included: whoever asked for
/// it is to have it.
pub(super) fn offer(
    games: &Games,
    shelf: Option<&Shelf>,
    key: &GameKey,
    covers: &impl Fn(&GameKey) -> Option<Digest>,
) -> StoreResult<Option<GameOffer>> {
    let own = own_key(key);
    let stored = games
        .list()?
        .games
        .into_iter()
        .find(|game| game.key() == own);
    if let Some(game) = stored {
        return match games.contents(&own) {
            Ok((contents, record)) => Ok(Some(GameOffer {
                listed: from_store(&game, covers),
                contents,
                record,
            })),
            Err(Error::NotHere) => Ok(None),
            Err(error) => Err(error.into()),
        };
    }
    let list = shelf.map(Shelf::list);
    let game = list
        .as_ref()
        .and_then(|list| list.game(&key.game, &key.version));
    Ok(game.map(|game| offer_to_import(from_shelf(game, covers), game.contents().clone())))
}

/// The offer of a game of the named directory. Its files are those that an import takes, not
/// those of a game in a library: this is the one place to say so to the console.
fn offer_to_import(listed: ListedGame, contents: Contents) -> GameOffer {
    GameOffer {
        listed,
        contents,
        record: Map::<String, Value>::new(),
    }
}

/// Whether a game can be offered, one that only passes through included.
pub(super) fn is_here(games: &Games, shelf: Option<&Shelf>, key: &GameKey) -> bool {
    let is_on_the_shelf = |shelf: &Shelf| shelf.list().game(&key.game, &key.version).is_some();
    games.contents(&own_key(key)).is_ok() || shelf.is_some_and(is_on_the_shelf)
}

/// Opens a file of a game that is offered.
pub(super) fn source(
    games: &Games,
    shelf: Option<&Shelf>,
    key: &GameKey,
    digest: &Digest,
) -> StoreResult<File> {
    match games.open_file(&own_key(key), digest) {
        Err(Error::NotHere) => {}
        opened => return Ok(opened?),
    }
    let shelf = shelf.ok_or(StoreError::Gone)?;
    let list = shelf.list();
    let game = list.game(&key.game, &key.version).ok_or(StoreError::Gone)?;
    let is_it =
        |entry: &Entry| matches!(entry, Entry::File { digest: found, .. } if found == digest);
    let (path, _) = game
        .contents()
        .entries()
        .find(|(_, entry)| is_it(entry))
        .ok_or(StoreError::Gone)?;
    Ok(shelf.open_file(&key.game, &key.version, path, 0)?)
}

/// The bytes of small files of a game that is offered, one file after the other.
pub(super) fn small_files(
    games: &Games,
    shelf: Option<&Shelf>,
    key: &GameKey,
    digests: &[Digest],
) -> StoreResult<Vec<u8>> {
    let own = own_key(key);
    match games.contents(&own) {
        Err(Error::NotHere) => {}
        there => {
            let (contents, _) = there?;
            return read_small(&contents, digests, |digest, _| {
                Ok(games.open_file(&own, digest)?)
            });
        }
    }
    let shelf = shelf.ok_or(StoreError::Gone)?;
    let list = shelf.list();
    let game = list.game(&key.game, &key.version).ok_or(StoreError::Gone)?;
    read_small(game.contents(), digests, |_, path| {
        Ok(shelf.open_file(&key.game, &key.version, path, 0)?)
    })
}

/// The bytes of small files of `contents`, which `open` opens by their digests and their paths.
/// Each has the size that the offer tells, whatever became of it since.
pub(super) fn read_small(
    contents: &Contents,
    digests: &[Digest],
    open: impl Fn(&Digest, &str) -> StoreResult<File>,
) -> StoreResult<Vec<u8>> {
    let files: HashMap<&Digest, (&str, u64)> = contents
        .entries()
        .filter_map(|(path, entry)| match entry {
            Entry::File { digest, size, .. } => Some((digest, (path, *size))),
            _ => None,
        })
        .collect();
    let mut bytes = Vec::new();
    for digest in digests {
        let (path, size) = *files.get(digest).ok_or(StoreError::Gone)?;
        let end = bytes.len() as u64 + size;
        if size > SMALL_FILE || end > SMALL_FILES_BYTES {
            return Err(StoreError::Other("too much for one answer".to_owned()));
        }
        open(digest, path)?
            .take(size)
            .read_to_end(&mut bytes)
            .map_err(StoreError::Io)?;
        bytes.resize(usize::try_from(end).map_err(io::Error::other)?, 0);
    }
    Ok(bytes)
}

/// The cover of a game, as large as it is.
pub(super) fn cover(
    games: &Games,
    shelf: Option<&Shelf>,
    key: &GameKey,
) -> StoreResult<Option<Vec<u8>>> {
    match games.cover(&own_key(key)) {
        Err(Error::NotHere) => {}
        cover => return Ok(cover?),
    }
    match shelf.map(|shelf| shelf.cover(&key.game, &key.version)) {
        None | Some(Err(OpenError::Changed)) => Ok(None),
        Some(cover) => Ok(cover?),
    }
}

/// The offer as the store of the games takes it.
pub(super) fn to_store(offer: GameOffer) -> Offer {
    let GameOffer {
        listed,
        contents,
        record,
    } = offer;
    let mut game = Description::new(listed.key.game, listed.title, listed.system);
    game.save_format = listed.save_format;
    Offer {
        game,
        contents,
        additions: record,
    }
}

fn from_store(game: &games::Game, covers: &impl Fn(&GameKey) -> Option<Digest>) -> ListedGame {
    let key = peer_key(&game.key());
    ListedGame {
        cover: covers(&key),
        key,
        title: game.description.title.clone(),
        system: game.description.system.clone(),
        size: game.size,
        added: i64::try_from(game.added).unwrap_or(i64::MAX),
        save_format: game.description.save_format.clone(),
    }
}

fn from_shelf(game: &shelf::Game, covers: &impl Fn(&GameKey) -> Option<Digest>) -> ListedGame {
    let key = GameKey {
        game: game.id(),
        version: game.version(),
    };
    let added = game.added().duration_since(SystemTime::UNIX_EPOCH);
    ListedGame {
        cover: covers(&key),
        key,
        title: game.title().to_owned(),
        system: game.system().to_string(),
        size: game.size(),
        added: added.map_or(0, |since| {
            i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
        }),
        save_format: None,
    }
}

impl From<Error> for StoreError {
    fn from(error: Error) -> Self {
        match error {
            Error::Io(error) => super::from_io(error),
            Error::WrongDigest => Self::Damaged,
            Error::NotHere | Error::NoSuchFile | Error::Changed | Error::Ended => Self::Gone,
            error @ (Error::Offset(_) | Error::Cover | Error::Busy) => {
                Self::Other(error.to_string())
            }
        }
    }
}

impl From<OpenError> for StoreError {
    fn from(error: OpenError) -> Self {
        match error {
            OpenError::Changed => Self::Gone,
            OpenError::Unreadable(error) => Self::Io(error),
        }
    }
}

impl From<shelf::Error> for StoreError {
    fn from(error: shelf::Error) -> Self {
        match error {
            shelf::Error::Directory(error) => Self::Io(error),
            shelf::Error::Digests(error) => super::from_sql(error),
        }
    }
}
