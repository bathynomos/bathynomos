//! Writing files so that a power cut leaves the old state or the new one.

use std::fs::{self, File};
use std::io;
use std::path::Path;

/// Bytes of the disk that saves leave free, for the database and for the rest of the machine.
pub(crate) const RESERVE: u64 = 128 << 20;

/// Bytes that games leave free: the rest of them is for saves, which a disk full of games
/// must not keep out.
pub(crate) const RESERVE_OF_GAMES: u64 = 1 << 30;

/// Makes the names in `directory` durable.
pub(crate) fn sync_dir(directory: &Path) -> io::Result<()> {
    File::open(directory)?.sync_all()
}

/// Gives the finished and synced file or directory `from` its name `to`, durably. Both are
/// on the same file system.
pub(crate) fn put(from: &Path, to: &Path) -> io::Result<()> {
    fs::rename(from, to)?;
    match to.parent() {
        Some(parent) => sync_dir(parent),
        None => Ok(()),
    }
}

/// Bytes that can still be written on the file system of `path` so that `reserve` stay free.
pub(crate) fn room(path: &Path, reserve: u64) -> io::Result<u64> {
    Ok(free(path)?.saturating_sub(reserve))
}

/// Bytes to free on the file system of `path` before `needed` can be written there and
/// `reserve` stay free.
pub(crate) fn lacking(path: &Path, needed: u64, reserve: u64) -> io::Result<u64> {
    Ok(needed.saturating_add(reserve).saturating_sub(free(path)?))
}

fn free(path: &Path) -> io::Result<u64> {
    let space = rustix::fs::statvfs(path)?;
    Ok(space.f_bavail.saturating_mul(space.f_frsize))
}
