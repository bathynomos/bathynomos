//! The saves that this console carries for the others: those of its players for games that it
//! does not have, or that were never played here
//! ([ADR 0070](../../../../docs/adr/0070-one-home-of-paired-devices.md#consoles-carry-the-saves-of-the-others)).
//!
//! ```text
//! <data>/home/carried/<profile id>/<game id>/<revision>/   as `super::kept` describes
//! ```
//!
//! They are extras: one that is dropped is still where it came from, and nobody is told that
//! it was deleted. Once the game is played here they are saves like any other.

use std::cmp::Reverse;
use std::fs;
use std::path::PathBuf;

use bathynomos_games::{GameId, ProfileId};
use bathynomos_save::Relation;
use tracing::info;

use super::choices::create_durably;
use super::kept::KeptSave;
use super::saves::Found;
use crate::import::{STORAGE_RESERVE, space};
use crate::library::{Library, Result, lock, sync_dir};
use crate::saves::{delete_dir, directory_name, entries, size_of};

/// Bytes of a save that is carried for a game that is not here, and of all of them, at most.
pub const MAX_CARRIED_SAVE: u64 = 16 * 1024 * 1024;
pub const MAX_CARRIED: u64 = 512 * 1024 * 1024;

/// The states of one save that are carried side by side at most.
const MAX_STATES: usize = 16;

struct Carried {
    game: GameId,
    directory: PathBuf,
    size: u64,
}

impl Library {
    /// Bytes that the saves carried for other consoles take, for the page of the storage.
    pub fn carried_size(&self) -> Result<u64> {
        let _saves = lock(&self.saves_lock);
        let carried = self.all_carried()?;
        Ok(carried.iter().map(|save| save.size).sum())
    }

    /// Whether a save of `size` bytes for `game`, which was never played here, is carried. A
    /// game that is here is about to be played: its save is taken whatever its size.
    pub(super) fn carries(&self, game: &GameId, size: u64) -> Result<bool> {
        if self.is_in_library(game)? {
            return Ok(true);
        }
        Ok(size <= MAX_CARRIED_SAVE && self.carried_left()? >= size)
    }

    /// Bytes that may still be carried.
    pub(super) fn carried_left(&self) -> Result<u64> {
        let taken = self.all_carried()?.iter().map(|save| save.size).sum();
        Ok(MAX_CARRIED.saturating_sub(taken))
    }

    /// Whether `profile` has a save of `game` here, or had one: what arrives for it is then
    /// never an extra. The caller holds `saves_lock`.
    pub(super) fn is_played_here(&self, profile: &ProfileId, game: &GameId) -> Result<bool> {
        if self.is_open(profile, game)
            || !entries(&self.waiting_dir_of(profile, game))?.is_empty()
            || !entries(&self.history_dir(profile, game))?.is_empty()
        {
            return Ok(true);
        }
        Ok(!matches!(
            self.current_save(profile, game, None)?,
            Found::Nothing(None)
        ))
    }

    /// Where a save to carry goes. `None` when too many states of it are there already.
    pub(super) fn carried_place(
        &self,
        profile: &ProfileId,
        game: &GameId,
        revision: &str,
    ) -> Result<Option<PathBuf>> {
        let directory = self.carried_dir_of(profile, game);
        if entries(&directory)?.len() >= MAX_STATES {
            return Ok(None);
        }
        create_durably(&directory)?;
        Ok(Some(directory.join(revision)))
    }

    /// Drops the states of a carried save that others come from, and what is over the limits.
    /// The caller holds `saves_lock`.
    pub(super) fn tidy_carried(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        let mut newest: Vec<KeptSave> = Vec::new();
        for mut save in self.kept_in(&self.carried_dir_of(profile, game))? {
            let mut is_dropped = false;
            for other in std::mem::take(&mut newest) {
                match save.offer.record.relation(&other.offer.record) {
                    Relation::Same if !is_dropped => {
                        save.offer.record = save.offer.record.joined(&other.offer.record);
                        save.describe()?;
                        delete_dir(&other.directory)?;
                    }
                    Relation::Newer if !is_dropped => delete_dir(&other.directory)?,
                    Relation::Older if !is_dropped => {
                        delete_dir(&save.directory)?;
                        is_dropped = true;
                        newest.push(other);
                    }
                    _ => newest.push(other),
                }
            }
            if !is_dropped {
                newest.push(save);
            }
        }
        self.limit_carried()
    }

    /// Drops what is over the limits, and the largest ones while the console is short of room.
    /// Those of a game that is here go last of all: it may be played next.
    pub(crate) fn limit_carried(&self) -> Result<()> {
        let mut carried = Vec::new();
        for save in self.all_carried()? {
            carried.push((self.is_in_library(&save.game)?, Reverse(save.size), save));
        }
        carried.sort_by_key(|(is_here, size, _)| (*is_here, *size));
        let mut total: u64 = carried.iter().map(|(.., save)| save.size).sum();
        for (is_here, _, save) in carried {
            let is_short = space(self.saves_dir())?.free < STORAGE_RESERVE;
            let is_over = !is_here && (save.size > MAX_CARRIED_SAVE || total > MAX_CARRIED);
            if is_over || is_short {
                info!(game = %save.game, "dropping a save that was carried for another console");
                delete_dir(&save.directory)?;
                total = total.saturating_sub(save.size);
            }
        }
        Ok(())
    }

    /// Makes what is carried for `game` wait beside the save of `profile`, as anything that
    /// arrives for a game that is played here.
    pub(super) fn adopt_carried(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        let carried = self.carried_dir_of(profile, game);
        for entry in entries(&carried)? {
            let Some(name) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            if let Some(place) = self.waiting_place(profile, game, &name)? {
                delete_dir(&place)?;
                fs::rename(entry.path(), &place)?;
                if let Some(waiting) = place.parent() {
                    sync_dir(waiting)?;
                }
            }
        }
        Ok(delete_dir(&carried)?)
    }

    /// Deletes what waits and what is carried for a profile that leaves this console.
    pub(crate) fn delete_home_saves(&self, profile: &ProfileId) -> Result<()> {
        delete_dir(&self.waiting_dir().join(profile.to_string()))?;
        Ok(delete_dir(&self.carried_dir().join(profile.to_string()))?)
    }

    fn all_carried(&self) -> Result<Vec<Carried>> {
        let mut all = Vec::new();
        for profile in entries(&self.carried_dir())? {
            if directory_name::<ProfileId>(&profile).is_none() {
                continue;
            }
            for game in entries(&profile.path())? {
                let Some(id) = directory_name::<GameId>(&game) else {
                    continue;
                };
                for save in entries(&game.path())? {
                    if !save.file_type()?.is_dir() {
                        continue;
                    }
                    all.push(Carried {
                        game: id,
                        size: size_of(&save.path())?,
                        directory: save.path(),
                    });
                }
            }
        }
        Ok(all)
    }

    pub(super) fn carried_dir(&self) -> PathBuf {
        self.home.directory.join("carried")
    }

    pub(super) fn carried_dir_of(&self, profile: &ProfileId, game: &GameId) -> PathBuf {
        self.carried_dir()
            .join(profile.to_string())
            .join(game.to_string())
    }
}
