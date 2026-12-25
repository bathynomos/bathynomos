//! The saves that a store keeps of a game, and those of the console
//! ([ADR 0063](../../../../docs/adr/0063-stores-installed-apart.md#saves)).
//!
//! ```text
//! <data>/saves/<profile id>/<game id>/.store.json   what was last agreed on
//! <data>/saves/.arriving/<profile id>-<game id>/    a save that takes the place of another
//! <data>/history/<profile id>/<game id>/<number>/   one that was replaced
//! <data>/stores/<store id>/saves/                   copies being compared, sent or received
//! ```
//!
//! No date decides anything. The record tells what the console and the store held when they
//! were last the same: the side that has changed since is the newer one, and when both have,
//! the player chooses. A save arrives whole, and one that is replaced is in the history first.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, Pace, ProfileId};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use tracing::{info, warn};

use super::answers::{SaveFolder, SaveRoot, StoreSave};
use super::{InStore, Store, StoreError, emptied, turn};
use crate::library::{Game, Library, Result, lock, sync_dir, unix_seconds};
use crate::saves::{delete_dir, directory_name, entries};
use crate::whole::{hexadecimal, read_whole};

/// What the console and the store last agreed on, in a save directory.
pub(crate) const STORE_RECORD: &str = ".store.json";

/// Saves that are about to take the place of others, under the saves; no profile id has this
/// form.
pub(crate) const ARRIVING: &str = ".arriving";

/// What makes a save that arrives complete, written last.
const ARRIVAL: &str = "arrival.json";

/// What says where a save in the history comes from.
const REPLACED: &str = "replaced.json";

/// The folders of a save that arrives, or that is in the history.
const FOLDERS: &str = "folders";

/// How many replaced saves the history keeps of a game, for a profile.
const HISTORY_LENGTH: usize = 10;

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
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DifferentSaves {
    /// When a file of the console's was last written.
    pub console: SystemTime,
    /// That of the store.
    pub store: StoreSave,
}

/// The save that the player chose. The other one goes to the history.
#[derive(Clone, PartialEq, Eq, Debug)]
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

#[derive(Clone, Default, Serialize, Deserialize)]
struct Record {
    agreed: Option<Agreed>,
    /// Whether the game has ended since the store was last told of its save.
    #[serde(default)]
    unsent: bool,
}

/// One save, by the names that the console and the store give it.
#[derive(Clone, Serialize, Deserialize)]
struct Agreed {
    digest: String,
    save: String,
}

/// A save that arrived whole.
#[derive(Serialize, Deserialize)]
struct Arrival {
    /// Where each folder goes in the save directory.
    places: BTreeMap<String, String>,
    record: Record,
}

/// Where a save in the history comes from.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Origin {
    Console,
    Store,
}

#[derive(Serialize)]
struct Replaced<'a> {
    from: Origin,
    /// When it was replaced, by the clock of the console.
    replaced: i64,
    /// Where each folder was in the save directory.
    places: &'a BTreeMap<String, String>,
}

/// A copy of a save, a folder for each of those that its game has.
struct Copy {
    directory: PathBuf,
    /// Of its files; `None` without any.
    digest: Option<String>,
    written: SystemTime,
}

impl Copy {
    /// Looks at a save that is in `directory`.
    fn read(directory: PathBuf) -> io::Result<Self> {
        let mut files = Vec::new();
        list(&directory, "", &mut files)?;
        files.sort();
        let mut hasher = Sha256::new();
        let mut written = SystemTime::UNIX_EPOCH;
        for path in &files {
            let file = File::open(directory.join(path))?;
            let metadata = file.metadata()?;
            written = written.max(metadata.modified()?);
            for part in [path.len() as u64, metadata.len()] {
                hasher.update(part.to_le_bytes());
            }
            hasher.update(path);
            let mut file = BufReader::new(file);
            loop {
                let part = file.fill_buf()?;
                if part.is_empty() {
                    break;
                }
                hasher.update(part);
                let read = part.len();
                file.consume(read);
            }
        }
        Ok(Self {
            directory,
            digest: (!files.is_empty()).then(|| hexadecimal(&hasher.finalize().into())),
            written,
        })
    }
}

/// Adds the paths of the files below `path` of `directory`.
fn list(directory: &Path, path: &str, files: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(directory.join(path))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| io::Error::other("a save has a file whose name is not text"))?;
        let path = match path {
            "" => name.to_owned(),
            path => format!("{path}/{name}"),
        };
        if entry.file_type()?.is_dir() {
            list(directory, &path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// What a game finds in the directory at `path` of a layer; nothing when an overlay hides it.
fn entries_seen(path: &Path) -> io::Result<Vec<fs::DirEntry>> {
    match entries(path) {
        Err(error) if error.kind() == io::ErrorKind::NotADirectory => Ok(Vec::new()),
        entries => entries,
    }
}

/// Copies the files of `from`, if it is there, to the new directory `to`. Links, and what an
/// overlay leaves to hide a file of the game, are no part of a save.
fn copy_files(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in entries_seen(from)? {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_files(&path, &target)?;
        } else if kind.is_file() {
            fs::copy(&path, &target)?;
            let written = fs::metadata(&path)?.modified()?;
            File::options()
                .append(true)
                .open(&target)?
                .set_modified(written)?;
        }
    }
    Ok(())
}

/// Syncs all of the file system of `directory`.
fn sync_all(directory: &Path) -> io::Result<()> {
    Ok(rustix::fs::syncfs(File::open(directory)?)?)
}

/// `path` below the first of `roots`, with the names that its directories have there or in
/// the others: a Windows game finds them whatever their case.
fn spelled(roots: [&Path; 2], path: &str) -> io::Result<String> {
    let mut spelled = String::new();
    for name in path.split('/').filter(|name| *name != ".") {
        let mut found = None;
        for root in roots {
            for entry in entries_seen(&root.join(&spelled))? {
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
) -> io::Result<BTreeMap<String, String>> {
    let place = |folder: &SaveFolder| -> io::Result<String> {
        let layer = match folder.root {
            SaveRoot::Game => GAME_LAYER,
            SaveRoot::User => USER_LAYER,
        };
        let below = match folder.root {
            SaveRoot::Game => content_dir.to_owned(),
            SaveRoot::User => save_dir.join(layer),
        };
        let path = spelled([&save_dir.join(layer), &below], &folder.path)?;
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
    game: &'a str,
    id: GameId,
    profile: ProfileId,
    places: BTreeMap<String, String>,
    save_dir: PathBuf,
    language: &'a str,
    pace: &'a dyn Fn() -> Pace,
}

impl Kept<'_> {
    fn record(&self) -> Record {
        read_record(&self.save_dir)
    }

    fn write(&self, record: &Record) -> Result<()> {
        let _saves = lock(&self.library.saves_lock);
        write_json(&self.save_dir, STORE_RECORD, record)?;
        Ok(())
    }

    fn agree(&self, digest: Option<String>, save: String) -> Result<()> {
        self.write(&Record {
            agreed: digest.map(|digest| Agreed { digest, save }),
            unsent: false,
        })
    }

    /// A copy of the save of the console.
    fn console(&self) -> io::Result<Copy> {
        let directory = emptied(&self.store.saves_dir()?.join("console"))?;
        for (name, place) in &self.places {
            copy_files(&self.save_dir.join(place), &directory.join(name))?;
        }
        Copy::read(directory)
    }

    /// The save that the store holds.
    fn fetched(&self, save: &str) -> Result<Copy, StoreError> {
        let directory = self.store.saves_dir()?.join("store");
        self.store
            .fetch_save(self.game, save, &directory, self.language, self.pace)?;
        Ok(Copy::read(directory)?)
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
        let console = self.console()?;
        let Some(digest) = &console.digest else {
            self.bring(self.fetched(&held.name)?, &held.name)?;
            return Ok(StoreSaves::Ready);
        };
        if let Some(agreed) = &record.agreed {
            if agreed.save == held.name {
                return Ok(StoreSaves::Ready);
            }
            if agreed.digest == *digest {
                let brought = self.fetched(&held.name)?;
                self.keep(&console.directory, Origin::Console)?;
                self.bring(brought, &held.name)?;
                return Ok(StoreSaves::Ready);
            }
        }
        let brought = self.fetched(&held.name)?;
        if brought.digest == console.digest {
            self.agree(console.digest, held.name)?;
            return Ok(StoreSaves::Ready);
        }
        // A choice between saves that are no longer the same is none.
        match chosen.filter(|chosen| chosen.seen().store.name == held.name) {
            Some(ChosenSave::Store(_)) => {
                self.keep(&console.directory, Origin::Console)?;
                self.bring(brought, &held.name)?;
            }
            Some(ChosenSave::Console(_)) => {
                self.keep(&brought.directory, Origin::Store)?;
                self.send(&console)?;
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
        let record = self.record();
        let console = self.console()?;
        let agreed = record.agreed.as_ref();
        // A save that is missing deletes nothing at the store.
        let is_known = agreed.map(|agreed| &agreed.digest) == console.digest.as_ref();
        if is_known || console.digest.is_none() {
            self.write(&Record {
                unsent: false,
                ..record
            })?;
            return Ok(());
        }
        let held = self.state()?.map(|held| held.name);
        if held.is_some() && held.as_ref() != agreed.map(|agreed| &agreed.save) {
            info!(game = %self.id, "the store holds another save, which the next start brings");
            return Ok(());
        }
        self.send(&console)
    }

    fn send(&self, console: &Copy) -> Result<(), StoreError> {
        let sent = self
            .store
            .send_save(self.game, &console.directory, self.language, self.pace)?;
        if let Some(save) = sent {
            self.agree(console.digest.clone(), save)?;
        }
        Ok(())
    }

    /// Moves a copy that is about to be replaced to the history.
    fn keep(&self, copy: &Path, from: Origin) -> Result<()> {
        let history = self.library.history_dir(&self.profile, &self.id);
        fs::create_dir_all(&history)?;
        let replaced = Replaced {
            from,
            replaced: unix_seconds(SystemTime::now()),
            places: &self.places,
        };
        let new = emptied(&history.join("new"))?;
        fs::rename(copy, new.join(FOLDERS))?;
        write_json(&new, REPLACED, &replaced)?;
        sync_all(&new)?;
        let mut numbers: Vec<u64> = entries(&history)?
            .iter()
            .filter_map(directory_name)
            .collect();
        numbers.sort_unstable();
        let number = numbers.last().map_or(1, |last| last + 1);
        fs::rename(&new, history.join(number.to_string()))?;
        sync_dir(&history)?;
        numbers.push(number);
        let older = numbers.len().saturating_sub(HISTORY_LENGTH);
        for number in &numbers[..older] {
            delete_dir(&history.join(number.to_string()))?;
        }
        Ok(())
    }

    /// Puts the save `copy` of the store, named `save`, in the place of that of the console.
    fn bring(&self, copy: Copy, save: &str) -> Result<()> {
        let _saves = lock(&self.library.saves_lock);
        let arrivals = self.library.saves_dir().join(ARRIVING);
        fs::create_dir_all(&arrivals)?;
        let arriving = emptied(&arrivals.join(format!("{}-{}", self.profile, self.id)))?;
        let folders = arriving.join(FOLDERS);
        fs::rename(&copy.directory, &folders)?;
        // A folder that the store does not have is empty in its save.
        for name in self.places.keys() {
            fs::create_dir_all(folders.join(name))?;
        }
        sync_all(&arriving)?;
        let arrival = Arrival {
            places: self.places.clone(),
            record: Record {
                agreed: copy.digest.map(|digest| Agreed {
                    digest,
                    save: save.to_owned(),
                }),
                unsent: false,
            },
        };
        write_json(&arriving, ARRIVAL, &arrival)?;
        complete(&arriving, &self.save_dir)?;
        Ok(())
    }
}

/// Moves what arrived whole in `arriving` to the save directory `save_dir`. It can be done
/// again after a power cut at any step, and a save that did not arrive whole is deleted.
fn complete(arriving: &Path, save_dir: &Path) -> io::Result<()> {
    let arrival = match read_whole(&arriving.join(ARRIVAL), RECORD_LIMIT) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return delete_dir(arriving),
        arrival => serde_json::from_slice::<Arrival>(&arrival?)?,
    };
    // A folder can be in another, which is then replaced before it.
    let mut places: Vec<_> = arrival.places.iter().collect();
    places.sort_by_key(|(_, place)| place.len());
    for (name, place) in places {
        let arrived = arriving.join(FOLDERS).join(name);
        if !arrived.try_exists()? {
            continue;
        }
        fs::rename(&arrived, make_way(save_dir, place)?)?;
    }
    write_json(save_dir, STORE_RECORD, &arrival.record)?;
    sync_all(save_dir)?;
    delete_dir(arriving)
}

/// Clears `path` of the save directory `save_dir`, whose directories are created. What an
/// overlay left there to hide a directory of the game goes too.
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

/// Writes the file `name` of `directory` whole or not at all.
fn write_json(directory: &Path, name: &str, value: &impl Serialize) -> io::Result<()> {
    let beside = directory.join(format!("{name}.new"));
    fs::write(&beside, serde_json::to_vec(value)?)?;
    File::open(&beside)?.sync_all()?;
    fs::rename(&beside, directory.join(name))?;
    sync_dir(directory)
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
    pub fn mark_store_save(&self, game: &Game, profile: &ProfileId, ended: bool) -> Result<()> {
        let keeps = |of: &InStore| {
            let account = self.store_account(&of.store);
            account.is_some_and(|account| account.profile == *profile)
        };
        let _saves = lock(&self.saves_lock);
        let save_dir = self.save_dir(profile, &game.id);
        if !game.store.as_ref().is_some_and(|of| keeps(&of.game)) || !save_dir.is_dir() {
            return Ok(());
        }
        let record = read_record(&save_dir);
        if record.unsent != ended {
            write_json(
                &save_dir,
                STORE_RECORD,
                &Record {
                    unsent: ended,
                    ..record
                },
            )?;
        }
        Ok(())
    }

    /// Sends to their stores the saves of the games that ended since, but for `open`, a game
    /// that runs. One that cannot be sent waits for the next call.
    pub fn send_store_saves(
        &self,
        open: Option<&GameId>,
        language: &str,
        pace: &dyn Fn() -> Pace,
    ) -> Result<()> {
        for game in self.games()? {
            let Some(account) = (game.store.as_ref())
                .filter(|_| open != Some(&game.id))
                .and_then(|of| self.store_account(&of.game.store))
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
        let account = self.store_account(&of.store);
        if account.is_none_or(|account| account.profile != *profile) {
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
        let Some(save_dir) = self.create_save_dir(profile, &game.id)? else {
            return Ok(None);
        };
        let kept = Kept {
            library: self,
            store: &store,
            game: &of.game,
            id: game.id,
            profile: *profile,
            places: places(&install.saves, &save_dir, content_dir)?,
            save_dir,
            language,
            pace,
        };
        work(&kept).map(Some)
    }

    /// Completes the saves that were about to take the place of others.
    pub(crate) fn complete_arrivals(&self) -> Result<()> {
        for entry in entries(&self.saves_dir().join(ARRIVING))? {
            let name = entry.file_name();
            let ids = name.to_str().and_then(|name| {
                let (profile, game) = name.split_once('-')?;
                Some((profile.parse().ok()?, game.parse().ok()?))
            });
            let ids: Option<(ProfileId, GameId)> = ids;
            let Some((profile, game)) = ids else {
                warn!(?name, "not a save that arrives; left in place");
                continue;
            };
            let save_dir = self.save_dir(&profile, &game);
            // The profile was removed meanwhile, or the save.
            let completed = match save_dir.is_dir() {
                true => complete(&entry.path(), &save_dir),
                false => delete_dir(&entry.path()),
            };
            if let Err(error) = completed {
                warn!(%profile, %game, %error, "cannot put a save in its place");
            }
        }
        Ok(())
    }
}
