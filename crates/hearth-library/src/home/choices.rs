//! What happens to a save that another console made: it takes the place of an older one, or
//! waits beside one that it does not come from until the player chooses
//! ([ADR 0046](../../../../docs/adr/0046-saves-and-profiles-across-consoles.md#both-moved-forward)).
//!
//! ```text
//! <data>/home/waiting/<profile id>/<game id>/<revision>/   as `super::kept` describes
//! ```
//!
//! A save that arrives always goes there first, whole and durable. What follows is worked out
//! from the records alone, so that it can be done again after a power cut at any step.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use hearth_games::{GameId, ProfileId};
use hearth_save::{Contents, LocalRecord, Made, Record, Relation, RevisionId, SessionId};
use tracing::{info, warn};

use super::kept::KeptSave;
use super::saves::{CurrentSave, Found};
use crate::library::{Error, Library, Result, from_unix_seconds, lock, sync_dir};
use crate::saves::{Because, Copy, FOLDERS, copy_files, delete_dir, entries};

/// The states of one save that wait side by side at most, far above the consoles of a home.
const MAX_WAITING: usize = 64;

/// One state of a save, as the player tells it from another.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SaveVersion {
    pub revision: RevisionId,
    /// The console that made it, the date there, and how long the game had been played.
    pub made: Made,
    /// In bytes.
    pub size: u64,
    /// Whether it is the one that the game here goes on from.
    pub is_here: bool,
    /// Whether it says that the save was deleted everywhere.
    pub is_deletion: bool,
}

/// What waits before a game goes on.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct WaitingSaves {
    /// The saves of which none is the newer: the player chooses one. Empty when there is
    /// nothing to choose.
    pub choices: Vec<SaveVersion>,
    /// Those that only a newer version of Hearth can use.
    pub needing_newer_hearth: Vec<SaveVersion>,
    /// Whether a newer save cannot take the place of the one here until there is room to
    /// keep both.
    pub lacks_room: bool,
}

/// An earlier save that the player can go back to.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EarlierSave {
    /// Its number in the history of the game.
    pub number: u64,
    pub made: Made,
    /// When another took its place, by the clock of this console.
    pub replaced: SystemTime,
    /// In bytes.
    pub size: u64,
}

/// A run of a game, from [`Library::begin_session`] to [`Library::end_session`].
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Session {
    pub id: SessionId,
    /// Where the engine saves.
    pub save_dir: PathBuf,
}

/// A game that is open.
#[derive(Clone, Copy, Debug)]
pub(super) struct OpenGame {
    session: SessionId,
    /// Whether what it saved is whole and stays as it is for now.
    is_held: bool,
}

pub(super) type OpenGames = HashMap<(ProfileId, GameId), OpenGame>;

/// A save and what waits beside it, once all that needs no player is done.
pub(super) struct Settled {
    pub current: Found,
    /// Whether the current one is among the newest.
    is_current_newest: bool,
    /// The others, none newer than another.
    newest: Vec<KeptSave>,
    unreadable: Vec<KeptSave>,
    lacks_room: bool,
}

impl Library {
    /// What the player has to choose before `profile` starts `game`. A newer save that waited
    /// takes its place first. [`Error::GameOpen`] while the game runs.
    pub fn waiting_saves(&self, profile: &ProfileId, game: &GameId) -> Result<WaitingSaves> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        if self.keeps_sign_ins(game)? {
            return Ok(WaitingSaves::default());
        }
        let settled = self.settle(profile, game, true)?;
        let waiting = |save: &KeptSave| version(&save.offer.record, save.offer.contents.size());
        let unreadable = settled.unreadable.iter().map(waiting).collect();
        if settled.newest.is_empty() {
            return Ok(WaitingSaves {
                needing_newer_hearth: unreadable,
                ..WaitingSaves::default()
            });
        }
        let here = settled
            .current
            .record()
            .filter(|_| settled.is_current_newest);
        let here = here.map(|local| SaveVersion {
            is_here: true,
            ..version(&local.save, size_of(&settled.current))
        });
        let choices: Vec<_> = here
            .into_iter()
            .chain(settled.newest.iter().map(waiting))
            .collect();
        Ok(WaitingSaves {
            choices: if choices.len() > 1 {
                choices
            } else {
                Vec::new()
            },
            needing_newer_hearth: unreadable,
            lacks_room: settled.lacks_room,
        })
    }

    /// Makes the save `revision`, one of [`WaitingSaves::choices`], the one that `game` goes on
    /// from, here and on every console. The others go to the history. False when it is no
    /// longer among them: what waits is to be asked about again.
    pub fn choose_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        revision: RevisionId,
    ) -> Result<bool> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        let settled = self.settle(profile, game, true)?;
        let current = settled
            .current
            .record()
            .filter(|_| settled.is_current_newest);
        let newest = settled.newest.iter().map(|save| &save.offer.record);
        let all: Vec<_> = current
            .map(|local| &local.save)
            .into_iter()
            .chain(newest)
            .collect();
        let is_chosen = |record: &&Record| record.revision.id == revision;
        let (chosen, others): (Vec<_>, Vec<_>) = all.iter().copied().partition(is_chosen);
        let [chosen] = chosen[..] else {
            return Ok(false);
        };
        if others.is_empty() {
            return Ok(true);
        }
        let made = self.made(profile, game, SessionId::generate()?, SystemTime::now())?;
        let record = chosen.chosen_over(&others, made)?;
        info!(%profile, %game, "the player chose a save");
        match settled
            .newest
            .iter()
            .find(|save| save.offer.record.revision.id == revision)
        {
            Some(chosen) => {
                if let Found::Save(current) = &settled.current {
                    self.keep_current(profile, game, current, Because::Replaced)?;
                }
                self.put_save(profile, game, chosen, record)?;
                delete_dir(&chosen.directory)?;
            }
            None => {
                let local = current.cloned();
                let local = local.map_or_else(
                    || LocalRecord::new(record.clone(), Default::default()),
                    |local| LocalRecord {
                        save: record.clone(),
                        ..local
                    },
                );
                local.write(&self.save_dir(profile, game))?;
            }
        }
        // The ones not chosen are older now, and go to the history.
        self.settle(profile, game, true)?;
        Ok(true)
    }

    /// The earlier saves of `game`, the last one first.
    pub fn earlier_saves(&self, profile: &ProfileId, game: &GameId) -> Result<Vec<EarlierSave>> {
        let _saves = lock(&self.saves_lock);
        let earlier = self.earlier_entries(profile, game)?;
        let earlier = earlier.into_iter().rev().map(|entry| {
            Ok(EarlierSave {
                number: entry.number,
                made: entry.replaced.record.made,
                replaced: from_unix_seconds(entry.replaced.replaced),
                size: crate::saves::size_of(&entry.directory)?,
            })
        });
        earlier.collect()
    }

    /// Goes back to the earlier save `number` of `game`, here and on every console. The save
    /// that it replaces goes to the history. False without such a save;
    /// [`Error::GameOpen`] while the game runs.
    pub fn return_to_save(&self, profile: &ProfileId, game: &GameId, number: u64) -> Result<bool> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        let settled = self.settle(profile, game, true)?;
        if matches!(settled.current, Found::Unsettled) {
            return Ok(false);
        }
        let earlier = self.earlier_entries(profile, game)?;
        let Some(entry) = earlier.into_iter().find(|entry| entry.number == number) else {
            return Ok(false);
        };
        let made = self.made(profile, game, SessionId::generate()?, SystemTime::now())?;
        let current: Vec<_> = settled
            .current
            .record()
            .map(|local| &local.save)
            .into_iter()
            .collect();
        let record = entry.replaced.record.chosen_over(&current, made)?;
        // Read before the current one is kept: that may tidy the history.
        let is_whole = entry.replaced.places.is_empty();
        let target = if is_whole {
            let save = KeptSave::read(entry.directory.clone())?;
            if !save.is_whole() {
                warn!(path = %entry.directory.display(), "an earlier save is damaged");
                return Ok(false);
            }
            Some(save)
        } else {
            None
        };
        if let Found::Save(current) = &settled.current {
            self.keep_current(profile, game, current, Because::Replaced)?;
        }
        match target {
            Some(save) => self.put_save(profile, game, &save, record.clone())?,
            None => {
                // What a store knew of a save is a part of it: the rest stays as it is.
                let copy = self.home.directory.join("returning");
                delete_dir(&copy)?;
                copy_files(&entry.directory.join(FOLDERS), &copy)?;
                self.replace_folders(
                    profile,
                    game,
                    &Copy::read(copy)?,
                    &entry.replaced.places,
                    BTreeMap::new(),
                )?;
                self.current_save(profile, game, Some(record.made.session))?;
            }
        }
        info!(%profile, %game, "the player went back to an earlier save");
        let current = self.current_save(profile, game, None)?;
        self.tidy_history(profile, game, current.record().map(|local| &local.save))?;
        Ok(true)
    }

    /// Deletes what `profile` saved of `game`, with its history, here and on the consoles of
    /// the home. The others keep theirs in their history for a while. False when there is no
    /// save; [`Error::GameOpen`] while the game runs.
    pub fn delete_save_everywhere(&self, profile: &ProfileId, game: &GameId) -> Result<bool> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        let settled = self.settle(profile, game, true)?;
        let current = settled.current.record();
        if matches!(settled.current, Found::Unsettled)
            || (settled.newest.is_empty()
                && current.is_none_or(|local| local.save.content.is_none()))
        {
            return Ok(false);
        }
        let waiting = settled.newest.iter().chain(&settled.unreadable);
        let all: Vec<_> = current
            .map(|local| &local.save)
            .into_iter()
            .chain(waiting.map(|save| &save.offer.record))
            .collect();
        let made = self.made(profile, game, SessionId::generate()?, SystemTime::now())?;
        let record = Record::deleted(&all, made)?;
        let nothing = KeptSave {
            directory: PathBuf::new(),
            offer: hearth_peer::SaveOffer {
                player: *profile,
                game: *game,
                title: String::new(),
                record: record.clone(),
                contents: Contents::default(),
            },
        };
        self.put_save(profile, game, &nothing, record)?;
        delete_dir(&self.waiting_dir_of(profile, game))?;
        delete_dir(&self.history_dir(profile, game))?;
        info!(%profile, %game, "the player deleted a save everywhere");
        Ok(true)
    }

    /// Makes the save of `profile` ready for a run of `game`, which is about to start: the save
    /// as it is goes to the history, and one that a game could leave half written is marked
    /// so until the run has ended. `None` without such a profile.
    ///
    /// Ask [`Library::waiting_saves`] before: what waits then goes on waiting.
    pub fn begin_session(&self, profile: &ProfileId, game: &GameId) -> Result<Option<Session>> {
        let Some(save_dir) = self.create_save_dir(profile, game)? else {
            return Ok(None);
        };
        let _saves = lock(&self.saves_lock);
        let id = SessionId::generate()?;
        if self.keeps_sign_ins(game)? {
            return Ok(Some(Session { id, save_dir }));
        }
        // Another run of the same game would have ended without a word.
        lock(&self.home.open).remove(&(*profile, *game));
        let settled = self.settle(profile, game, true)?;
        if let Found::Save(save) = &settled.current
            && let Err(error) = self.keep_current(profile, game, save, Because::Played)
        {
            warn!(%game, %error, "a game starts without its save in the history");
        }
        if self.may_be_cut(game)? && !matches!(settled.current, Found::Unsettled) {
            let local = match settled.current {
                Found::Save(CurrentSave { record, .. }) | Found::Nothing(Some(record)) => record,
                Found::Nothing(None) | Found::Unsettled => {
                    let made = self.made(profile, game, id, SystemTime::now())?;
                    let empty = Contents::default().digest();
                    LocalRecord::new(Record::first(empty, None, made)?, Default::default())
                }
            };
            let marked = LocalRecord {
                is_in_use: true,
                ..local
            };
            marked.write(&save_dir)?;
        }
        let open = OpenGame {
            session: id,
            is_held: false,
        };
        lock(&self.home.open).insert((*profile, *game), open);
        Ok(Some(Session { id, save_dir }))
    }

    /// Notes that a game that runs is paused and that its engine has saved all it had to, so
    /// that the other consoles get its save now. Nothing leaves of a game that could be
    /// writing, as those for a computer.
    pub fn hold_session(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        if self.may_be_cut(game)? {
            return Ok(());
        }
        let session = match lock(&self.home.open).get_mut(&(*profile, *game)) {
            Some(open) => {
                open.is_held = true;
                open.session
            }
            None => return Ok(()),
        };
        self.current_save(profile, game, Some(session))?;
        Ok(())
    }

    /// Notes that a paused game goes on.
    pub fn resume_session(&self, profile: &ProfileId, game: &GameId) {
        // A save that is being read is read to its end before the game writes in it.
        let _saves = lock(&self.saves_lock);
        if let Some(open) = lock(&self.home.open).get_mut(&(*profile, *game)) {
            open.is_held = false;
        }
    }

    /// Ends a run of `game`. `is_whole` tells whether the game ended as it should with all
    /// that it saved written: after a crash, or with a save that its engine could not write,
    /// what is there stays on this console until a later run has ended so. A save that
    /// arrived meanwhile takes its place, or waits for the next start.
    pub fn end_session(&self, profile: &ProfileId, game: &GameId, is_whole: bool) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        let Some(open) = lock(&self.home.open).remove(&(*profile, *game)) else {
            return Ok(());
        };
        let is_in_use = !is_whole;
        match self.current_save(profile, game, Some(open.session))? {
            Found::Save(CurrentSave { record, .. }) | Found::Nothing(Some(record))
                if record.is_in_use != is_in_use =>
            {
                LocalRecord {
                    is_in_use,
                    ..record
                }
                .write(&self.save_dir(profile, game))?;
            }
            _ => {}
        }
        let settled = self.settle(profile, game, false)?;
        let current = settled.current.record().map(|local| &local.save);
        self.tidy_history(profile, game, current)
    }

    /// Whether nothing of the save of `game` can be read now, because it runs.
    pub(super) fn is_running(&self, profile: &ProfileId, game: &GameId) -> bool {
        lock(&self.home.open)
            .get(&(*profile, *game))
            .is_some_and(|open| !open.is_held)
    }

    pub(super) fn is_open(&self, profile: &ProfileId, game: &GameId) -> bool {
        lock(&self.home.open).contains_key(&(*profile, *game))
    }

    fn check_closed(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        if self.is_open(profile, game) {
            return Err(Error::GameOpen);
        }
        Ok(())
    }

    /// Does all that needs no player for the save of `profile` for `game`, which does not run:
    /// the newest save takes its place, and the older ones go to the history. `is_starting`
    /// tells that the game is about to be played here, which makes what was carried for it
    /// an ordinary save. The caller holds `saves_lock`.
    pub(super) fn settle(
        &self,
        profile: &ProfileId,
        game: &GameId,
        is_starting: bool,
    ) -> Result<Settled> {
        let current = self.current_save(profile, game, None)?;
        if is_starting || !matches!(current, Found::Nothing(None)) {
            self.adopt_carried(profile, game)?;
        }
        let waiting = self.kept_in(&self.waiting_dir_of(profile, game))?;
        let (readable, unreadable): (Vec<_>, Vec<_>) = waiting
            .into_iter()
            .partition(|save| is_readable(&save.offer.record));
        let mut settled = Settled {
            current,
            is_current_newest: true,
            newest: Vec::new(),
            unreadable,
            lacks_room: false,
        };
        if matches!(settled.current, Found::Unsettled) {
            return Ok(settled);
        }
        for save in readable {
            self.settle_one(profile, game, &mut settled, save)?;
        }
        let has_current = settled.current.record().is_some();
        if (has_current && settled.is_current_newest) || settled.newest.len() != 1 {
            return Ok(settled);
        }
        let Some(newest) = settled.newest.pop() else {
            return Ok(settled);
        };
        let session = newest.offer.record.made.session;
        let put = match &settled.current {
            // A game that is paused often elsewhere sends each time how far it is.
            Found::Save(current) if current.record.save.made.session == session => {
                self.keep_current(profile, game, current, Because::Played)
            }
            Found::Save(current) => self.keep_current(profile, game, current, Because::Replaced),
            _ => Ok(()),
        };
        let record = newest.offer.record.clone();
        match put.and_then(|()| self.put_save(profile, game, &newest, record)) {
            Err(error) if is_lack_of_room(&error) => {
                warn!(%game, "a newer save waits for room");
                settled.lacks_room = true;
                settled.newest.push(newest);
                return Ok(settled);
            }
            put => put?,
        }
        delete_dir(&newest.directory)?;
        settled.is_current_newest = true;
        settled.current = self.current_save(profile, game, None)?;
        let current = settled.current.record().map(|local| &local.save);
        self.tidy_history(profile, game, current)?;
        Ok(settled)
    }

    /// Places one waiting save among those already looked at.
    fn settle_one(
        &self,
        profile: &ProfileId,
        game: &GameId,
        settled: &mut Settled,
        mut save: KeptSave,
    ) -> Result<()> {
        if let Some(local) = settled.current.record().cloned() {
            match save.offer.record.relation(&local.save) {
                Relation::Same => {
                    let joined = local.save.joined(&save.offer.record);
                    if joined != local.save {
                        let local = LocalRecord {
                            save: joined,
                            ..local
                        };
                        local.write(&self.save_dir(profile, game))?;
                        settled.current = self.current_save(profile, game, None)?;
                    }
                    return Ok(delete_dir(&save.directory)?);
                }
                Relation::Older => return self.set_waiting_aside(profile, game, &save),
                Relation::Newer => settled.is_current_newest = false,
                Relation::Apart => {}
            }
        }
        let mut newest = Vec::new();
        let mut is_dropped = false;
        for other in std::mem::take(&mut settled.newest) {
            match save.offer.record.relation(&other.offer.record) {
                Relation::Same if !is_dropped => {
                    save.offer.record = save.offer.record.joined(&other.offer.record);
                    save.describe()?;
                    delete_dir(&other.directory)?;
                }
                Relation::Newer if !is_dropped => {
                    self.set_waiting_aside(profile, game, &other)?;
                }
                Relation::Older if !is_dropped => {
                    self.set_waiting_aside(profile, game, &save)?;
                    is_dropped = true;
                    newest.push(other);
                }
                _ => newest.push(other),
            }
        }
        if !is_dropped {
            newest.push(save);
        }
        settled.newest = newest;
        Ok(())
    }

    /// Moves a waiting save that another comes from to the history. A deletion has nothing to
    /// keep.
    fn set_waiting_aside(&self, profile: &ProfileId, game: &GameId, save: &KeptSave) -> Result<()> {
        if save.offer.record.content.is_none() {
            return Ok(delete_dir(&save.directory)?);
        }
        self.keep_waiting(profile, game, save)
    }

    /// Settles every save that something waits beside, after a power cut. A game that cannot be
    /// settled now is when it starts.
    pub(crate) fn settle_waiting_saves(&self) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        for profile in self.profiles()? {
            for entry in entries(&self.waiting_dir().join(profile.id.to_string()))? {
                let Some(game) = crate::saves::directory_name::<GameId>(&entry) else {
                    continue;
                };
                if let Err(error) = self.settle(&profile.id, &game, false) {
                    warn!(profile = %profile.id, %game, %error, "a save goes on waiting");
                }
            }
        }
        Ok(())
    }

    /// Where a save that arrived goes. `None` when too many wait already.
    pub(super) fn waiting_place(
        &self,
        profile: &ProfileId,
        game: &GameId,
        revision: &RevisionId,
    ) -> Result<Option<PathBuf>> {
        let directory = self.waiting_dir_of(profile, game);
        if entries(&directory)?.len() >= MAX_WAITING {
            return Ok(None);
        }
        create_durably(&directory)?;
        Ok(Some(directory.join(revision.to_string())))
    }

    /// The saves that are kept in `directory`. One that says not what it is, is left out.
    pub(super) fn kept_in(&self, directory: &Path) -> Result<Vec<KeptSave>> {
        let mut kept = Vec::new();
        for entry in entries(directory)? {
            match KeptSave::read(entry.path()) {
                Ok(save) => kept.push(save),
                Err(error) => {
                    warn!(path = %entry.path().display(), %error, "a save cannot be read");
                }
            }
        }
        kept.sort_by_key(|save| save.offer.record.revision.id);
        Ok(kept)
    }

    pub(super) fn waiting_dir(&self) -> PathBuf {
        self.home.directory.join("waiting")
    }

    pub(crate) fn waiting_dir_of(&self, profile: &ProfileId, game: &GameId) -> PathBuf {
        self.waiting_dir()
            .join(profile.to_string())
            .join(game.to_string())
    }
}

/// Whether this version can use a save. The first format of each system has no name, and one
/// that was changed together with those of other games is half of a change alone.
pub(super) fn is_readable(record: &Record) -> bool {
    record.format.is_none() && record.together.is_empty()
}

/// Creates a directory of the home so that a power cut does not lose what is put in it.
pub(super) fn create_durably(directory: &Path) -> io::Result<()> {
    if directory.is_dir() {
        return Ok(());
    }
    if let Some(parent) = directory.parent() {
        create_durably(parent)?;
        fs::create_dir(directory)?;
        sync_dir(parent)?;
    }
    Ok(())
}

pub(super) fn is_lack_of_room(error: &Error) -> bool {
    match error {
        Error::NoRoom => true,
        Error::Io(error) => matches!(
            error.kind(),
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
        ),
        _ => false,
    }
}

fn version(record: &Record, size: u64) -> SaveVersion {
    SaveVersion {
        revision: record.revision.id,
        made: record.made.clone(),
        size,
        is_here: false,
        is_deletion: record.content.is_none(),
    }
}

fn size_of(found: &Found) -> u64 {
    match found {
        Found::Save(save) => save.contents.size(),
        Found::Nothing(_) | Found::Unsettled => 0,
    }
}
