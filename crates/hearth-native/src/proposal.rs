//! The saves that an app proposes for the games it was given
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md)).
//!
//! The app can write in the directory at any time, whatever it was asked: it
//! is only reached through the descriptor opened before the app started, and
//! nothing in it is followed or waited for.

use std::ffi::CString;
use std::fs::{self, File};
use std::io::{self, Read as _};
use std::os::unix::fs::MetadataExt as _;

use anyhow::{Context as _, ensure};
use hearth_engine::{Proposal, Refusal};
use hearth_games::{GAMES_DIR, GameId};
use rustix::fs::{AtFlags, Dir, Mode, OFlags, ResolveFlags, openat2, unlinkat};
use rustix::io::Errno;

/// Where the app writes the new saves, each named by the id of its game.
const PROPOSED: &str = "/run/hearth/proposed";

/// The content of the save memory of a game, in its directory.
const SAVE: &str = "save";

/// The most bytes that the saves of a proposal have together.
const SAVES_LIMIT: u64 = 32 * 1024 * 1024;

/// The id of each game, and its new save.
type Saves = Vec<(String, Vec<u8>)>;

#[derive(Debug)]
pub struct Proposals {
    /// The games that the app was given.
    games: File,
    proposed: File,
    /// The number of the last one that was handed over, 0 before the first.
    last: u64,
    /// That one has no answer yet.
    waits: bool,
}

impl Proposals {
    /// Opens the directories, before the app can replace them.
    pub fn open() -> anyhow::Result<Proposals> {
        let open = |path: &str| {
            fs::create_dir_all(path)
                .and_then(|()| File::open(path))
                .with_context(|| format!("cannot open {path}"))
        };
        Ok(Proposals {
            games: open(GAMES_DIR)?,
            proposed: open(PROPOSED)?,
            last: 0,
            waits: false,
        })
    }

    /// Whether one has no answer yet.
    pub fn waits(&self) -> bool {
        self.waits
    }

    /// Copies what the app proposes, for the shell to be told; none when it
    /// proposes nothing.
    pub fn take(&mut self) -> Result<Option<Proposal>, Refusal> {
        let saves = self.read().unwrap_or_else(|error| {
            tracing::warn!("cannot read what the app proposes: {error:#}");
            Err(Refusal::Failed)
        })?;
        if saves.is_empty() {
            return Ok(None);
        }
        self.last += 1;
        self.waits = true;
        Ok(Some(Proposal {
            number: self.last,
            saves,
        }))
    }

    /// Ends the wait of the proposal `number`, and returns whether it did wait.
    pub fn end(&mut self, number: u64) -> bool {
        let waited = self.waits && number == self.last;
        self.waits &= !waited;
        waited
    }

    /// Deletes the files that the app proposed.
    pub fn clear(&self) -> anyhow::Result<()> {
        let mut result = Ok(());
        for name in self.names()? {
            let deleted = unlinkat(&self.proposed, name?, AtFlags::empty());
            result = result.and(deleted);
        }
        result
            .map_err(io::Error::from)
            .context("cannot delete what the app proposed")
    }

    fn read(&self) -> anyhow::Result<Result<Saves, Refusal>> {
        // An app that replaced the directory writes in another.
        ensure!(self.proposed.metadata()?.nlink() > 0, "{PROPOSED} is gone");
        let mut saves = Vec::new();
        let mut left = SAVES_LIMIT;
        for name in self.names()? {
            let name = name?;
            let Some(game) = name.to_str().ok().filter(|name| is_id(name)) else {
                return Ok(Err(Refusal::Access));
            };
            let limit = match open_file(&self.games, &format!("{game}/{SAVE}")) {
                Ok(given) => given.metadata()?.len(),
                Err(Errno::NOENT) => return Ok(Err(Refusal::Access)),
                Err(error) => {
                    return Err(io::Error::from(error))
                        .with_context(|| format!("cannot open the save given of {game}"));
                }
            };
            let file = open_file(&self.proposed, game)
                .map_err(io::Error::from)
                .with_context(|| format!("cannot open the new save of {game}"))?;
            ensure!(
                file.metadata()?.is_file(),
                "the new save of {game} is no file"
            );
            let limit = limit.min(left);
            let mut save = Vec::new();
            file.take(limit.saturating_add(1)).read_to_end(&mut save)?;
            let size = save.len() as u64;
            if size > limit {
                return Ok(Err(Refusal::Size));
            }
            left -= size;
            saves.push((game.to_owned(), save));
        }
        Ok(Ok(saves))
    }

    /// The names in the directory of the app.
    fn names(&self) -> io::Result<impl Iterator<Item = io::Result<CString>>> {
        Ok(Dir::read_from(&self.proposed)?.filter_map(|entry| {
            let name = entry.map(|entry| entry.file_name().to_owned());
            match name {
                Ok(name) if matches!(name.to_bytes(), b"." | b"..") => None,
                name => Some(name.map_err(io::Error::from)),
            }
        }))
    }
}

fn is_id(name: &str) -> bool {
    name.parse::<GameId>().is_ok()
}

/// Opens a file below `directory`, through no link, and without waiting for
/// whoever writes in a pipe.
fn open_file(directory: &File, path: &str) -> rustix::io::Result<File> {
    openat2(
        directory,
        path,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
        ResolveFlags::BENEATH | ResolveFlags::NO_SYMLINKS,
    )
    .map(File::from)
}
