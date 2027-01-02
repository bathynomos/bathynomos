//! The digests of files read before, so that they are not read again.

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use bathynomos_save::Digest;
use rusqlite::{Connection, OptionalExtension as _, params};
use tracing::warn;

use super::sources::Place;
use crate::named::Stamp;

/// The version of the table. A file with another one is replaced.
const VERSION: i64 = 1;

/// What is known of the content of a file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Known {
    Digest(Digest),
    /// It was read, and is damaged.
    Damaged,
}

/// The digests of the files of the directory and of what is in them, by path. Those of
/// files that are gone stay: a share that is not mounted looks like an empty directory, and
/// reading it all again takes hours.
pub(super) struct Digests {
    db: Connection,
    /// Those that the file did not take, as when the disk is full, until the program ends.
    unsaved: HashMap<(PathBuf, Option<Place>), (Stamp, Known)>,
}

impl Digests {
    /// Opens the file at `path`, or makes a new one if it is missing or damaged.
    pub(super) fn open(path: &Path) -> rusqlite::Result<Self> {
        match Self::open_whole(path) {
            Ok(digests) => Ok(digests),
            Err(error) => {
                warn!(path = %path.display(), %error, "the digests of games are read again");
                for suffix in ["", "-wal", "-shm"] {
                    let mut file = OsString::from(path);
                    file.push(suffix);
                    if let Err(error) = fs::remove_file(&file)
                        && error.kind() != io::ErrorKind::NotFound
                    {
                        warn!(path = %path.display(), %error, "cannot delete digests of games");
                    }
                }
                Self::open_whole(path)
            }
        }
    }

    fn open_whole(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        // A digest lost in a power cut is computed again; the file itself stays sound.
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let state: String = db.pragma_query_value(None, "quick_check", |row| row.get(0))?;
        if state != "ok" || ![0, VERSION].contains(&version) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS digests (
                 path BLOB NOT NULL,
                 -- 'file' for the whole of it, 'part' for what it holds from `number` on,
                 -- 'entry' for that of the archive that it is.
                 kind TEXT NOT NULL,
                 number INTEGER NOT NULL,
                 size INTEGER NOT NULL,
                 modified INTEGER NOT NULL,
                 changed INTEGER NOT NULL,
                 sha256 BLOB, -- NULL for a damaged file
                 PRIMARY KEY (path, kind, number)
             ) WITHOUT ROWID",
        )?;
        db.pragma_update(None, "user_version", VERSION)?;
        Ok(Self {
            db,
            unsaved: HashMap::new(),
        })
    }

    /// What is known of the file at `path`, or of what is in it at `place`, as long as the file is as
    /// `stamp` says.
    pub(super) fn get(
        &self,
        path: &Path,
        place: Option<Place>,
        stamp: &Stamp,
    ) -> rusqlite::Result<Option<Known>> {
        if let Some((of, known)) = self.unsaved.get(&(path.to_owned(), place))
            && of == stamp
        {
            return Ok(Some(*known));
        }
        let mut statement = self.db.prepare_cached(
            "SELECT sha256 FROM digests
             WHERE path = ?1 AND kind = ?2 AND number = ?3
                 AND size = ?4 AND modified = ?5 AND changed = ?6",
        )?;
        let (kind, number) = key(place);
        let of = params![
            path.as_os_str().as_bytes(),
            kind,
            number,
            stamp.size.cast_signed(),
            stamp.modified,
            stamp.changed
        ];
        statement
            .query_row(of, |row| {
                let sha256: Option<[u8; 32]> = row.get(0)?;
                Ok(sha256.map_or(Known::Damaged, |sha256| {
                    Known::Digest(Digest::from_bytes(sha256))
                }))
            })
            .optional()
    }

    /// Remembers what a file holds, over a restart too unless the disk is full.
    pub(super) fn put(&mut self, path: &Path, place: Option<Place>, stamp: &Stamp, known: Known) {
        let key = (path.to_owned(), place);
        match self.save(path, place, stamp, known) {
            Ok(()) => {
                self.unsaved.remove(&key);
            }
            Err(error) => {
                if self.unsaved.is_empty() {
                    warn!(%error, "digests of games cannot be saved: a restart reads them again");
                }
                self.unsaved.insert(key, (*stamp, known));
            }
        }
    }

    fn save(
        &self,
        path: &Path,
        place: Option<Place>,
        stamp: &Stamp,
        known: Known,
    ) -> rusqlite::Result<()> {
        let sha256 = match &known {
            Known::Digest(digest) => Some(digest.as_bytes()),
            Known::Damaged => None,
        };
        let mut statement = self
            .db
            .prepare_cached("INSERT OR REPLACE INTO digests VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)")?;
        let (kind, number) = key(place);
        statement.execute(params![
            path.as_os_str().as_bytes(),
            kind,
            number,
            stamp.size.cast_signed(),
            stamp.modified,
            stamp.changed,
            sha256
        ])?;
        Ok(())
    }
}

/// How the table names a place.
fn key(place: Option<Place>) -> (&'static str, i64) {
    match place {
        None => ("file", 0),
        Some(Place::Part(start)) => ("part", start.cast_signed()),
        Some(Place::Entry(index)) => ("entry", (index as u64).cast_signed()),
    }
}
