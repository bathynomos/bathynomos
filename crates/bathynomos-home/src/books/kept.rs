//! What `home.db` keeps of the files of books.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt as _, OsStringExt as _};
use std::path::PathBuf;

use bathynomos_save::Digest;
use rusqlite::{Connection, OptionalExtension as _, Result, params};

use super::Known;
use crate::named::Stamp;

/// Every file that was read, those that are gone included. One that another version of the
/// service described otherwise is left out, to be read again.
pub(super) fn files(db: &Connection) -> Result<HashMap<PathBuf, Known>> {
    let mut statement = db.prepare_cached(
        "SELECT path, size, modified, changed, digest, about, book, is_named FROM book_files",
    )?;
    let rows = statement.query_map([], |row| {
        let path = PathBuf::from(OsString::from_vec(row.get(0)?));
        let stamp = Stamp {
            size: row.get::<_, i64>(1)?.cast_unsigned(),
            modified: row.get(2)?,
            changed: row.get(3)?,
        };
        let about: Option<String> = row.get(5)?;
        let known = Known {
            stamp,
            digest: Digest::from_bytes(row.get(4)?),
            about: None,
            book: row.get::<_, Option<_>>(6)?.map(Digest::from_bytes),
            is_named: row.get(7)?,
        };
        Ok((path, known, about))
    })?;
    let mut files = HashMap::new();
    for row in rows {
        let (path, known, about) = row?;
        let Ok(about) = about.map(|about| serde_json::from_str(&about)).transpose() else {
            continue;
        };
        files.insert(path, Known { about, ..known });
    }
    Ok(files)
}

/// The digests of every file, those that are gone included.
pub(super) fn digests(db: &Connection) -> Result<HashSet<Digest>> {
    let mut statement = db.prepare_cached("SELECT digest FROM book_files")?;
    let digests = statement.query_map([], |row| row.get(0).map(Digest::from_bytes))?;
    digests.collect()
}

/// The book that has, or once had, this digest.
pub(super) fn book(db: &Connection, digest: &Digest) -> Result<Option<Digest>> {
    db.prepare_cached("SELECT book FROM book_digests WHERE digest = ?1")?
        .query_row([digest.as_bytes()], |row| {
            row.get(0).map(Digest::from_bytes)
        })
        .optional()
}

/// Keeps files that were read, all or none.
pub(super) fn keep(db: &mut Connection, read: &[(PathBuf, Known)]) -> Result<()> {
    if read.is_empty() {
        return Ok(());
    }
    let transaction = db.transaction()?;
    for (path, known) in read {
        let about = known.about.as_ref().map(serde_json::to_string).transpose();
        let about = about.map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        transaction
            .prepare_cached(
                "INSERT OR REPLACE INTO book_files VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            )?
            .execute(params![
                path.as_os_str().as_bytes(),
                known.stamp.size.cast_signed(),
                known.stamp.modified,
                known.stamp.changed,
                known.digest.as_bytes(),
                about,
                known.book.as_ref().map(Digest::as_bytes),
                known.is_named
            ])?;
    }
    transaction.commit()
}

/// Keeps which books files are, and that those had their digests, all or none.
pub(super) fn name(db: &mut Connection, named: &[(PathBuf, Digest, Digest)]) -> Result<()> {
    let transaction = db.transaction()?;
    for (path, digest, book) in named {
        transaction
            .prepare_cached("INSERT OR IGNORE INTO book_digests VALUES (?1, ?2)")?
            .execute([digest.as_bytes(), book.as_bytes()])?;
        transaction
            .prepare_cached("UPDATE book_files SET book = ?2, is_named = TRUE WHERE path = ?1")?
            .execute(params![path.as_os_str().as_bytes(), book.as_bytes()])?;
    }
    transaction.commit()
}

pub(super) fn forget(db: &mut Connection, paths: &[PathBuf]) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let transaction = db.transaction()?;
    for path in paths {
        transaction
            .prepare_cached("DELETE FROM book_files WHERE path = ?1")?
            .execute([path.as_os_str().as_bytes()])?;
    }
    transaction.commit()
}
