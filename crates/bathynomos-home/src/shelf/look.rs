//! What a look does with each game that it finds.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_game_files::package::PackageError;
use bathynomos_game_files::scan::FoundGame;
use bathynomos_id::GameId;
use bathynomos_save::{Contents, Digest, Entry};
use tracing::warn;

use super::digests::{Digests, Known};
use super::files::{self, Stamp};
use super::sources::{self, Data, Stoppable};
use super::{Game, SETTLED_AFTER, Sources};

/// Why a look does not offer a game.
#[derive(Debug)]
pub(super) enum Unread {
    Interrupted,
    /// The look read for long enough.
    Later,
    /// Its files changed a moment ago.
    Changed,
    /// It cannot be read, or no other device could keep it, which the log says.
    Unusable,
    Digests(rusqlite::Error),
}

impl From<rusqlite::Error> for Unread {
    fn from(error: rusqlite::Error) -> Self {
        Self::Digests(error)
    }
}

/// The files of a game that a look found.
pub(super) struct Seen {
    sources: Arc<Sources>,
    /// Since when they are the same; `None` once the game may be offered.
    since: Option<Instant>,
}

pub(super) struct Looking<'a> {
    pub now: Instant,
    /// What the look before saw, by the first file of each game.
    pub before: &'a HashMap<PathBuf, Seen>,
    pub seen: &'a mut HashMap<PathBuf, Seen>,
    pub reading: Reading<'a>,
}

impl Looking<'_> {
    /// The game that `found` is, once its files stay the same.
    pub(super) fn offer(&mut self, found: FoundGame) -> Result<Game, Unread> {
        let folder = sources::folder(&found)
            .strip_prefix(self.reading.directory)
            .map_err(|_| Unread::Unusable)?
            .to_owned();
        let place = place_of(&found).ok_or(Unread::Unusable)?;
        let sources = Arc::new(sources_of(&found)?);

        let since = match self.before.get(&place) {
            Some(seen) if seen.sources == sources => seen
                .since
                .filter(|since| self.now.duration_since(*since) < SETTLED_AFTER),
            Some(_) => Some(self.now),
            None if self.reading.knows(&folder, &sources)? => None,
            None => Some(self.now),
        };
        let seen = Seen {
            sources: Arc::clone(&sources),
            since,
        };
        self.seen.insert(place.clone(), seen);
        if since.is_some() {
            return Err(Unread::Changed);
        }

        let contents = self.reading.contents(&folder, &sources)?;
        let (id, version) = self.reading.imported(&found, &folder, &sources)?;
        let added = files::added(&place).map_err(|error| failed(&place, &error))?;
        Ok(Game {
            id,
            version,
            contents,
            added,
            found,
            folder,
            sources,
        })
    }
}

/// The first file of a game, which tells it from the others.
pub(super) fn place_of(found: &FoundGame) -> Option<PathBuf> {
    sources::of(found).first().map(|path| path.to_path_buf())
}

/// The files of `found` as they are now.
fn sources_of(found: &FoundGame) -> Result<Sources, Unread> {
    let mut sources = BTreeMap::new();
    for source in sources::of(found) {
        let path = source.strip_prefix(sources::folder(found)).ok();
        let Some(path) = path.and_then(Path::to_str) else {
            warn!(path = %source.display(), "no other device can keep the name of a file");
            return Err(Unread::Unusable);
        };
        let metadata = fs::symlink_metadata(source).map_err(|error| failed(source, &error))?;
        if !metadata.is_file() {
            return Err(Unread::Changed);
        }
        sources.insert(path.to_owned(), Stamp::of(&metadata));
    }
    Ok(sources)
}

fn failed(path: &Path, error: &io::Error) -> Unread {
    if error.kind() == io::ErrorKind::NotFound {
        return Unread::Changed;
    }
    warn!(path = %path.display(), %error, "cannot read a file of a game");
    Unread::Unusable
}

/// The tree of `files` and of the directories that they are in. Whether a file is executable is
/// left out: it depends on how a share is mounted, and an import does not ask.
fn tree(folder: &Path, files: Vec<(String, Digest, u64)>) -> Result<Contents, Unread> {
    let mut entries = BTreeMap::new();
    for (path, digest, size) in files {
        for (end, _) in path.match_indices('/') {
            let parent = Entry::Directory { is_opaque: false };
            entries.insert(path[..end].to_owned(), parent);
        }
        let entry = Entry::File {
            digest,
            size,
            is_executable: false,
            meaning: None,
        };
        entries.insert(path, entry);
    }
    Contents::try_from(entries).map_err(|error| {
        warn!(folder = %folder.display(), %error, "no other device can keep a game");
        Unread::Unusable
    })
}

/// Reads the files of the directory, those that are not known already.
pub(super) struct Reading<'a> {
    pub directory: &'a Path,
    pub digests: &'a mut Digests,
    pub interrupt: &'a Interrupt,
    /// When to start no more files.
    pub until: Instant,
}

impl Reading<'_> {
    /// Whether an earlier look read all of `sources` as they are, which it did only once they
    /// stayed the same.
    fn knows(&self, folder: &Path, sources: &Sources) -> rusqlite::Result<bool> {
        for (path, stamp) in sources {
            if self.digests.get(&folder.join(path), None, stamp)?.is_none() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// The tree of `sources`, which keep their places.
    fn contents(&mut self, folder: &Path, sources: &Sources) -> Result<Contents, Unread> {
        let mut files = Vec::new();
        for (path, stamp) in sources {
            let digest = self.digest(&folder.join(path), stamp, None)?;
            files.push((path.clone(), digest, stamp.size));
        }
        tree(folder, files)
    }

    /// The id of `found` on a console that imports it, and the digest of what that console
    /// then has: it tells of the game as the service does.
    fn imported(
        &mut self,
        found: &FoundGame,
        folder: &Path,
        sources: &Sources,
    ) -> Result<(GameId, Digest), Unread> {
        let mut files = Vec::new();
        let mut of_id = Vec::new();
        for file in sources::imported(found) {
            let digest = match file.data.written() {
                Some(digest) => digest,
                None => self.data(&file.data, folder, sources)?,
            };
            if file.makes_id {
                of_id.push(*digest.as_bytes());
            }
            files.push((file.path, digest, file.data.size()));
        }
        Ok((GameId::of_files(of_id), tree(folder, files)?.digest()))
    }

    /// The digest of `data`, one of the `sources` of a game or in it.
    fn data(
        &mut self,
        data: &Data<'_>,
        folder: &Path,
        sources: &Sources,
    ) -> Result<Digest, Unread> {
        let path = data.path().strip_prefix(self.directory);
        let path = path.map_err(|_| Unread::Unusable)?;
        let stamp = path.strip_prefix(folder).ok().and_then(Path::to_str);
        let stamp = stamp
            .and_then(|path| sources.get(path))
            .ok_or(Unread::Unusable)?;
        self.digest(path, stamp, Some(data))
    }

    /// The digest of the file at `path` of the directory, or of the `data` in it, if the file
    /// is as `stamp` says once it has been read.
    fn digest(
        &mut self,
        path: &Path,
        stamp: &Stamp,
        data: Option<&Data<'_>>,
    ) -> Result<Digest, Unread> {
        let place = data.and_then(Data::place);
        let known = match self.digests.get(path, place, stamp)? {
            Some(known) => known,
            None => {
                if self.interrupt.get().is_some() {
                    return Err(Unread::Interrupted);
                }
                if Instant::now() >= self.until {
                    return Err(Unread::Later);
                }
                let known = match data.filter(|_| place.is_some()) {
                    Some(data) => self.read_data(data)?,
                    None => self.read(path)?,
                };
                let after = files::open(self.directory, path)
                    .and_then(|file| file.metadata())
                    .map_err(|error| failed(path, &error))?;
                if Stamp::of(&after) != *stamp {
                    return Err(Unread::Changed);
                }
                self.digests.put(path, place, stamp, known);
                known
            }
        };
        match known {
            Known::Digest(digest) => Ok(digest),
            Known::Damaged => Err(Unread::Unusable),
        }
    }

    fn read(&self, path: &Path) -> Result<Known, Unread> {
        files::open(self.directory, path)
            .and_then(|file| Digest::of_reader(Stoppable::new(file, self.interrupt)))
            .map(|(digest, _)| Known::Digest(digest))
            .map_err(|error| match self.interrupt.get() {
                Some(_) => Unread::Interrupted,
                None => failed(path, &error),
            })
    }

    fn read_data(&self, data: &Data<'_>) -> Result<Known, Unread> {
        let path = data.path().display();
        match data.digest(self.interrupt) {
            Ok(digest) => Ok(Known::Digest(digest)),
            Err(_) if self.interrupt.get().is_some() => Err(Unread::Interrupted),
            Err(PackageError::Unreadable) => {
                warn!(%path, "cannot read a game in a file");
                Err(Unread::Unusable)
            }
            Err(reason) => {
                warn!(%path, ?reason, "a game in a file is damaged");
                Ok(Known::Damaged)
            }
        }
    }
}
