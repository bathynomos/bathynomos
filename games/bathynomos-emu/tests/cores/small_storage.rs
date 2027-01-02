//! A storage that a test can fill.

use std::io::{ErrorKind, Write as _};
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, ensure};
use bathynomos_games::SystemId;
use rustix::process::Signal;
use tempfile::NamedTempFile;

use crate::support::harness::{Game, Session, wait_until};
use crate::{manifest, run_by};

/// The size of the storage of [`run_on_small_storage`], in bytes.
const SMALL_STORAGE: u64 = 64 << 20;

/// Runs the test `name` as [`run_alone`](crate::run_alone) does, with a small storage of its
/// own for temporary files, and the cache that a unit has on it.
pub fn run_on_small_storage(name: &str) -> anyhow::Result<()> {
    run_with(name, None)
}

/// The same, for a test that starts the game host: it is told of the saves of `system` as
/// the unit of a game of `engine` tells it.
pub fn run_host_on_small_storage(engine: &str, system: SystemId, name: &str) -> anyhow::Result<()> {
    let engine = manifest(engine)?;
    let saves = engine.saves(system).context("no saves in the manifest")?;
    run_with(name, Some(saves.environment()))
}

fn run_with(name: &str, environment: Option<(&str, String)>) -> anyhow::Result<()> {
    let storage = tempfile::tempdir()?;
    let mut test = Command::new("unshare");
    test.args(["--user", "--map-root-user", "--mount", "sh", "-c"])
        .arg(r#"mount -t tmpfs -o "size=$0" tmpfs "$TMPDIR" && exec "$@""#)
        .arg(SMALL_STORAGE.to_string())
        .arg(std::env::current_exe()?)
        .env("TMPDIR", storage.path())
        .env("CACHE_DIRECTORY", storage.path().join("cache"))
        .envs(environment);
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

/// Checks that the shell is told while the storage is full, and no longer once it has room, of
/// the game that `start` starts; and that one which ends on a full storage says so.
pub fn check_told(start: impl Fn(&Session) -> anyhow::Result<Game>) -> anyhow::Result<()> {
    let session = Session::start()?;
    // A session is in /tmp, whatever `TMPDIR` says.
    let saves = tempfile::tempdir()?;
    std::os::unix::fs::symlink(saves.path(), session.dir().join("saves"))?;
    let mut game = start(&session)?;
    let client = game.connect()?;
    ensure!(client.save_error()?.is_empty(), "log:\n{}", game.log());
    let told = || client.save_error().is_ok_and(|error| error == "no-space");

    let filler = Filler::fill(saves.path())?;
    wait_until(told, "the full storage during play")?;
    client.pause()?;
    ensure!(told(), "log:\n{}", game.log());
    drop(filler);
    client.pause()?;
    ensure!(client.save_error()?.is_empty(), "log:\n{}", game.log());

    let _filler = Filler::fill(saves.path())?;
    game.signal(Signal::TERM)?;
    ensure!(game.exit_code()? == 7, "log:\n{}", game.log());
    Ok(())
}
