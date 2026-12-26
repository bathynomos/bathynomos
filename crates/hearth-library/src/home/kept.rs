//! A save that is not the current one: an earlier one, one that waits for the player's
//! choice, or one that is carried for another console.
//!
//! ```text
//! save.json         what it is: its game, its record, and what it holds
//! files/<digest>    its files, each once
//! ```
//!
//! The files are kept by their digests, not laid out as the game has them. A link or a mark
//! of an overlay is then only a word in the description until the save takes its place, and
//! two saves with a file in common share it by a hard link. Nothing is ever written in a file
//! once it is there.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::{PermissionsExt as _, symlink};
use std::path::{Path, PathBuf};

use hearth_peer::SaveOffer;
use hearth_save::{Contents, Digest, Entry};
use rustix::fs::{CWD, FileType, Mode, XattrFlags, mknodat, setxattr};

use crate::saves::write_json;
use crate::whole::read_whole;

const SAVE_FILE: &str = "save.json";
pub(super) const FILES_DIR: &str = "files";

/// Largest description read. One entry takes some two hundred bytes.
const SAVE_FILE_LIMIT: u64 = 64 * 1024 * 1024;

/// What an overlay reads on a directory that hides the one below it.
const OPAQUE: &str = "user.overlay.opaque";

pub(crate) struct KeptSave {
    pub directory: PathBuf,
    pub offer: SaveOffer,
}

impl KeptSave {
    pub fn read(directory: PathBuf) -> io::Result<Self> {
        let text = read_whole(&directory.join(SAVE_FILE), SAVE_FILE_LIMIT)?;
        Ok(Self {
            offer: serde_json::from_slice(&text)?,
            directory,
        })
    }

    /// Copies the save in `save_dir`, which `offer` describes, to the empty directory
    /// `directory`. A file that `held` finds in another kept save is linked instead.
    pub fn copy(
        save_dir: &Path,
        offer: SaveOffer,
        directory: PathBuf,
        held: impl Fn(&Digest) -> Option<PathBuf>,
    ) -> io::Result<Self> {
        let files = directory.join(FILES_DIR);
        fs::create_dir(&files)?;
        for (path, entry) in offer.contents.entries() {
            let Entry::File { digest, .. } = entry else {
                continue;
            };
            let kept = files.join(digest.to_string());
            if kept.try_exists()? {
                continue;
            }
            let is_linked = held(digest).is_some_and(|other| fs::hard_link(other, &kept).is_ok());
            if !is_linked {
                fs::copy(save_dir.join(path), &kept)?;
            }
        }
        let kept = Self { directory, offer };
        kept.describe()?;
        Ok(kept)
    }

    /// Writes what the save is, after its files.
    pub fn describe(&self) -> io::Result<()> {
        write_json(&self.directory, SAVE_FILE, &self.offer)
    }

    pub fn file(&self, digest: &Digest) -> PathBuf {
        file_in(&self.directory, digest)
    }

    /// Lays the save out in the empty directory `to`, as the game has it.
    pub fn lay_out(&self, to: &Path) -> io::Result<()> {
        lay_out(&self.offer.contents, to, |digest, _, path| {
            fs::copy(self.file(digest), path).map(drop)
        })
    }

    /// Checks that every file is there with its size.
    pub fn is_whole(&self) -> bool {
        self.offer.contents.files().iter().all(|(digest, size)| {
            fs::metadata(self.file(digest)).is_ok_and(|file| file.is_file() && file.len() == *size)
        })
    }
}

/// Lays `contents` out in the empty directory `to`. `put` makes the file with a digest at a
/// path, and is told whether it is a program.
pub(super) fn lay_out(
    contents: &Contents,
    to: &Path,
    mut put: impl FnMut(&Digest, bool, &Path) -> io::Result<()>,
) -> io::Result<()> {
    // A directory comes before what is in it, in the order of the paths.
    for (path, entry) in contents.entries() {
        let path = to.join(path);
        match entry {
            Entry::Directory { is_opaque } => {
                fs::create_dir(&path)?;
                if *is_opaque {
                    setxattr(&path, OPAQUE, b"y", XattrFlags::CREATE)?;
                }
            }
            Entry::File {
                digest,
                is_executable,
                ..
            } => {
                put(digest, *is_executable, &path)?;
                let mode = if *is_executable { 0o755 } else { 0o644 };
                fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
            }
            Entry::Link { target } => symlink(target, &path)?,
            Entry::Hidden => {
                mknodat(CWD, &path, FileType::CharacterDevice, Mode::empty(), 0)?;
            }
        }
    }
    Ok(())
}

/// The file with this digest of the save that is kept in `directory`.
pub(super) fn file_in(directory: &Path, digest: &Digest) -> PathBuf {
    directory.join(FILES_DIR).join(digest.to_string())
}

/// Whether the file at `path` has this digest and this size.
pub(super) fn is_file(path: &Path, digest: &Digest, size: u64) -> io::Result<bool> {
    let file = File::open(path)?;
    if file.metadata()?.len() != size {
        return Ok(false);
    }
    Ok(Digest::of_reader(file)? == (*digest, size))
}
