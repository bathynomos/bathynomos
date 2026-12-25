//! The saves that others replaced, each in a directory with a number, the last one the highest:
//!
//! ```text
//! <data>/history/<profile id>/<game id>/<number>/folders/       its folders, by their names
//! <data>/history/<profile id>/<game id>/<number>/replaced.json  what it was
//! ```

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, ProfileId};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::content::{Copy, Places, emptied, sync_all, write_json};
use super::{delete_dir, directory_name, entries, measure};
use crate::library::{Library, Result, sync_dir, unix_seconds};

const REPLACED: &str = "replaced.json";
const FOLDERS: &str = "folders";

/// How many saves the history keeps of a game, for a profile.
const LENGTH: usize = 10;

/// Bytes that they take at most, the last one apart, which always stays.
const SIZE: u64 = 1024 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct Replaced {
    /// Who had it.
    from: String,
    /// When it was replaced, by the clock of the console.
    replaced: i64,
    /// Where each folder was in the save directory.
    places: Places,
    digest: Option<String>,
}

impl Replaced {
    fn read(kept: &Path) -> Option<Self> {
        let text = fs::read(kept.join(REPLACED));
        let read = text.and_then(|text| Ok(serde_json::from_slice(&text)?));
        read.inspect_err(
            |error| warn!(path = %kept.display(), %error, "an earlier save says not what it is"),
        )
        .ok()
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
        let history = self.history_dir(profile, game);
        fs::create_dir_all(&history)?;
        let replaced = Replaced {
            from: from.to_owned(),
            replaced: unix_seconds(SystemTime::now()),
            places: places.clone(),
            digest: copy.digest.clone(),
        };
        let new = emptied(&history.join("new"))?;
        fs::rename(&copy.directory, new.join(FOLDERS))?;
        write_json(&new, REPLACED, &replaced)?;
        sync_all(&new)?;
        let earlier = kept(&history)?;
        let number = earlier.last().map_or(1, |(last, _)| last + 1);
        fs::rename(&new, history.join(number.to_string()))?;
        sync_dir(&history)?;

        let mut length = 1;
        let mut size = 0u64;
        for (_, directory) in earlier.iter().rev() {
            let is_same = Replaced::read(directory).is_some_and(|earlier| {
                earlier.digest == replaced.digest && earlier.places == *places
            });
            if !is_same {
                size = size.saturating_add(measure(directory)?.map_or(0, |(size, _)| size));
                length += 1;
            }
            if is_same || length > LENGTH || size > SIZE {
                delete_dir(directory)?;
            }
        }
        Ok(())
    }
}

/// The saves of the history in `history`, the oldest first, by their numbers.
fn kept(history: &Path) -> io::Result<Vec<(u64, PathBuf)>> {
    let mut kept: Vec<_> = entries(history)?
        .iter()
        .filter_map(|entry| Some((directory_name(entry)?, entry.path())))
        .collect();
    kept.sort_unstable();
    Ok(kept)
}
