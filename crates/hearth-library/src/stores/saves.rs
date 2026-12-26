//! The saves that a store keeps of a game, and those of the console
//! ([ADR 0063](../../../../docs/adr/0063-stores-installed-apart.md#saves)).
//!
//! ```text
//! <data>/saves/<profile id>/<game id>/.store.json   what was last agreed on
//! <data>/stores/<store id>/saves/                   copies being compared, sent or received
//! ```
//!
//! No date decides anything. The record tells what the console and the store held when they
//! were last the same: the side that has changed since is the newer one, and when both have,
//! the player chooses. The one that does not stay goes to the history.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, Pace, ProfileId};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use super::answers::{SaveFolder, SaveRoot, StoreSave};
use super::copies::{Copy, Places, write_json};
use super::{Store, StoreError, turn};
use crate::library::{Game, Library, Result, lock};
use crate::saves::{Cause, NewSave, Replacement, SaveState, delete_dir, entries};
use crate::tree::find;
use crate::whole::read_whole;

/// What the console and the store last agreed on, in a save directory.
const STORE_RECORD: &str = ".store.json";

const RECORD_LIMIT: u64 = 1024 * 1024;

/// The layers of a Windows game in its save directory: what it changed in its own directory,
/// and in that of its user of Windows.
const GAME_LAYER: &str = "game";
const USER_LAYER: &str = "environment/drive_c/users/steamuser";

/// What the start of a game has to know of the save that its store keeps.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum StoreSaves {
    /// The save of the console is the one to play.
    Ready,
    /// The console and the store both have a save that the other one lacks.
    Differ(DifferentSaves),
}

/// Two saves of which neither is the newer.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct DifferentSaves {
    /// When a file of the console's was last written.
    pub console: SystemTime,
    /// That of the store.
    pub store: StoreSave,
}

/// The save that the player chose. The other one goes to the history.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum ChosenSave {
    Console(DifferentSaves),
    Store(DifferentSaves),
}

impl ChosenSave {
    fn seen(&self) -> &DifferentSaves {
        match self {
            Self::Console(seen) | Self::Store(seen) => seen,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Record {
    agreed: Option<Agreed>,
    /// Whether the game has ended since the store was last told of its save, and does not run.
    #[serde(default)]
    unsent: bool,
    /// How many times it has ended, which tells whether it ran during a request.
    #[serde(default)]
    ends: u64,
}

/// One save, by the names that the console and the store give it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Agreed {
    /// Whose save it is at the store: another account agreed on nothing.
    account: String,
    digest: String,
    save: String,
}

/// `path` below the first of `roots`, a directory and the path of one in it, with the names
/// that its directories have there or in the others: a Windows game finds them whatever their
/// case.
fn spelled(roots: [(&Path, &str); 2], path: &str) -> io::Result<String> {
    let mut spelled = String::new();
    for name in path.split('/').filter(|name| *name != ".") {
        let mut found = None;
        for (root, below) in roots {
            let Some(directory) = find(root, &format!("{below}/{spelled}")) else {
                continue;
            };
            for entry in entries(&directory)? {
                let there = entry.file_name();
                let Some(there) = there.to_str() else {
                    continue;
                };
                if there == name {
                    found = Some(name.to_owned());
                } else if found.is_none() && there.to_lowercase() == name.to_lowercase() {
                    found = Some(there.to_owned());
                }
            }
        }
        if !spelled.is_empty() {
            spelled.push('/');
        }
        spelled.push_str(found.as_deref().unwrap_or(name));
    }
    Ok(spelled)
}

/// The path in the save directory `save_dir` of each folder of the saves of a game, whose
/// files are in `content_dir`.
fn places(
    folders: &BTreeMap<String, SaveFolder>,
    save_dir: &Path,
    content_dir: &Path,
) -> io::Result<Places> {
    let place = |folder: &SaveFolder| -> io::Result<String> {
        let (layer, below) = match folder.root {
            SaveRoot::Game => (GAME_LAYER, (content_dir, "")),
            SaveRoot::User => (USER_LAYER, (save_dir, USER_LAYER)),
        };
        let path = spelled([(save_dir, layer), below], &folder.path)?;
        Ok(match path.as_str() {
            "" => layer.to_owned(),
            path => format!("{layer}/{path}"),
        })
    };
    folders
        .iter()
        .map(|(name, folder)| Ok((name.clone(), place(folder)?)))
        .collect()
}

/// One save of a game that a store keeps too.
struct Kept<'a> {
    library: &'a Library,
    store: &'a Store,
    store_id: String,
    game: &'a str,
    id: GameId,
    /// The account, by the store's name for it, and the profile that it serves.
    account: String,
    profile: ProfileId,
    places: Places,
    save_dir: PathBuf,
    language: &'a str,
    pace: &'a dyn Fn() -> Pace,
}

impl Kept<'_> {
    fn record(&self) -> Record {
        let _saves = lock(&self.library.saves_lock);
        read_record(&self.save_dir)
    }

    /// What was last agreed on with this account.
    fn agreed(&self, record: &Record) -> Option<Agreed> {
        let agreed = record.agreed.clone();
        agreed.filter(|agreed| agreed.account == self.account)
    }

    /// Notes what was agreed on, and that the store knows all that the game had saved when the
    /// record was `seen`.
    fn agree(&self, agreed: Option<Agreed>, seen: &Record) -> Result<()> {
        let _saves = lock(&self.library.saves_lock);
        let now = read_record(&self.save_dir);
        let record = Record {
            agreed,
            unsent: now.unsent && now.ends != seen.ends,
            ..now
        };
        Ok(write_json(&self.save_dir, STORE_RECORD, &record)?)
    }

    fn agreement(&self, digest: &str, save: String) -> Agreed {
        Agreed {
            account: self.account.clone(),
            digest: digest.to_owned(),
            save,
        }
    }

    /// A copy of the save of the console, in the directory `name`.
    fn console(&self, name: &str) -> io::Result<Copy> {
        let directory = self.store.saves_dir()?.join(name);
        Copy::take(&self.save_dir, &self.places, &directory)
    }

    /// The save that the store holds, which has something in the folders of the game alone.
    fn fetched(&self, save: &str) -> Result<Brought, StoreError> {
        let directory = self.store.saves_dir()?.join("store");
        self.store
            .fetch_save(self.game, save, &directory, self.language, self.pace)?;
        let of_the_game = |entry: &fs::DirEntry| {
            let name = entry.file_name();
            name.to_str()
                .is_some_and(|name| self.places.contains_key(name))
        };
        let is_of_the_game = entries(&directory)?.iter().all(of_the_game);
        let copy = Copy::read(directory)?;
        let Some(digest) = copy.digest.clone().filter(|_| is_of_the_game) else {
            warn!(game = %self.id, "the store sent what is no save of the game");
            return Err(StoreError::Damaged);
        };
        Ok(Brought {
            copy,
            agreed: self.agreement(&digest, save.to_owned()),
        })
    }

    fn state(&self) -> Result<Option<StoreSave>, StoreError> {
        self.store.save_state(self.game, self.language, self.pace)
    }

    /// Makes the save of the console the one to play, unless the player has to say which is.
    fn prepare(&self, chosen: Option<&ChosenSave>) -> Result<StoreSaves, StoreError> {
        let Some(held) = self.state()? else {
            return Ok(StoreSaves::Ready);
        };
        let record = self.record();
        let console = self.console("console")?;
        let Some(digest) = &console.digest else {
            self.bring(self.fetched(&held.name)?, &console, &record)?;
            return Ok(StoreSaves::Ready);
        };
        if let Some(agreed) = self.agreed(&record) {
            if agreed.save == held.name {
                return Ok(StoreSaves::Ready);
            }
            if agreed.digest == *digest {
                self.bring(self.fetched(&held.name)?, &console, &record)?;
                return Ok(StoreSaves::Ready);
            }
        }
        let brought = self.fetched(&held.name)?;
        if brought.agreed.digest == *digest {
            self.agree(Some(brought.agreed), &record)?;
            return Ok(StoreSaves::Ready);
        }
        // A choice between saves that are no longer the same is none.
        match chosen.filter(|chosen| chosen.seen().store.name == held.name) {
            Some(ChosenSave::Store(_)) => {
                self.bring(brought, &console, &record)?;
            }
            Some(ChosenSave::Console(_)) => {
                self.keep_beside(&brought.copy, &console)?;
                // From here on the console alone has changed.
                self.agree(Some(brought.agreed), &record)?;
                if let Err(error) = self.send(&console, digest, &record) {
                    warn!(game = %self.id, %error, "the save that was chosen is not at its store");
                }
            }
            None => {
                return Ok(StoreSaves::Differ(DifferentSaves {
                    console: console.written,
                    store: held,
                }));
            }
        }
        Ok(StoreSaves::Ready)
    }

    /// Sends the save of the console, if it alone has changed.
    fn send_newer(&self) -> Result<(), StoreError> {
        let seen = self.record();
        let console = self.console("console")?;
        let now = self.record();
        if !now.unsent || now.ends != seen.ends {
            info!(game = %self.id, "a game started again before its save was copied");
            return Ok(());
        }
        let agreed = self.agreed(&seen);
        // A save that is missing deletes nothing at the store.
        let Some(digest) = &console.digest else {
            return Ok(self.agree(agreed, &seen)?);
        };
        if agreed
            .as_ref()
            .is_some_and(|agreed| agreed.digest == *digest)
        {
            return Ok(self.agree(agreed, &seen)?);
        }
        let held = self.state()?.map(|held| held.name);
        if held.is_some() && held != agreed.map(|agreed| agreed.save) {
            info!(game = %self.id, "the store holds another save, which the next start brings");
            return Ok(());
        }
        self.send(&console, digest, &seen)
    }

    fn send(&self, console: &Copy, digest: &str, seen: &Record) -> Result<(), StoreError> {
        let sent = self
            .store
            .send_save(self.game, &console.directory, self.language, self.pace)?;
        if let Some(save) = sent {
            self.agree(Some(self.agreement(digest, save)), seen)?;
            info!(game = %self.id, "a save went to its store");
        }
        Ok(())
    }

    fn cause(&self) -> Cause {
        Cause {
            by: self.store_id.clone(),
            session: Uuid::new_v4().to_string(),
        }
    }

    /// Keeps in the history the save of the store, `copy`, that the player did not choose.
    fn keep_beside(&self, copy: &Copy, console: &Copy) -> Result<(), StoreError> {
        let save = NewSave {
            game: self.id,
            seen: self.whole(console)?,
            prepare: &mut |save| copy.put(save, &self.places),
        };
        let library = self.library;
        match library.keep_beside(&self.profile, &self.cause(), save)? {
            true => Ok(()),
            false => Err(StoreError::NoRoom),
        }
    }

    /// The whole save of the console, of which `console` is a copy.
    fn whole(&self, console: &Copy) -> Result<Option<SaveState>, StoreError> {
        let whole = self.library.read_save(&self.profile, &self.id)?;
        if self.console("again")?.digest != console.digest {
            return Err(StoreError::Changed);
        }
        Ok(whole)
    }

    /// Puts the save that the store holds in the place of that of the console, which was
    /// `console`.
    fn bring(&self, brought: Brought, console: &Copy, seen: &Record) -> Result<(), StoreError> {
        let record = Record {
            agreed: Some(brought.agreed),
            unsent: false,
            ends: seen.ends,
        };
        let save = NewSave {
            game: self.id,
            seen: self.whole(console)?,
            prepare: &mut |save| {
                brought.copy.put(save, &self.places)?;
                write_json(save, STORE_RECORD, &record)
            },
        };
        let library = self.library;
        match library.replace_saves(&self.profile, &self.cause(), &mut [save])? {
            Replacement::Done => Ok(()),
            Replacement::NoRoom => Err(StoreError::NoRoom),
            Replacement::Changed(_) | Replacement::NoProfile => Err(StoreError::Changed),
        }
    }
}

/// A save that came from the store, and what it makes the console and the store agree on.
struct Brought {
    copy: Copy,
    agreed: Agreed,
}

fn read_record(save_dir: &Path) -> Record {
    let record = match read_whole(&save_dir.join(STORE_RECORD), RECORD_LIMIT) {
        Ok(record) => serde_json::from_slice(&record).map_err(io::Error::from),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Record::default(),
        Err(error) => Err(error),
    };
    record.unwrap_or_else(|error| {
        warn!(path = %save_dir.display(), %error, "nothing is known of what a store last held");
        Record::default()
    })
}

impl Store {
    /// Where copies of saves are compared, sent and received.
    fn saves_dir(&self) -> io::Result<PathBuf> {
        let directory = self.directory.join("saves");
        fs::create_dir_all(&directory)?;
        Ok(directory)
    }
}

impl Library {
    /// Makes the save of `profile` ready for a start of `game`, which is not open: a newer one
    /// that its store holds takes its place. `chosen` is what the player answered when this
    /// last found [`DifferentSaves`]. Ready at once for a game whose store keeps no save, and
    /// for a profile that did not sign in there.
    pub fn prepare_store_save(
        &self,
        game: &Game,
        profile: &ProfileId,
        chosen: Option<&ChosenSave>,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<StoreSaves, StoreError> {
        self.with_store_save(game, profile, language, pace, |kept| kept.prepare(chosen))
            .map(|saves| saves.unwrap_or(StoreSaves::Ready))
    }

    /// Notes that `game`, which its store may keep a save of, ended as it should for `profile`,
    /// or that it starts: what it saves is sent only once it ended so.
    pub fn mark_store_save(&self, game: &GameId, profile: &ProfileId, ended: bool) -> Result<()> {
        let of = self.game(game)?.and_then(|game| game.store);
        let account = of.and_then(|of| self.store_account(&of.game.store));
        let _saves = lock(&self.saves_lock);
        let save_dir = self.save_dir(profile, game);
        if account.is_none_or(|account| account.profile != *profile) || !save_dir.is_dir() {
            return Ok(());
        }
        let before = read_record(&save_dir);
        let record = Record {
            unsent: ended,
            ends: before.ends + u64::from(ended),
            ..before.clone()
        };
        if record != before {
            write_json(&save_dir, STORE_RECORD, &record)?;
        }
        Ok(())
    }

    /// Sends to their stores the saves of the games that ended since the last call. One that
    /// cannot be sent waits for the next.
    pub fn send_store_saves(&self, language: &str, pace: &dyn Fn() -> Pace) -> Result<()> {
        for game in self.games()? {
            let Some(account) =
                (game.store.as_ref()).and_then(|of| self.store_account(&of.game.store))
            else {
                continue;
            };
            let profile = account.profile;
            if !read_record(&self.save_dir(&profile, &game.id)).unsent {
                continue;
            }
            let sent =
                self.with_store_save(&game, &profile, language, pace, |kept| kept.send_newer());
            if let Err(error) = sent {
                warn!(game = %game.id, %error, "a save is not at its store");
            }
        }
        Ok(())
    }

    fn with_store_save<T>(
        &self,
        game: &Game,
        profile: &ProfileId,
        language: &str,
        pace: &dyn Fn() -> Pace,
        work: impl FnOnce(&Kept<'_>) -> Result<T, StoreError>,
    ) -> Result<Option<T>, StoreError> {
        let Some(of) = game.store.as_ref().map(|store| &store.game) else {
            return Ok(None);
        };
        let account = || {
            let account = self.store_account(&of.store);
            account.filter(|account| account.profile == *profile)
        };
        if account().is_none() {
            return Ok(None);
        }
        let (Some(install), Some(store)) = (self.store_install(game), self.store(&of.store)?)
        else {
            return Ok(None);
        };
        let content_dir = game
            .files
            .as_ref()
            .and_then(|files| files.content_dir.as_ref());
        let (false, Some(content_dir)) = (install.saves.is_empty(), content_dir) else {
            return Ok(None);
        };
        let _turn = turn(&store.saving, pace)?;
        // Another may have signed in meanwhile, which only happens between two turns.
        let Some(account) = account() else {
            return Ok(None);
        };
        let pace = &|| store.save_pace(pace);
        let Some(save_dir) = self.create_save_dir(profile, &game.id)? else {
            return Ok(None);
        };
        let kept = Kept {
            library: self,
            store: &store,
            store_id: of.store.to_string(),
            game: &of.game,
            id: game.id,
            account: account.account.id,
            profile: *profile,
            places: places(&install.saves, &save_dir, content_dir)?,
            save_dir,
            language,
            pace,
        };
        let done = work(&kept);
        if let Err(error) = store.saves_dir().and_then(|copies| delete_dir(&copies)) {
            warn!(game = %game.id, %error, "copies of its saves stay for now");
        }
        done.map(Some)
    }
}
