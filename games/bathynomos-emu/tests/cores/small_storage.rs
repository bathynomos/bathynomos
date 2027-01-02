//! A storage that a test can fill.

use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::process::Command;

use anyhow::ensure;
use tempfile::NamedTempFile;

use crate::run_by;

/// The size of the storage of [`run_on_small_storage`], in bytes.
const SMALL_STORAGE: u64 = 64 << 20;

/// Runs the test `name` as [`run_alone`](crate::run_alone) does, with a small storage of its
/// own for temporary files, and the cache that a unit has on it.
pub fn run_on_small_storage(name: &str) -> anyhow::Result<()> {
    let storage = tempfile::tempdir()?;
    let mut test = Command::new("unshare");
    test.args(["--user", "--map-root-user", "--mount", "sh", "-c"])
        .arg(r#"mount -t tmpfs -o "size=$0" tmpfs "$TMPDIR" && exec "$@""#)
        .arg(SMALL_STORAGE.to_string())
        .arg(std::env::current_exe()?)
        .env("TMPDIR", storage.path())
        .env("CACHE_DIRECTORY", storage.path().join("cache"));
    run_by(test, name)
}

/// A file that takes all the room that a storage has left.
pub struct Filler(NamedTempFile);

impl Filler {
    const PAGE: usize = 4096;

    pub fn fill(directory: &Path) -> anyhow::Result<Filler> {
        // The tests run on a storage made for them, see `run_on_small_storage`.
        let room = rustix::fs::statvfs(directory)?;
        ensure!(
            room.f_blocks * room.f_frsize <= SMALL_STORAGE,
            "not that one"
        );
        let mut file = NamedTempFile::new_in(directory)?;
        loop {
            match file.write_all(&[0; Filler::PAGE]) {
                Ok(()) => {}
                Err(error) if error.kind() == ErrorKind::StorageFull => return Ok(Filler(file)),
                Err(error) => return Err(error.into()),
            }
        }
    }

    /// Leaves room for what a page holds.
    pub fn leave_page(&mut self) -> anyhow::Result<()> {
        let file = self.0.as_file();
        let length = file.metadata()?.len();
        file.set_len(length - Filler::PAGE as u64)?;
        Ok(())
    }
}
