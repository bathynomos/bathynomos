//! A save that takes the place of another, whole or not at all. It is made ready in
//! `<data>/saves/.arriving/<profile id>-<game id>/`, and what a power cut or a failure
//! interrupted is completed before the game starts again.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hearth_games::{GameId, ProfileId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::warn;

use super::content::{Copy, Places, emptied, sync_all, write_json};
use super::{delete_dir, entries};
use crate::library::{Library, Result, lock};

/// Saves that are about to take the place of others, under the saves; no profile id has this
/// form.
pub(super) const ARRIVING: &str = ".arriving";

/// Ends the name of a whole save directory that changes places with another in one step.
/// What a power cut leaves of one is nothing that is needed.
const WHOLE: &str = "-whole";

/// What makes a save that arrives complete, written last.
const ARRIVAL: &str = "arrival.json";
const FOLDERS: &str = "folders";

#[derive(Serialize, Deserialize)]
struct Arrival {
    /// Where each folder goes in the save directory.
    places: Places,
    /// What each file of the library's in the save directory then says.
    records: BTreeMap<String, Value>,
}

impl Library {
    /// Puts `copy` in the place of what `profile` saved of `game`, which is not open: each of
    /// `places` holds its folder of the copy and nothing else, and is empty without one.
    /// `records` are the files of the library's in the save directory that change with it.
    /// Keep the save that it replaces before. Until [`Library::create_save_dir`] succeeds, a
    /// failure may have left a part of each.
    pub(crate) fn replace_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        copy: &Copy,
        places: &Places,
        records: BTreeMap<String, Value>,
    ) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        self.replace_folders(profile, game, copy, places, records)
    }

    /// As [`Library::replace_save`], for a caller that holds `saves_lock`.
    pub(crate) fn replace_folders(
        &self,
        profile: &ProfileId,
        game: &GameId,
        copy: &Copy,
        places: &Places,
        records: BTreeMap<String, Value>,
    ) -> Result<()> {
        let arriving = self.arriving_dir(profile, game);
        fs::create_dir_all(self.saves_dir().join(ARRIVING))?;
        let folders = emptied(&arriving)?.join(FOLDERS);
        fs::rename(&copy.directory, &folders)?;
        for name in places.keys() {
            fs::create_dir_all(folders.join(name))?;
        }
        sync_all(&arriving)?;
        let arrival = Arrival {
            places: places.clone(),
            records,
        };
        write_json(&arriving, ARRIVAL, &arrival)?;
        Ok(complete(&arriving, &self.save_dir(profile, game))?)
    }

    /// Completes the save of `profile` that was about to take its place, if there is one. The
    /// caller holds `saves_lock`.
    pub(super) fn complete_arrival(&self, profile: &ProfileId, game: &GameId) -> io::Result<()> {
        let arriving = self.arriving_dir(profile, game);
        if arriving.try_exists()? {
            complete(&arriving, &self.save_dir(profile, game))?;
        }
        Ok(())
    }

    /// Completes the saves that were about to take the place of others. What cannot be is
    /// left to the next start of the game.
    pub(crate) fn complete_arrivals(&self) -> Result<()> {
        for entry in entries(&self.saves_dir().join(ARRIVING))? {
            let name = entry.file_name();
            if name.to_str().is_some_and(|name| name.ends_with(WHOLE)) {
                delete_dir(&entry.path())?;
                continue;
            }
            let ids = name.to_str().and_then(|name| {
                let (profile, game) = name.split_once('-')?;
                Some((profile.parse().ok()?, game.parse().ok()?))
            });
            let ids: Option<(ProfileId, GameId)> = ids;
            let Some((profile, game)) = ids else {
                warn!(?name, "not a save that arrives; left in place");
                continue;
            };
            // The profile was removed meanwhile, or the save.
            let completed = match self.save_dir(&profile, &game).is_dir() {
                true => self.complete_arrival(&profile, &game),
                false => delete_dir(&entry.path()),
            };
            if let Err(error) = completed {
                warn!(%profile, %game, %error, "cannot put a save in its place");
            }
        }
        Ok(())
    }

    pub(super) fn arriving_dir(&self, profile: &ProfileId, game: &GameId) -> PathBuf {
        let arrivals = self.saves_dir().join(ARRIVING);
        arrivals.join(format!("{profile}-{game}"))
    }
}

/// Where a whole save directory is made ready to change places with the one of `profile` and
/// `game`, among the saves in `saves`.
pub(crate) fn whole_arrival(saves: &Path, profile: &ProfileId, game: &GameId) -> PathBuf {
    saves
        .join(ARRIVING)
        .join(format!("{profile}-{game}{WHOLE}"))
}

/// Moves what arrived whole in `arriving` to the save directory `save_dir`. It can be done
/// again after a power cut at any step, and a save that did not arrive whole is deleted.
fn complete(arriving: &Path, save_dir: &Path) -> io::Result<()> {
    let arrival = match fs::read(arriving.join(ARRIVAL)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return delete_dir(arriving),
        arrival => serde_json::from_slice::<Arrival>(&arrival?),
    };
    let arrival = match arrival {
        Ok(arrival) => arrival,
        // The storage damaged it. The save that it replaces is in the history.
        Err(error) => {
            warn!(path = %arriving.display(), %error, "deleting a damaged save that arrives");
            return delete_dir(arriving);
        }
    };
    // A folder can be in another, which is then replaced before it.
    let mut places: Vec<_> = arrival.places.iter().collect();
    places.sort_by_key(|(_, place)| place.len());
    for (name, place) in places {
        let arrived = arriving.join(FOLDERS).join(name);
        if arrived.try_exists()? {
            fs::rename(&arrived, make_way(save_dir, place)?)?;
        }
    }
    for (name, record) in &arrival.records {
        write_json(save_dir, name, record)?;
    }
    sync_all(save_dir)?;
    delete_dir(arriving)
}

/// Clears `path` of the save directory `save_dir`, whose directories are created. What an
/// overlay left there to hide a directory of the game goes too, and so does a link.
fn make_way(save_dir: &Path, path: &str) -> io::Result<PathBuf> {
    let mut place = save_dir.to_owned();
    let mut names = path.split('/').peekable();
    while let Some(name) = names.next() {
        place.push(name);
        let is_directory = match fs::symlink_metadata(&place) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            found => Some(found?.is_dir()),
        };
        match (is_directory, names.peek().is_some()) {
            (Some(true), true) => continue,
            (Some(true), false) => delete_dir(&place)?,
            (Some(false), _) => fs::remove_file(&place)?,
            (None, _) => {}
        }
        if names.peek().is_some() {
            fs::create_dir(&place)?;
        }
    }
    Ok(place)
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    type TestResult<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

    struct Bench {
        dir: TempDir,
        library: Library,
        player: ProfileId,
        game: GameId,
    }

    impl Bench {
        fn new() -> TestResult<Self> {
            let dir = tempfile::tempdir()?;
            let library = Library::open(dir.path(), dir.path(), Path::new("/nonexistent"))?;
            let player = library.create_profile("cubes/fox")?.id;
            let game = GameId::from_digest([7; 32]);
            Ok(Self {
                dir,
                library,
                player,
                game,
            })
        }

        /// A copy with the one folder `saves`, and its one file.
        fn copy(&self, level: &str) -> TestResult<Copy> {
            let copy = emptied(&self.dir.path().join("copy"))?;
            fs::create_dir(copy.join("saves"))?;
            fs::write(copy.join("saves/slot"), level)?;
            Ok(Copy::read(copy)?)
        }

        fn save_dir(&self) -> TestResult<PathBuf> {
            let created = self.library.create_save_dir(&self.player, &self.game)?;
            Ok(created.ok_or("no profile")?)
        }

        fn history(&self) -> TestResult<Vec<PathBuf>> {
            let mut kept = Vec::new();
            for entry in entries(&self.library.history_dir(&self.player, &self.game))? {
                kept.push(entry.path());
            }
            Ok(kept)
        }
    }

    fn places() -> Places {
        Places::from([("saves".to_owned(), "game/saves".to_owned())])
    }

    #[test]
    fn a_save_that_cannot_take_its_place_keeps_the_game_from_starting() -> TestResult {
        let bench = Bench::new()?;
        let save_dir = bench.save_dir()?;
        fs::create_dir_all(save_dir.join("game/saves"))?;
        fs::write(save_dir.join("game/saves/slot"), "1")?;
        fs::write(save_dir.join("other"), "kept")?;
        let blocked = save_dir.join(".record.new");
        fs::create_dir(&blocked)?;
        let records = BTreeMap::from([(".record".to_owned(), json!({ "from": "elsewhere" }))]);
        let copy = bench.copy("2")?;
        let (library, player, game) = (&bench.library, &bench.player, &bench.game);
        let replaced = library.replace_save(player, game, &copy, &places(), records);
        assert!(replaced.is_err());
        assert!(library.create_save_dir(player, game).is_err());

        fs::remove_dir(blocked)?;
        assert_eq!(bench.save_dir()?, save_dir);
        assert_eq!(fs::read(save_dir.join("game/saves/slot"))?, b"2");
        assert_eq!(fs::read(save_dir.join("other"))?, b"kept");
        assert_eq!(
            fs::read(save_dir.join(".record"))?,
            br#"{"from":"elsewhere"}"#
        );
        assert!(!library.arriving_dir(player, game).exists());
        Ok(())
    }

    #[test]
    fn a_damaged_arrival_is_given_up() -> TestResult {
        let bench = Bench::new()?;
        let arriving = bench.library.arriving_dir(&bench.player, &bench.game);
        fs::create_dir_all(&arriving)?;
        fs::write(arriving.join(ARRIVAL), "{")?;
        bench.save_dir()?;
        assert!(!arriving.exists());
        Ok(())
    }

    #[test]
    fn the_history_has_each_save_once_and_counts_in_the_storage() -> TestResult {
        let bench = Bench::new()?;
        let (library, player, game) = (&bench.library, &bench.player, &bench.game);
        let keep = |level: &str| -> TestResult {
            let copy = bench.copy(level)?;
            Ok(library.keep_replaced_save(player, game, &copy, &places(), "console")?)
        };
        keep("1")?;
        keep("2")?;
        keep("1")?;
        let slot = |number: &str| {
            let history = library.history_dir(player, game);
            fs::read_to_string(history.join(number).join("folders/saves/slot"))
        };
        assert_eq!((slot("2")?, slot("3")?), ("2".to_owned(), "1".to_owned()));
        assert_eq!(bench.history()?.len(), 2);
        for level in 3..15 {
            keep(&level.to_string())?;
        }
        // The game was not played since: all that was replaced is held.
        assert_eq!(bench.history()?.len(), 14);

        fs::write(bench.save_dir()?.join("slot"), "level")?;
        let [save] = library.saves()?.try_into().map_err(|_| "one save")?;
        assert!(save.size > 5 + 10);
        assert!(library.delete_save(player, game)?);
        assert!(bench.history()?.is_empty());
        Ok(())
    }
}
