//! Moving a game between the console and the drives for games
//! ([ADR 0057](../../../docs/adr/0057-games-on-a-second-drive.md)).
//!
//! The directory of the game is copied whole before its record changes, and deleted after:
//! a power cut leaves the game in one place, and a leftover that goes when the other one is
//! next reconciled.

use std::collections::{HashMap, hash_map};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, symlink};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use bathynomos_games::GameId;
use rustix::fs::{
    CWD, FileType, Mode, XattrFlags, lgetxattr, lgetxattr_query, llistxattr, llistxattr_query,
    lsetxattr, mknodat,
};
use tracing::{error, info, warn};

use crate::cover::ArtFormat;
use crate::import::{COPY_STAGING, CopyFailure, Failure, ImportEnd, Staging, space};
use crate::interrupt::{Interrupt, Interruption, REMOVAL_REPORTED_WITHIN};
use crate::library::{Error, Game, Library, Result, lock};
use crate::places::{Place, Root};
use crate::scan::Reason;

const BUFFER: usize = 1 << 20;

/// The bytes that a copy leaves in memory at most, so that its progress follows the slower
/// of the two disks.
const SYNC_EVERY: u64 = 64 << 20;

/// How a move ended. The game is where it was unless it is moved.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum MoveEnd {
    Moved(Box<Game>),
    /// The player stopped it.
    Stopped,
    /// One of the two places is a drive that is not connected.
    DriveAway,
    /// The other place has no room for it.
    NotEnoughSpace,
    NotMoved,
}

/// What a move copies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MoveSize {
    /// The bytes of the files.
    pub bytes: u64,
    /// Those they take on the disk of the other place.
    pub room: u64,
}

impl Library {
    /// What moving a game to `place` copies.
    pub fn move_size(&self, id: &GameId, place: Place) -> Result<MoveSize> {
        let from = self.place_of(id)?.ok_or(Error::NotInLibrary)?;
        let from = self.root_of(from).ok_or(Error::DriveAway)?;
        let to = self.root_of(place).ok_or(Error::DriveAway)?;
        Ok(size_of(&Entry::all(&from.game_dir(id))?, &to)?)
    }

    /// Moves a game to `place`, and calls `progress` with the bytes copied and those of the
    /// whole game. Waits for an import to end, as an import waits for it.
    pub fn move_game(
        &self,
        id: &GameId,
        place: Place,
        interrupt: &Interrupt,
        mut progress: impl FnMut(u64, u64),
    ) -> MoveEnd {
        let _import = lock(&self.import_lock);
        self.importing.store(true, Ordering::Relaxed);
        let moved = self.copy_and_switch(id, place, interrupt, &mut progress);
        self.importing.store(false, Ordering::Relaxed);
        match moved {
            Ok(game) => {
                info!(game = %id, ?place, "game moved");
                MoveEnd::Moved(Box::new(game))
            }
            Err(Failure::End(ImportEnd::Interrupted(Interruption::Stopped), _)) => MoveEnd::Stopped,
            Err(
                Failure::Library(Error::DriveAway)
                | Failure::End(ImportEnd::Interrupted(Interruption::DriveRemoved), _),
            ) => MoveEnd::DriveAway,
            Err(
                Failure::Skip(Reason::NotEnoughSpace) | Failure::End(ImportEnd::StorageFull, _),
            ) => MoveEnd::NotEnoughSpace,
            Err(failure) => {
                if let Failure::Library(error) = failure {
                    error!(game = %id, %error, "cannot move a game");
                }
                // A drive that went fails first, and is reported after.
                match interrupt.wait(REMOVAL_REPORTED_WITHIN) {
                    Some(Interruption::Stopped) => MoveEnd::Stopped,
                    Some(Interruption::DriveRemoved) => MoveEnd::DriveAway,
                    None if self.is_away(id, place) => MoveEnd::DriveAway,
                    None => MoveEnd::NotMoved,
                }
            }
        }
    }

    /// Whether the drive of a game, or the one where it goes, is not connected.
    fn is_away(&self, id: &GameId, to: Place) -> bool {
        let from = self.place_of(id).ok().flatten();
        let mut places = from.into_iter().chain([to]);
        places.any(|place| self.root_of(place).is_none())
    }

    fn copy_and_switch(
        &self,
        id: &GameId,
        place: Place,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<Game, Failure> {
        let game = self.game(id)?.ok_or(Error::NotInLibrary)?;
        if game.place == place {
            return Ok(game);
        }
        let from = self.root_of(game.place).ok_or(Error::DriveAway)?;
        let to = self.root_of(place).ok_or(Error::DriveAway)?;
        let version = version_of(&from.game_dir(id))?;
        let entries = Entry::all(&from.game_dir(id))?;
        let size = size_of(&entries, &to)?;
        self.make_room(&to, size.room)?;

        let staging = Staging::create(&to.incoming_dir(), COPY_STAGING)?;
        let mut copied = 0;
        for entry in &entries {
            let read = &mut |bytes| {
                copied += bytes;
                progress(copied, size.bytes);
            };
            entry
                .copy(&from.game_dir(id), staging.path(), interrupt, read)
                .map_err(|failure| failure.at(&from.path))?;
        }
        // Last, so that a folder that nobody may write to is filled first.
        for entry in entries.iter().rev() {
            entry
                .finish(&from.game_dir(id), staging.path())
                .map_err(|error| CopyFailure::Write(error).at(&from.path))?;
        }
        staging
            .sync_all()
            .map_err(|error| CopyFailure::Write(error).at(&from.path))?;

        let _commit = lock(&self.commit_lock);
        // From here on nothing stops it: whoever did it while it waited has the game stay.
        if let Some(interruption) = interrupt.get() {
            return Err(CopyFailure::Interrupted(interruption).at(&from.path));
        }
        if self.place_of(id)? != Some(game.place) {
            return Err(Error::NotInLibrary.into());
        }
        if version_of(&from.game_dir(id))? != version {
            return Err(CopyFailure::Damaged.at(&from.path));
        }
        self.switch(&game, staging, &from, &to)
    }

    /// Puts the copy of a game in its new place, and takes the old one away.
    fn switch(
        &self,
        game: &Game,
        staging: Staging,
        from: &Root,
        to: &Root,
    ) -> Result<Game, Failure> {
        let id = &game.id;
        // The console keeps the cover of a game on a drive, wherever that one is.
        match (&game.cover, from.place, to.place) {
            (Some(cover), Place::Console, Place::Drive(_)) => {
                let art = ArtFormat::of_path(cover);
                if let Some(art) = art.filter(|it| staging.path().join(it.file_name()).exists()) {
                    staging.move_cover(art, &self.cover_path(id, art))?;
                }
            }
            (Some(cover), Place::Drive(_), Place::Console) => {
                staging.keep_cover(cover, None)?;
            }
            _ => {}
        }
        staging.commit(&to.game_dir(id), &to.incoming_dir())?;
        if let Err(error) = self.set_place(id, Some(to.place)) {
            if self.place_of(id)? == Some(from.place)
                && let Err(error) = self.delete_game_dir(id, to)
            {
                warn!(game = %id, %error, "the copy of a game that did not move stays for now");
            }
            return Err(error.into());
        }
        if let Err(error) = self.delete_game_dir(id, from) {
            warn!(game = %id, %error, "what a game left at its old place stays for now");
        }
        if to.place == Place::Console {
            self.delete_cover(id);
        }
        Ok(self.game(id)?.ok_or(Error::NotInLibrary)?)
    }
}

/// Tells the directory of a game from one that took its place, and from itself once something
/// went from it: a new version of the game comes whole, and the previous one leaves alone.
fn version_of(game_dir: &Path) -> io::Result<(u64, i64, i64)> {
    let metadata = fs::metadata(game_dir)?;
    Ok((metadata.ino(), metadata.mtime(), metadata.mtime_nsec()))
}

fn size_of(entries: &[Entry], to: &Root) -> io::Result<MoveSize> {
    let disk = space(&to.path)?;
    let sizes = || entries.iter().map(|entry| entry.size);
    Ok(MoveSize {
        bytes: sizes().fold(0, u64::saturating_add),
        room: sizes()
            .map(|size| disk.taken_by(size))
            .fold(0, u64::saturating_add),
    })
}

/// A file, folder or link in the directory of a game.
struct Entry {
    /// Below that directory.
    path: PathBuf,
    kind: Kind,
    /// Of a file, in bytes.
    size: u64,
}

#[derive(PartialEq, Eq)]
enum Kind {
    File,
    /// Another name of a file that is listed before, at this path.
    HardLink(PathBuf),
    Folder,
    Link,
    /// The mark by which a layer of an installed game hides a file of the one under it.
    Whiteout,
}

impl Entry {
    /// Everything in `dir`, a folder before what it holds.
    fn all(dir: &Path) -> io::Result<Vec<Self>> {
        let mut entries = Vec::new();
        let mut linked = HashMap::new();
        let mut pending = vec![PathBuf::new()];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(dir.join(&folder))? {
                let entry = entry?;
                let path = folder.join(entry.file_name());
                let metadata = entry.metadata()?;
                let file_type = metadata.file_type();
                let kind = if file_type.is_dir() {
                    pending.push(path.clone());
                    Kind::Folder
                } else if file_type.is_symlink() {
                    Kind::Link
                } else if file_type.is_file() && metadata.nlink() > 1 {
                    match linked.entry((metadata.dev(), metadata.ino())) {
                        hash_map::Entry::Occupied(first) => {
                            Kind::HardLink(PathBuf::clone(first.get()))
                        }
                        hash_map::Entry::Vacant(first) => {
                            first.insert(path.clone());
                            Kind::File
                        }
                    }
                } else if file_type.is_file() {
                    Kind::File
                } else if file_type.is_char_device() && metadata.rdev() == 0 {
                    Kind::Whiteout
                } else {
                    return Err(io::Error::other("a game holds something else than files"));
                };
                let size = if kind == Kind::File {
                    metadata.len()
                } else {
                    0
                };
                entries.push(Self { path, kind, size });
            }
        }
        Ok(entries)
    }

    fn copy(
        &self,
        from: &Path,
        to: &Path,
        interrupt: &Interrupt,
        read: &mut dyn FnMut(u64),
    ) -> Result<(), CopyFailure> {
        if let Some(interruption) = interrupt.get() {
            return Err(CopyFailure::Interrupted(interruption));
        }
        let (source, destination) = (from.join(&self.path), to.join(&self.path));
        match &self.kind {
            Kind::Folder => fs::create_dir(destination).map_err(CopyFailure::Write),
            Kind::Link => {
                let target = fs::read_link(source).map_err(CopyFailure::Read)?;
                symlink(target, destination).map_err(CopyFailure::Write)
            }
            Kind::HardLink(first) => {
                fs::hard_link(to.join(first), destination).map_err(CopyFailure::Write)
            }
            Kind::Whiteout => mknodat(
                CWD,
                &destination,
                FileType::CharacterDevice,
                Mode::empty(),
                0,
            )
            .map_err(|error| CopyFailure::Write(error.into())),
            Kind::File => {
                let mut source = File::open(source).map_err(CopyFailure::Read)?;
                let mut destination = File::create_new(destination).map_err(CopyFailure::Write)?;
                let mut buffer = vec![0; BUFFER];
                let (mut copied, mut synced) = (0, 0);
                loop {
                    if let Some(interruption) = interrupt.get() {
                        return Err(CopyFailure::Interrupted(interruption));
                    }
                    let bytes = match source.read(&mut buffer) {
                        Ok(0) if copied == self.size => return Ok(()),
                        // It changed since it was listed.
                        Ok(0) => return Err(CopyFailure::Damaged),
                        Ok(bytes) => bytes,
                        Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                        Err(error) => return Err(CopyFailure::Read(error)),
                    };
                    destination
                        .write_all(&buffer[..bytes])
                        .map_err(CopyFailure::Write)?;
                    copied += bytes as u64;
                    if copied - synced >= SYNC_EVERY {
                        destination.sync_data().map_err(CopyFailure::Write)?;
                        synced = copied;
                    }
                    read(bytes as u64);
                }
            }
        }
    }

    /// Gives the copy the date, the permissions and the attributes of its source.
    fn finish(&self, from: &Path, to: &Path) -> io::Result<()> {
        if matches!(self.kind, Kind::Link | Kind::HardLink(_) | Kind::Whiteout) {
            return Ok(());
        }
        let (source, destination) = (from.join(&self.path), to.join(&self.path));
        let metadata = fs::metadata(&source)?;
        for name in attributes(&source)? {
            let value = attribute(&source, &name)?;
            lsetxattr(&destination, &name, &value, XattrFlags::empty())?;
        }
        File::open(&destination)?.set_modified(metadata.modified()?)?;
        fs::set_permissions(destination, metadata.permissions())
    }
}

/// The names of the attributes that a user may set, of a file.
fn attributes(path: &Path) -> io::Result<Vec<CString>> {
    let mut names = vec![0; llistxattr_query(path)?];
    let length = llistxattr(path, names.as_mut_slice())?;
    names.truncate(length);
    Ok(names
        .split(|&byte| byte == 0)
        .filter(|name| name.starts_with(b"user."))
        .filter_map(|name| CString::new(name).ok())
        .collect())
}

fn attribute(path: &Path, name: &CString) -> io::Result<Vec<u8>> {
    let mut value = vec![0; lgetxattr_query(path, name)?];
    let length = lgetxattr(path, name, value.as_mut_slice())?;
    value.truncate(length);
    Ok(value)
}
