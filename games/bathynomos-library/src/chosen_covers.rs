//! The covers that the player chose, and the pictures of a drive to choose from.
//!
//! ```text
//! <data>/library/chosen-covers/<game id>.<sha256>.<png|jpg>
//! ```
//!
//! The name changes with the picture, so that what shows it never takes one for the other.
//! A file is there before the row that names it, and goes after it.

use std::collections::BinaryHeap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};

use bathynomos_games::GameId;
use rusqlite::{OptionalExtension as _, params};
use tracing::warn;

use crate::cover::{ArtFormat, COVER_LIMIT};
use crate::format;
use crate::interrupt::Interrupt;
use crate::library::{Error, Library, Result, lock, sync_dir};
use crate::title;
use crate::whole::{digest, hexadecimal, read_whole, write_new};

pub(crate) const CHOSEN_COVERS: &str = "chosen-covers";

/// Deepest folder of a drive whose pictures are listed, as for its games.
const MAX_DEPTH: usize = bathynomos_game_files::scan::MAX_DEPTH;

/// Most pictures shown to choose from, and most looked at for them, the best ones.
const MOST_SHOWN: usize = 500;
const MOST_LOOKED_AT: usize = 5000;

impl Library {
    /// Gives a game the cover that the player chose, or its own again for `None`. False for a
    /// picture that cannot be a cover.
    pub fn choose_cover(&self, id: &GameId, picture: Option<&[u8]>) -> Result<bool> {
        let _commit = lock(&self.commit_lock);
        if !self.is_in_library(id)? {
            return Err(Error::NotInLibrary);
        }
        let Some(picture) = picture else {
            self.forget_chosen_cover(id)?;
            return Ok(true);
        };
        let Some(art) = ArtFormat::of(picture) else {
            return Ok(false);
        };
        let file = file_name(id, art, picture);
        let before = self.chosen_cover_of(id)?;
        let path = self.chosen_cover_path(&file);
        if before.as_ref() == Some(&file) && path.exists() {
            return Ok(true);
        }
        // What a crash left of the same choice.
        remove_if_there(&path)?;
        write_new(&path, picture)?;
        sync_dir(&self.root().join(CHOSEN_COVERS))?;
        self.db().execute(
            "INSERT OR REPLACE INTO chosen_covers (game, file) VALUES (?1, ?2)",
            params![id.to_string(), file],
        )?;
        if let Some(before) = before.filter(|before| *before != file) {
            self.delete_chosen_file(&before);
        }
        Ok(true)
    }

    /// Calls `show` with each picture of the file systems mounted at `mounts` that can be the
    /// cover of a game, those named after it first, until `interrupt` is set. The one that it
    /// has already is left out. Reads the drive: call it off the UI thread.
    pub fn show_pictures(
        &self,
        id: &GameId,
        mounts: &[PathBuf],
        interrupt: &Interrupt,
        mut show: impl FnMut(PathBuf),
    ) -> Result<()> {
        let game = self.game(id)?.ok_or(Error::NotInLibrary)?;
        let chosen = self.chosen_cover_of(id)?;
        let is_another = |picture: &[u8]| match (&chosen, ArtFormat::of(picture)) {
            (Some(chosen), Some(art)) => *chosen != file_name(id, art, picture),
            (None, art) => art.is_some(),
            (Some(_), None) => false,
        };
        pictures_of(mounts, &game.title, interrupt)
            .into_iter()
            .take_while(|_| interrupt.get().is_none())
            .filter(|path| read_picture(path).is_some_and(|picture| is_another(&picture)))
            .take(MOST_SHOWN)
            .for_each(&mut show);
        Ok(())
    }

    pub(crate) fn chosen_cover_path(&self, file: &str) -> PathBuf {
        self.root().join(CHOSEN_COVERS).join(file)
    }

    pub(crate) fn forget_chosen_cover(&self, id: &GameId) -> Result<()> {
        let Some(file) = self.chosen_cover_of(id)? else {
            return Ok(());
        };
        let forget = "DELETE FROM chosen_covers WHERE game = ?1";
        self.db().execute(forget, [id.to_string()])?;
        self.delete_chosen_file(&file);
        Ok(())
    }

    /// Deletes the files that no row names, which a crash or a damaged database left.
    pub(crate) fn delete_stray_chosen_covers(&self) -> Result<()> {
        for entry in fs::read_dir(self.root().join(CHOSEN_COVERS))? {
            let name = entry?.file_name();
            let name = name.to_string_lossy();
            let is_named: bool = self.db().query_row(
                "SELECT EXISTS (SELECT 1 FROM chosen_covers WHERE file = ?1)",
                [&name],
                |row| row.get(0),
            )?;
            if !is_named {
                self.delete_chosen_file(&name);
            }
        }
        Ok(())
    }

    fn chosen_cover_of(&self, id: &GameId) -> Result<Option<String>> {
        let file = "SELECT file FROM chosen_covers WHERE game = ?1";
        Ok(self
            .db()
            .query_row(file, [id.to_string()], |row| row.get(0))
            .optional()?)
    }

    fn delete_chosen_file(&self, file: &str) {
        let path = self.chosen_cover_path(file);
        if let Err(error) = remove_if_there(&path) {
            warn!(path = %path.display(), %error, "cannot delete a cover");
        }
    }
}

fn file_name(id: &GameId, art: ArtFormat, picture: &[u8]) -> String {
    let sha256 = hexadecimal(&digest(picture));
    format!("{id}.{sha256}.{}", art.extension())
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// The content of a picture that can be a cover. Reads the drive: call it off the UI thread.
pub fn read_picture(path: &Path) -> Option<Vec<u8>> {
    let picture = read_whole(path, COVER_LIMIT)
        .inspect_err(|error| warn!(path = %path.display(), %error, "cannot read a picture"))
        .ok()?;
    ArtFormat::of(&picture).is_some().then_some(picture)
}

/// The pictures of the file systems mounted at `mounts`, those named after the game called
/// `title` first, [`MOST_LOOKED_AT`] at most. Empty once `interrupt` is set.
fn pictures_of(mounts: &[PathBuf], title: &str, interrupt: &Interrupt) -> Vec<PathBuf> {
    let words = words_of(title);
    let mut found = BinaryHeap::new();
    let mut folders: Vec<_> = mounts.iter().map(|mount| (mount.clone(), 0)).collect();
    while let Some((folder, depth)) = folders.pop() {
        if interrupt.get().is_some() {
            return Vec::new();
        }
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                warn!(path = %folder.display(), %error, "cannot list a folder of a drive");
                continue;
            }
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name.as_bytes().starts_with(b".") {
                continue;
            }
            if kind.is_dir() && depth < MAX_DEPTH {
                folders.push((entry.path(), depth + 1));
            } else if kind.is_file() && is_picture(&name) {
                let name = name.to_string_lossy().into_owned();
                let is_named = holds(&words_of(&title::clean(format::stem(&name))), &words);
                found.push((!is_named, name.to_lowercase(), entry.path()));
                if found.len() > MOST_LOOKED_AT {
                    found.pop();
                }
            }
        }
    }
    let found = found.into_sorted_vec().into_iter();
    found.map(|(_, _, path)| path).collect()
}

fn is_picture(name: &OsStr) -> bool {
    name.to_str().and_then(ArtFormat::of_name).is_some()
}

/// The words of a title, without case or punctuation.
fn words_of(title: &str) -> Vec<String> {
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Whether the words of `title` follow one another in `name`.
fn holds(name: &[String], title: &[String]) -> bool {
    !title.is_empty() && name.windows(title.len()).any(|words| words == title)
}
