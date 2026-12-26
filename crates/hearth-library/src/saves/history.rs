//! The saves that others replaced, each in a directory with a number, the last one the
//! highest:
//!
//! ```text
//! <data>/history/<profile id>/<game id>/<number>/replaced.json  what replaced it, and when
//! <data>/history/<profile id>/<game id>/<number>/save.json      a whole save, as
//! <data>/history/<profile id>/<game id>/<number>/files/         `crate::home` keeps it
//! <data>/history/<profile id>/<game id>/<number>/folders/       or the folders of it that a
//!                                                               store knows, by their names
//! ```
//!
//! The last save of the session before, of the day before and of the week before are kept,
//! up to a size for all the games. What a choice, an arrival or a return replaced stays
//! whatever its size until the game was played a few times since
//! ([ADR 0046](../../../../docs/adr/0046-saves-and-profiles-across-consoles.md#both-moved-forward)).

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, ProfileId};
use hearth_save::{Digest, Earlier, LocalRecord, Record, SessionId, Spread};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::content::{Copy, Places, emptied, sync_all, write_json};
use super::{delete_dir, directory_name, entries, measure};
use crate::library::{Library, Result, lock, sync_dir, unix_seconds};

const REPLACED: &str = "replaced.json";
pub(crate) const FOLDERS: &str = "folders";

const SPREAD: Spread = Spread {
    sessions: 1,
    days: 1,
    weeks: 1,
};

/// What is kept of a game whose save is large: the one before.
const SPREAD_OF_LARGE: Spread = Spread {
    sessions: 1,
    days: 0,
    weeks: 0,
};

/// Bytes from which a save is large.
const LARGE: u64 = 100 * 1000 * 1000;

/// Bytes that the history of all the games takes at most, but for what is held.
const SIZE: u64 = 1024 * 1024 * 1024;

/// The sessions of a game during which a save that was replaced beside them is held.
const SESSIONS_HELD: usize = 5;

/// Why a save is in the history.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Because {
    /// The game goes on from it.
    Played,
    /// A choice, an arrival or a return put another one in its place.
    Replaced,
}

/// An earlier save, as `replaced.json` describes it.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Replaced {
    /// Who had it.
    pub from: String,
    /// When it was replaced, by the clock of the console.
    pub replaced: i64,
    /// Where each folder was in the save directory, for one in `folders/`.
    #[serde(default, skip_serializing_if = "Places::is_empty")]
    pub places: Places,
    pub record: Record,
    /// The sessions since, as long as it is held.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    since: Option<BTreeSet<SessionId>>,
}

/// A save of the history that says what it is.
pub(crate) struct EarlierEntry {
    pub number: u64,
    pub directory: PathBuf,
    pub replaced: Replaced,
}

impl EarlierEntry {
    fn is_held(&self) -> bool {
        self.replaced.since.is_some()
    }

    fn write(&self) -> io::Result<()> {
        write_json(&self.directory, REPLACED, &self.replaced)
    }
}

impl Library {
    /// Moves `copy`, a save of `profile` that is about to be replaced, to the history of
    /// `game`. `from` tells who had it. The same one is there once.
    pub(crate) fn keep_replaced_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        copy: &Copy,
        places: &Places,
        from: &str,
    ) -> Result<()> {
        let made = self.made(profile, game, SessionId::generate()?, copy.written)?;
        let _saves = lock(&self.saves_lock);
        let new = self.new_earlier_save(profile, game)?;
        fs::rename(&copy.directory, new.join(FOLDERS))?;
        let digest = Digest::of(copy.digest.as_deref().unwrap_or_default().as_bytes());
        let record = Record::first(digest, None, made)?;
        self.add_earlier_save(profile, game, from, places, record, Because::Replaced)?;
        let current = LocalRecord::read(&self.save_dir(profile, game))
            .ok()
            .flatten();
        self.tidy_history(profile, game, current.as_ref().map(|local| &local.save))
    }

    /// An empty directory for a save that comes to the history. The caller holds
    /// `saves_lock`, as for all that follows.
    pub(crate) fn new_earlier_save(&self, profile: &ProfileId, game: &GameId) -> Result<PathBuf> {
        let history = self.history_dir(profile, game);
        fs::create_dir_all(&history)?;
        Ok(emptied(&history.join("new"))?)
    }

    /// Adds what is in the directory of [`Library::new_earlier_save`] to the history, durably.
    /// Another one with the same content goes.
    pub(crate) fn add_earlier_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        from: &str,
        places: &Places,
        record: Record,
        because: Because,
    ) -> Result<()> {
        let history = self.history_dir(profile, game);
        let new = history.join("new");
        let same = |earlier: &EarlierEntry| {
            earlier.replaced.record.content == record.content && earlier.replaced.places == *places
        };
        let (same, _): (Vec<_>, Vec<_>) = earlier(&history)?.into_iter().partition(same);
        let is_held = because == Because::Replaced;
        let since = same
            .iter()
            .find_map(|earlier| earlier.replaced.since.clone());
        let replaced = Replaced {
            from: from.to_owned(),
            replaced: unix_seconds(SystemTime::now()),
            places: places.clone(),
            record,
            since: if is_held {
                Some(BTreeSet::new())
            } else {
                since
            },
        };
        write_json(&new, REPLACED, &replaced)?;
        sync_all(&new)?;
        let number = numbered(&history)?.last().map_or(1, |(last, _)| last + 1);
        fs::rename(&new, history.join(number.to_string()))?;
        sync_dir(&history)?;
        // Its parents may be as new as itself.
        for parent in history.ancestors().skip(1).take(3) {
            sync_dir(parent)?;
        }
        for earlier in same {
            delete_dir(&earlier.directory)?;
        }
        Ok(())
    }

    /// The history of `game`, the oldest first. A save that does not say what it is stays,
    /// and is left out.
    pub(crate) fn earlier_entries(
        &self,
        profile: &ProfileId,
        game: &GameId,
    ) -> Result<Vec<EarlierEntry>> {
        Ok(earlier(&self.history_dir(profile, game))?)
    }

    /// Deletes what is no longer worth keeping beside the save `current`.
    pub(crate) fn tidy_history(
        &self,
        profile: &ProfileId,
        game: &GameId,
        current: Option<&Record>,
    ) -> Result<()> {
        let mut entries = self.earlier_entries(profile, game)?;
        if let Some(session) = current.map(|current| current.made.session) {
            for entry in &mut entries {
                let Some(since) = &mut entry.replaced.since else {
                    continue;
                };
                // The first is the session of the save that took its place.
                if since.insert(session) {
                    if since.len() > SESSIONS_HELD {
                        entry.replaced.since = None;
                    }
                    entry.write()?;
                }
            }
        }
        let mut spread = SPREAD;
        for entry in &entries {
            if measure(&entry.directory)?.is_some_and(|(size, _)| size >= LARGE) {
                spread = SPREAD_OF_LARGE;
            }
        }
        let saves: Vec<_> = entries
            .iter()
            .map(|entry| Earlier {
                record: &entry.replaced.record,
                is_held: entry.is_held(),
            })
            .collect();
        let current: Vec<_> = current.into_iter().collect();
        let kept = spread.keeps(&saves, &current);
        for (entry, _) in entries.iter().zip(kept).filter(|(_, is_kept)| !is_kept) {
            delete_dir(&entry.directory)?;
        }
        self.limit_history()
    }

    /// Deletes the oldest saves of the history while it takes more than it may.
    fn limit_history(&self) -> Result<()> {
        let mut size = 0u64;
        let mut free_to_go = Vec::new();
        for profile in entries(&self.history)? {
            for game in entries(&profile.path())? {
                for entry in earlier(&game.path())? {
                    let taken = measure(&entry.directory)?.map_or(0, |(size, _)| size);
                    size = size.saturating_add(taken);
                    if !entry.is_held() {
                        free_to_go.push((entry.replaced.replaced, taken, entry.directory));
                    }
                }
            }
        }
        free_to_go.sort();
        for (_, taken, directory) in free_to_go {
            if size <= SIZE {
                break;
            }
            delete_dir(&directory)?;
            size = size.saturating_sub(taken);
        }
        Ok(())
    }
}

fn earlier(history: &Path) -> io::Result<Vec<EarlierEntry>> {
    let mut found = Vec::new();
    for (number, directory) in numbered(history)? {
        let text = fs::read(directory.join(REPLACED));
        match text.and_then(|text| Ok(serde_json::from_slice(&text)?)) {
            Ok(replaced) => found.push(EarlierEntry {
                number,
                directory,
                replaced,
            }),
            Err(error) => {
                warn!(path = %directory.display(), %error, "an earlier save says not what it is");
            }
        }
    }
    Ok(found)
}

/// The directories of the history in `history`, the oldest first, by their numbers.
fn numbered(history: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let mut kept: Vec<_> = entries(history)?
        .iter()
        .filter_map(|entry| Some((directory_name(entry)?, entry.path())))
        .collect();
    kept.sort_unstable();
    Ok(kept)
}
