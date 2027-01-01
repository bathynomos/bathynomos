//! The files the shell keeps its own state in, and those that others write for it.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::os::fd::AsFd as _;
use std::path::Path;

use anyhow::Context as _;
use async_io::Async;
use inotify::{Inotify, WatchMask};
use serde::Serialize;
use tempfile::NamedTempFile;

/// Room for a few changes of a directory at once.
const EVENTS: usize = 1024;

/// Writes `content` as TOML in place of `file`, in one step, so that a power
/// cut leaves what was there before or after.
pub(crate) fn replace(file: &Path, content: &impl Serialize) -> io::Result<()> {
    let text = toml::to_string(content).map_err(io::Error::other)?;
    let dir = file.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut new = NamedTempFile::new_in(dir)?;
    new.write_all(text.as_bytes())?;
    new.as_file().sync_all()?;
    new.persist(file)?;
    File::open(dir)?.sync_all()
}

/// Calls `changed` once, then each time that the file at `path` is written or removed.
pub(crate) async fn follow(path: &Path, mut changed: impl FnMut()) -> anyhow::Result<()> {
    let directory = path.parent().context("no directory")?;
    let name = path.file_name();
    fs::create_dir_all(directory).with_context(|| format!("no {}", directory.display()))?;
    let mut inotify = Inotify::init()?;
    inotify.watches().add(
        directory,
        WatchMask::MOVED_TO | WatchMask::CLOSE_WRITE | WatchMask::DELETE,
    )?;
    let readable = Async::new(inotify.as_fd().try_clone_to_owned()?)?;
    changed();
    let mut buffer = [0; EVENTS];
    loop {
        readable.readable().await?;
        let changes = match inotify.read_events(&mut buffer) {
            Ok(mut events) => events.any(|event| event.name == name),
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => false,
            Err(error) => return Err(error.into()),
        };
        if changes {
            changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use futures_util::future::{self, Either};

    use super::*;

    #[test]
    fn a_file_is_read_again_each_time_it_changes() -> anyhow::Result<()> {
        let session = tempfile::tempdir()?;
        let path = session.path().join("bathynomos/machine.toml");
        let (seen, changes) = async_channel::unbounded::<Option<String>>();
        let next = async || {
            let limit = async_io::Timer::after(Duration::from_secs(10));
            match future::select(Box::pin(changes.recv()), limit).await {
                Either::Left((text, _)) => Ok(text?),
                Either::Right(_) => anyhow::bail!("the change was not seen"),
            }
        };
        let changing = async {
            anyhow::ensure!(next().await?.is_none());
            fs::write(path.with_extension("new"), "one")?;
            fs::rename(path.with_extension("new"), &path)?;
            anyhow::ensure!(next().await?.as_deref() == Some("one"));
            fs::remove_file(&path)?;
            anyhow::ensure!(next().await?.is_none());
            Ok(())
        };
        let following = follow(&path, || {
            let _ = seen.try_send(fs::read_to_string(&path).ok());
        });
        async_io::block_on(async {
            match future::select(Box::pin(following), Box::pin(changing)).await {
                Either::Left((ended, _)) => ended.context("no longer follows"),
                Either::Right((changed, _)) => changed,
            }
        })
    }
}
