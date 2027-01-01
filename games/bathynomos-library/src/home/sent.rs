//! What each device of the home has sent that nobody has used yet. The limits are per device:
//! one that was stolen can so fill its own share and take no room from the others.

use std::path::{Path, PathBuf};

use bathynomos_games::{GameId, ProfileId};

use super::carried::{MAX_CARRIED, MAX_CARRIED_SAVE};
use super::kept::FILES_DIR;
use crate::library::{Library, Result};
use crate::saves::{directory_name, entries, size_of};
use crate::whole::read_whole;

/// Beside what a device sent: which one it was.
pub(super) const FROM_FILE: &str = "from";
const FROM_LIMIT: u64 = 256;

/// The states of one save that a device has here at once at most, far above those that the
/// consoles of a home make.
const MAX_STATES: usize = 16;

/// Bytes of a save that arrives at most: those of a program for a computer can be large, and
/// no other console lets a game keep as much.
const MAX_SAVE: u64 = 512 * 1024 * 1024;
const MAX_SAVE_OF_A_PROGRAM: u64 = 4 * 1024 * 1024 * 1024;

/// Bytes of all the saves of one device that wait at most.
pub(super) const MAX_SENT: u64 = 8 * 1024 * 1024 * 1024;

/// Bytes of [`MAX_CARRIED`] that one device may take.
const MAX_CARRIED_OF_ONE: u64 = MAX_CARRIED / 2;

/// A save that a device sent, and that is not the one of its game.
pub(super) struct Sent {
    pub game: GameId,
    pub directory: PathBuf,
    /// Bytes of its files.
    pub size: u64,
    /// The key of the device; empty when it is not known.
    pub from: String,
    /// Whether it is carried for the others alone: its game is not here, and was never
    /// played here.
    pub is_extra: bool,
}

/// The device that sent what is in `directory`.
pub(super) fn sender(directory: &Path) -> String {
    let from = read_whole(&directory.join(FROM_FILE), FROM_LIMIT).unwrap_or_default();
    String::from_utf8(from).unwrap_or_default()
}

impl Library {
    /// The saves that wait and those that are carried. The caller holds `saves_lock`.
    pub(super) fn sent_saves(&self) -> Result<Vec<Sent>> {
        let mut sent = self.sent_in(&self.waiting_dir(), false)?;
        sent.extend(self.sent_in(&self.carried_dir(), true)?);
        Ok(sent)
    }

    pub(super) fn sent_in(&self, root: &Path, is_carried: bool) -> Result<Vec<Sent>> {
        let mut sent = Vec::new();
        for profile in entries(root)? {
            if directory_name::<ProfileId>(&profile).is_none() {
                continue;
            }
            for game_dir in entries(&profile.path())? {
                let Some(game) = directory_name::<GameId>(&game_dir) else {
                    continue;
                };
                let is_extra = is_carried && !self.is_in_library(&game)?;
                for save in entries(&game_dir.path())? {
                    if !save.file_type()?.is_dir() {
                        continue;
                    }
                    let directory = save.path();
                    sent.push(Sent {
                        game,
                        size: size_of(&directory.join(FILES_DIR))?,
                        from: sender(&directory),
                        directory,
                        is_extra,
                    });
                }
            }
        }
        Ok(sent)
    }

    /// Bytes of a save of `game` that arrives at most.
    pub(super) fn largest_save(&self, game: &GameId) -> Result<u64> {
        Ok(if self.may_be_cut(game)? {
            MAX_SAVE_OF_A_PROGRAM
        } else {
            MAX_SAVE
        })
    }

    /// Bytes that `from` may still have carried for the others.
    pub(super) fn carried_left(&self, sent: &[Sent], from: &str) -> u64 {
        let extras = || sent.iter().filter(|save| save.is_extra);
        let of_all: u64 = extras().map(|save| save.size).sum();
        let of_one: u64 = extras()
            .filter(|save| save.from == from)
            .map(|save| save.size)
            .sum();
        let left_of_all = MAX_CARRIED.saturating_sub(of_all);
        left_of_all.min(MAX_CARRIED_OF_ONE.saturating_sub(of_one))
    }

    /// Whether `from` may send a save of `size` bytes, one more state of the save whose others
    /// are in `beside`, and how many bytes of its saves can then be on their way beside it.
    pub(super) fn share_of(
        &self,
        from: &str,
        beside: &[PathBuf],
        size: u64,
        is_extra: bool,
    ) -> Result<Option<u64>> {
        let sent = self.sent_saves()?;
        let states = beside.iter().filter(|save| sender(save) == from).count();
        if states >= MAX_STATES {
            return Ok(None);
        }
        if is_extra {
            let fits = size <= MAX_CARRIED_SAVE && size <= self.carried_left(&sent, from);
            return Ok(fits.then_some(MAX_SENT));
        }
        let taken: u64 = sent
            .iter()
            .filter(|save| save.from == from && !save.is_extra)
            .map(|save| save.size)
            .sum();
        Ok(MAX_SENT.checked_sub(taken.saturating_add(size)))
    }
}
