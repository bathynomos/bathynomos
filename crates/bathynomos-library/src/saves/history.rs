//! The saves that others replaced, each in a directory with a number, the last one the
//! highest:
//!
//! ```text
//! <data>/history/<profile id>/<game id>/<number>/save/          the whole save directory
//! <data>/history/<profile id>/<game id>/<number>/replaced.json  what it was
//! ```
//!
//! The last save of the session before, of the day before and of the week before are kept, up
//! to a size for all the games. What a choice, an arrival or a return replaced stays whatever
//! its size until the game was played a few times since
//! ([ADR 0104](../../../../docs/adr/0104-what-a-console-keeps-of-its-home.md)).

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bathynomos_games::{GameId, ProfileId};
use bathynomos_save::{Earlier, LocalRecord, Record, SessionId, Spread};
use serde::{Deserialize, Serialize};
use tracing::{error, warn};

use super::content::SaveState;
use super::replacement::Cause;
use super::{delete_dir, directory_name, entries, measure};
use crate::library::{Library, Result, sync_dir, unix_seconds};

pub(super) const REPLACED: &str = "replaced.json";
pub(super) const SAVE: &str = "save";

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

/// How many of the saves of a game that one app or one console replaced are kept, for a
/// profile: it could replace them again and again between two sessions.
const BY_ONE: usize = 10;

/// The sessions of a game during which a save that was replaced beside them is held.
const SESSIONS_HELD: usize = 5;

/// What a save of the history was, and why another took its place.
#[derive(Serialize, Deserialize)]
pub(crate) struct Replaced {
    by: String,
    session: String,
    /// The games whose saves were replaced in the same step, this one included.
    pub games: Vec<String>,
    /// When, by the clock of the console.
    pub replaced: i64,
    /// That of the content; `None` when there was no save.
    pub digest: Option<String>,
    /// The sessions since, for as long as it is held. `None` for one that a game went on from,
    /// and once enough have passed.
    #[serde(default = "just_held")]
    since: Option<BTreeSet<SessionId>>,
}

fn just_held() -> Option<BTreeSet<SessionId>> {
    Some(BTreeSet::new())
}

/// A save of the history that says what it is.
pub(crate) struct EarlierEntry {
    pub number: u64,
    pub directory: PathBuf,
    pub replaced: Replaced,
    /// `None` for one that was never compared with that of another console.
    pub record: Option<Record>,
}

impl EarlierEntry {
    /// The whole save directory.
    pub fn save(&self) -> PathBuf {
        self.directory.join(SAVE)
    }
}

impl Replaced {
    /// `is_held` for one that is kept whatever its size, since the player may want it back.
    pub(super) fn new(
        cause: &Cause,
        games: &[GameId],
        save: Option<&SaveState>,
        is_held: bool,
    ) -> Self {
        Self {
            by: cause.by.clone(),
            session: cause.session.clone(),
            games: games.iter().map(GameId::to_string).collect(),
            replaced: unix_seconds(SystemTime::now()),
            digest: save.map(|save| save.digest.clone()),
            since: is_held.then(BTreeSet::new),
        }
    }

    /// That of the entry `dir`; `None` for one that cannot be read.
    pub(super) fn read(dir: &Path) -> Option<Self> {
        let text = fs::read(dir.join(REPLACED));
        let read = text.and_then(|text| Ok(serde_json::from_slice(&text)?));
        read.inspect_err(|error| {
            warn!(path = %dir.display(), %error, "a replaced save says not what it is");
        })
        .ok()
    }

    /// Writes it durably in the entry `dir`.
    pub(super) fn write(&self, dir: &Path) -> io::Result<()> {
        let partial = dir.join(format!("{REPLACED}.partial"));
        let mut file = fs::File::create(&partial)?;
        file.write_all(&serde_json::to_vec(self)?)?;
        file.sync_all()?;
        fs::rename(partial, dir.join(REPLACED))?;
        sync_dir(dir)
    }
}

impl Library {
    /// The directory of the history of a game, created durably.
    pub(super) fn create_history_dir(
        &self,
        profile: &ProfileId,
        game: &GameId,
    ) -> io::Result<PathBuf> {
        let history = self.history_dir(profile, game);
        fs::create_dir_all(&history)?;
        for dir in history.ancestors().skip(1).take(3) {
            sync_dir(dir)?;
        }
        Ok(history)
    }

    /// Moves `entry`, whole and durable, to the history of a game in one step. Then deletes
    /// the older ones that hold the same save and were replaced alone, and what is
    /// over [`BY_ONE`]. The caller holds `saves_lock`.
    pub(super) fn enter_history(
        &self,
        profile: &ProfileId,
        game: &GameId,
        entry: &Path,
    ) -> io::Result<()> {
        let history = self.create_history_dir(profile, game)?;
        let earlier = numbered(&history)?;
        let number = earlier.last().map_or(1, |last| last + 1);
        let entered = history.join(number.to_string());
        fs::rename(entry, &entered)?;
        sync_dir(&history)?;
        let limited = self
            .keep_once(profile, game, &earlier, &entered)
            .and_then(|()| self.limit_of_one(profile, game, &entered));
        if let Err(error) = limited {
            warn!(%profile, %game, %error, "an older save stays in the history");
        }
        Ok(())
    }

    /// Deletes the history of the profiles that a version of BathynomOS that knows nothing of it
    /// removed: they have neither a row nor saves.
    pub(crate) fn delete_unowned_history(&self) -> Result<()> {
        let profiles = self.profiles()?;
        let histories = entries(&self.history).unwrap_or_else(|error| {
            error!(%error, "cannot list the earlier saves");
            Vec::new()
        });
        for entry in histories {
            let Some(id) = directory_name::<ProfileId>(&entry) else {
                continue;
            };
            let is_removed = profiles.iter().all(|profile| profile.id != id)
                && matches!(self.profile_saves_dir(&id).try_exists(), Ok(false));
            if is_removed && let Err(error) = delete_dir(&entry.path()) {
                error!(profile = %id, %error, "cannot delete the history of a removed profile");
            }
        }
        Ok(())
    }

    /// The history of `game`, the oldest first. A save that does not say what it is stays,
    /// and is left out. The caller holds `saves_lock`, as for all that follows.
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
        current: &Record,
    ) -> Result<()> {
        let mut entries = self.earlier_entries(profile, game)?;
        for entry in &mut entries {
            let Some(since) = &mut entry.replaced.since else {
                continue;
            };
            // The first is the session of the save that took its place.
            if since.insert(current.made.session) {
                if since.len() > SESSIONS_HELD {
                    entry.replaced.since = None;
                }
                entry.replaced.write(&entry.directory)?;
            }
        }
        let mut spread = SPREAD;
        for entry in &entries {
            if measure(&entry.save())?.is_some_and(|(size, _)| size >= LARGE) {
                spread = SPREAD_OF_LARGE;
            }
        }
        let saves: Vec<_> = entries
            .iter()
            .filter_map(|entry| {
                Some(Earlier {
                    record: entry.record.as_ref()?,
                    is_held: entry.replaced.since.is_some(),
                })
            })
            .collect();
        let mut kept = spread.keeps(&saves, &[current]).into_iter();
        for entry in &entries {
            let is_kept = match entry.record {
                Some(_) => kept.next() == Some(true),
                None => entry.replaced.since.is_some(),
            };
            if !is_kept {
                self.delete_earlier(profile, game, entry.number)?;
            }
        }
        self.limit_history()
    }

    /// Deletes the oldest saves of the history while it takes more than it may.
    fn limit_history(&self) -> Result<()> {
        let mut size = 0u64;
        let mut free_to_go = Vec::new();
        for profile_dir in entries(&self.history)? {
            let Some(profile) = directory_name::<ProfileId>(&profile_dir) else {
                continue;
            };
            for game_dir in entries(&profile_dir.path())? {
                let Some(game) = directory_name::<GameId>(&game_dir) else {
                    continue;
                };
                for entry in earlier(&game_dir.path())? {
                    let taken = measure(&entry.save())?.map_or(0, |(size, _)| size);
                    size = size.saturating_add(taken);
                    if entry.replaced.since.is_none() {
                        free_to_go.push((
                            entry.replaced.replaced,
                            taken,
                            profile,
                            game,
                            entry.number,
                        ));
                    }
                }
            }
        }
        free_to_go.sort_by_key(|(replaced, ..)| *replaced);
        for (_, taken, profile, game, number) in free_to_go {
            if size <= SIZE {
                break;
            }
            self.delete_earlier(&profile, &game, number)?;
            size = size.saturating_sub(taken);
        }
        Ok(())
    }

    fn keep_once(
        &self,
        profile: &ProfileId,
        game: &GameId,
        earlier: &[u64],
        entered: &Path,
    ) -> io::Result<()> {
        let Some(mut new) = Replaced::read(entered).filter(|new| new.digest.is_some()) else {
            return Ok(());
        };
        let history = self.history_dir(profile, game);
        for number in earlier {
            let Some(same) = Replaced::read(&history.join(number.to_string()))
                .filter(|earlier| earlier.games.len() == 1 && earlier.digest == new.digest)
            else {
                continue;
            };
            if new.since.is_none() && same.since.is_some() {
                new.since = same.since;
                new.write(entered)?;
            }
            self.delete_earlier(profile, game, *number)?;
        }
        Ok(())
    }

    /// Limits what the one that replaced the save in `entered` left in the history. The first
    /// stays: it is the one that the player had before all the others.
    fn limit_of_one(&self, profile: &ProfileId, game: &GameId, entered: &Path) -> io::Result<()> {
        let Some(entered) = Replaced::read(entered) else {
            return Ok(());
        };
        let mut entries = earlier(&self.history_dir(profile, game))?;
        entries.retain(|entry| entry.replaced.by == entered.by);
        let over = entries.len().saturating_sub(BY_ONE);
        for entry in entries.iter().skip(1).take(over) {
            self.delete_earlier(profile, game, entry.number)?;
        }
        Ok(())
    }

    fn delete_earlier(&self, profile: &ProfileId, game: &GameId, number: u64) -> io::Result<()> {
        let name = number.to_string();
        let removed_name = format!("{profile}-{game}-{name}");
        let removed = self.set_aside(&self.history_dir(profile, game), &name, &removed_name)?;
        removed.map_or(Ok(()), |removed| removed.delete())
    }
}

fn earlier(history: &Path) -> io::Result<Vec<EarlierEntry>> {
    let mut found = Vec::new();
    for number in numbered(history)? {
        let directory = history.join(number.to_string());
        let Some(replaced) = Replaced::read(&directory) else {
            continue;
        };
        let record = LocalRecord::read(&directory.join(SAVE)).unwrap_or_else(|error| {
            warn!(path = %directory.display(), %error, "an earlier save has no known ancestor");
            None
        });
        found.push(EarlierEntry {
            number,
            directory,
            replaced,
            record: record.map(|local| local.save),
        });
    }
    Ok(found)
}

/// The numbers of the entries of `history`, the oldest first.
fn numbered(history: &Path) -> io::Result<Vec<u64>> {
    let mut numbers: Vec<u64> = entries(history)?
        .iter()
        .filter_map(directory_name)
        .collect();
    numbers.sort_unstable();
    Ok(numbers)
}
