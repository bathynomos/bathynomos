//! The saves that others replaced, each in a directory with a number, the last one the
//! highest:
//!
//! ```text
//! <data>/history/<profile id>/<game id>/<number>/save/          the whole save directory
//! <data>/history/<profile id>/<game id>/<number>/replaced.json  what it was
//! ```
//!
//! The last save of the session before, of the day before and of the week before are kept, up
//! to a size for all the games. What an app, a choice or a return replaced, and what was played
//! here when another console sent a newer one, stays whatever its size until the game was
//! played here a few times since
//! ([ADR 0104](../../../../docs/adr/0104-what-a-console-keeps-of-its-home.md)).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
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
use super::{delete_dir, directory_name, entries, size_of};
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

/// How many of the saves of a game that one app replaced are kept, for a profile: it could replace them again and again between two sessions.
const BY_APP: usize = 10;

/// The days of which a save that each device sent is kept, for a game.
const DAYS_OF_ARRIVALS: usize = 7;

/// The sessions of a game during which a save that was replaced beside them is held.
const SESSIONS_HELD: usize = 5;

/// What a save of the history was, and why another took its place.
#[derive(Serialize, Deserialize)]
pub(crate) struct Replaced {
    /// The app that replaced it, and that app's word for all that it did at once.
    by: Option<String>,
    session: Option<String>,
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
    origin: Origin,
}

/// Where a save comes from. The saves of each are kept apart: what another console says of
/// its own, dates and sessions included, can so push out none that was played here, nor can
/// one that a crash cut push out the last whole one.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Origin {
    PlayedHere,
    /// Played here by a run of the game that did not end as it should.
    Cut,
    /// Another device sent it: this one.
    Arrived(String),
}

impl Origin {
    fn of(record: &LocalRecord) -> Self {
        match &record.arrived_from {
            Some(from) => Self::Arrived(from.clone()),
            None if record.is_in_use => Self::Cut,
            None => Self::PlayedHere,
        }
    }
}

impl EarlierEntry {
    /// The whole save directory.
    pub fn save(&self) -> PathBuf {
        self.directory.join(SAVE)
    }

    /// The key of the device that sent it, if one did.
    pub fn sent_by(&self) -> Option<&str> {
        match &self.origin {
            Origin::Arrived(from) => Some(from),
            Origin::PlayedHere | Origin::Cut => None,
        }
    }
}

impl Replaced {
    /// `is_held` for one that is kept whatever its size, since the player may want it back.
    pub(super) fn new(
        cause: Option<&Cause>,
        games: &[GameId],
        save: Option<&SaveState>,
        is_held: bool,
    ) -> Self {
        Self {
            by: cause.map(|cause| cause.by.clone()),
            session: cause.map(|cause| cause.session.clone()),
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
    /// over [`BY_APP`]. The caller holds `saves_lock`.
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
            .and_then(|()| self.limit_of_app(profile, game, &entered));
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

    /// Deletes what is no longer worth keeping beside the save `current`. `played` is the run of
    /// the game that has just ended here.
    pub(crate) fn tidy_history(
        &self,
        profile: &ProfileId,
        game: &GameId,
        current: Option<&LocalRecord>,
        played: Option<SessionId>,
    ) -> Result<()> {
        let mut entries = self.earlier_entries(profile, game)?;
        for entry in &mut entries {
            if let (Some(since), Some(played)) = (&mut entry.replaced.since, played)
                && since.insert(played)
            {
                if since.len() >= SESSIONS_HELD {
                    entry.replaced.since = None;
                }
                entry.replaced.write(&entry.directory)?;
            }
        }
        let mut kept: BTreeSet<u64> = entries
            .iter()
            .filter(|entry| entry.replaced.since.is_some())
            .map(|entry| entry.number)
            .collect();
        for origin in [Origin::PlayedHere, Origin::Cut] {
            let mut spread = SPREAD;
            for entry in entries.iter().filter(|entry| entry.origin == origin) {
                if size_of(&entry.save())? >= LARGE {
                    spread = SPREAD_OF_LARGE;
                }
            }
            let (mut numbers, mut saves): (Vec<_>, Vec<_>) = entries
                .iter()
                .filter(|entry| entry.origin == origin)
                .filter_map(|entry| {
                    let record = entry.record.as_ref()?;
                    let is_held = entry.replaced.since.is_some();
                    Some((entry.number, Earlier { record, is_held }))
                })
                .unzip();
            // The last one of an origin that the current save is not of is what the others of it
            // come before.
            let current = current.filter(|current| Origin::of(current) == origin);
            let beside = if let Some(current) = current {
                Some(&current.save)
            } else {
                kept.extend(numbers.pop());
                saves.pop().map(|last| last.record)
            };
            let is_kept = spread.keeps(&saves, beside.as_slice());
            let worth = numbers.into_iter().zip(is_kept);
            kept.extend(worth.filter_map(|(number, is_kept)| is_kept.then_some(number)));
        }
        kept.extend(worthy_arrivals(&entries));
        let last_whole = entries
            .iter()
            .rfind(|entry| entry.origin == Origin::PlayedHere)
            .map(|entry| entry.number);
        for entry in &entries {
            // The game went on from it, and ended well.
            let is_passed = entry.origin == Origin::Cut
                && entry.replaced.since.is_none()
                && last_whole.is_some_and(|last| last > entry.number);
            if is_passed || !kept.contains(&entry.number) {
                self.delete_earlier(profile, game, entry.number)?;
            }
        }
        self.limit_history()
    }

    /// Deletes saves of the history while it takes more than it may: first those that arrived,
    /// the largest before the others, then the oldest. What a device sends to take the place of
    /// another save is so gone before that one.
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
                    let taken = size_of(&entry.save())?;
                    size = size.saturating_add(taken);
                    if entry.replaced.since.is_none() {
                        let replaced = entry.replaced.replaced;
                        let order = match entry.origin {
                            Origin::Arrived(_) => (false, Reverse(taken), -replaced),
                            Origin::PlayedHere | Origin::Cut => (true, Reverse(0), replaced),
                        };
                        free_to_go.push((order, taken, profile, game, entry.number));
                    }
                }
            }
        }
        free_to_go.sort_by_key(|(order, ..)| *order);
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
        let origin = origin_of(entered);
        for number in earlier {
            let entry = history.join(number.to_string());
            let Some(same) = Replaced::read(&entry)
                .filter(|earlier| earlier.games.len() == 1 && earlier.digest == new.digest)
                .filter(|_| origin_of(&entry) == origin)
            else {
                continue;
            };
            if let Origin::Arrived(_) = origin {
                // The first one counts, whatever the device sends again.
                if same.since.is_none() && new.since.is_some() {
                    Replaced {
                        since: new.since,
                        ..same
                    }
                    .write(&entry)?;
                }
                return delete_dir(entered);
            }
            if new.since.is_none() && same.since.is_some() {
                new.since = same.since;
                new.write(entered)?;
            }
            self.delete_earlier(profile, game, *number)?;
        }
        Ok(())
    }

    /// Limits what the app that replaced the save in `entered` left in the history, if it was
    /// one. The first stays: it is the one that the player had before all the others.
    fn limit_of_app(&self, profile: &ProfileId, game: &GameId, entered: &Path) -> io::Result<()> {
        let Some(app) = Replaced::read(entered).and_then(|entered| entered.by) else {
            return Ok(());
        };
        let origin = origin_of(entered);
        let mut entries = earlier(&self.history_dir(profile, game))?;
        entries.retain(|entry| entry.replaced.by.as_ref() == Some(&app) && entry.origin == origin);
        let over = entries.len().saturating_sub(BY_APP);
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

/// Those of `entries`, the oldest first, that another device sent and that are worth keeping:
/// for each device, the first one that was replaced on each of the last days. The days are
/// those of this console. A stolen device can send any number of saves, each newer than the
/// last: what was there before them stays.
fn worthy_arrivals(entries: &[EarlierEntry]) -> Vec<u64> {
    let mut first: BTreeMap<&Origin, BTreeMap<i64, u64>> = BTreeMap::new();
    for entry in entries {
        if let Origin::Arrived(_) = entry.origin {
            let day = entry.replaced.replaced.div_euclid(86_400);
            let days = first.entry(&entry.origin).or_default();
            days.entry(day).or_insert(entry.number);
        }
    }
    let last = |days: BTreeMap<i64, u64>| days.into_values().rev().take(DAYS_OF_ARRIVALS);
    first.into_values().flat_map(last).collect()
}

fn earlier(history: &Path) -> io::Result<Vec<EarlierEntry>> {
    let mut found = Vec::new();
    for number in numbered(history)? {
        let directory = history.join(number.to_string());
        let Some(replaced) = Replaced::read(&directory) else {
            continue;
        };
        let record = record_of(&directory);
        found.push(EarlierEntry {
            number,
            replaced,
            origin: record.as_ref().map_or(Origin::PlayedHere, Origin::of),
            record: record.map(|local| local.save),
            directory,
        });
    }
    Ok(found)
}

/// The record of the entry `directory`, as it was in the save directory.
fn record_of(directory: &Path) -> Option<LocalRecord> {
    LocalRecord::read(&directory.join(SAVE)).unwrap_or_else(|error| {
        warn!(path = %directory.display(), %error, "an earlier save has no known ancestor");
        None
    })
}

fn origin_of(directory: &Path) -> Origin {
    record_of(directory).map_or(Origin::PlayedHere, |record| Origin::of(&record))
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
