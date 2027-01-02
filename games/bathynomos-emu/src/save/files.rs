//! Whether the save files of a core can be read.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read as _};
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use anyhow::Context as _;

/// How much of the files is read, in bytes: two saves of the largest, those of a Wii.
const MOST_READ: u64 = 32 << 20;

/// How many files are opened, more than the saves of a game are made of.
const MOST_OPENED: usize = 1000;

/// Fails when a file under `dir` cannot be read. The smallest are opened first,
/// [`MOST_OPENED`] at most, and read whole up to [`MOST_READ`] in all: many or
/// large ones are what a game installed, which it can install again.
pub fn check(dir: &Path) -> anyhow::Result<()> {
    let mut files = Vec::new();
    list(dir, &mut files)?;
    files.sort_unstable();
    let mut left = MOST_READ;
    for (size, path) in files.into_iter().take(MOST_OPENED) {
        let Some(file) = open(&path)? else {
            continue;
        };
        if let Some(rest) = left.checked_sub(size) {
            left = rest;
            io::copy(&mut file.take(MOST_READ), &mut io::sink())
                .with_context(|| format!("cannot read {}", path.display()))?;
        }
    }
    Ok(())
}

/// Adds the files under `dir` to `files`, with their sizes.
fn list(dir: &Path, files: &mut Vec<(u64, PathBuf)>) -> anyhow::Result<()> {
    let context = || format!("cannot list {}", dir.display());
    for entry in std::fs::read_dir(dir).with_context(context)? {
        let entry = entry.with_context(context)?;
        let path = entry.path();
        if entry.file_type().with_context(context)?.is_dir() {
            list(&path, files)?;
        } else {
            match std::fs::metadata(&path) {
                Ok(metadata) => files.push((metadata.len(), path)),
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => {
                    return Err(error).with_context(|| format!("cannot open {}", path.display()));
                }
            }
        }
    }
    Ok(())
}

/// Opens `path` if it is there and a regular file. Opening without blocking
/// keeps a FIFO from holding the caller.
pub fn open(path: &Path) -> anyhow::Result<Option<File>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("cannot open {}", path.display()));
        }
    };
    Ok(file.metadata()?.is_file().then_some(file))
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use super::*;

    #[test]
    fn a_file_that_cannot_be_opened_or_read_is_found() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let cards = dir.path().join("cards");
        std::fs::create_dir(&cards)?;
        std::fs::write(cards.join("card1"), [1; 128])?;
        check(dir.path())?;
        // A link to itself does not open, for root either, and nothing is
        // mapped where the memory of this process starts.
        for target in ["card2", "/proc/self/mem"] {
            let card = cards.join("card2");
            symlink(target, &card)?;
            assert!(check(dir.path()).is_err(), "{target}");
            std::fs::remove_file(card)?;
        }
        Ok(())
    }

    #[test]
    fn what_is_read_is_bounded() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        // Sparse, and too large to be read in the time of a test.
        File::create(dir.path().join("installed"))?.set_len(1 << 40)?;
        check(dir.path())
    }
}
