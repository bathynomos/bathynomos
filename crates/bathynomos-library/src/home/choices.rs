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

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bathynomos_games::{GameId, ProfileId};
use bathynomos_save::{Contents, LocalRecord, Made, Record, Relation, RevisionId, SessionId};
use tracing::{error, info, warn};

use super::kept::KeptSave;
use super::open::Access;
use super::saves::{CurrentSave, Found};
use super::sent::sender;
use crate::library::{Error, Library, Result, from_unix_seconds, lock, sync_dir};
use crate::saves::{delete_dir, directory_name, entries};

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
    /// The key of the device that sent it; none for one that was played here.
    pub sent_by: Option<String>,
}

/// What waits before a game goes on.
#[derive(Clone, PartialEq, Eq, Default, Debug)]
pub struct WaitingSaves {
    /// The saves of which none is the newer: the player chooses one. Empty when there is
    /// nothing to choose.
    pub choices: Vec<SaveVersion>,
    /// Those that only a newer version of BathynomOS can use.
    pub needing_newer_bathynomos: Vec<SaveVersion>,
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
    /// As in [`SaveVersion`].
    pub sent_by: Option<String>,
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

/// A save and what waits beside it, once all that needs no player is done.
pub(super) struct Settled {
    pub current: Found,
    /// Whether the current one is among the newest.
    is_current_newest: bool,
    /// The others, none newer than another.
    newest: Vec<KeptSave>,
    unreadable: Vec<KeptSave>,
    lacks_room: bool,
    /// Whether one that waited went to the history.
    has_set_aside: bool,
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
        let settled = self.settle_newest(profile, game, true)?;
        let waiting = |save: &KeptSave| SaveVersion {
            sent_by: Some(sender(&save.directory)),
            ..version(&save.offer.record, save.offer.contents.size())
        };
        let unreadable = settled.unreadable.iter().map(waiting).collect();
        if settled.newest.is_empty() {
            return Ok(WaitingSaves {
                needing_newer_bathynomos: unreadable,
                ..WaitingSaves::default()
            });
        }
        let here = settled
            .current
            .record()
            .filter(|_| settled.is_current_newest);
        let here = here.map(|local| SaveVersion {
            is_here: true,
            sent_by: local.arrived_from.clone(),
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
            needing_newer_bathynomos: unreadable,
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
        let settled = self.settle_newest(profile, game, true)?;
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
        let mut not_chosen: BTreeSet<_> = record.replaced.clone();
        // Those of a choice before, which waited for room.
        not_chosen.extend(current.iter().flat_map(|local| &local.not_chosen));
        let local = LocalRecord {
            not_chosen,
            ..LocalRecord::new(record, BTreeSet::new())
        };
        info!(%profile, %game, "the player chose a save");
        match settled
            .newest
            .iter()
            .find(|save| save.offer.record.revision.id == revision)
        {
            Some(chosen) => {
                // The player goes on from it, wherever it was played.
                self.put_kept(profile, game, chosen, local, true)?;
                delete_dir(&chosen.directory)?;
            }
            None => {
                let kept = current.map(|current| LocalRecord {
                    save: local.save.clone(),
                    not_chosen: local.not_chosen.clone(),
                    ..current.clone()
                });
                kept.unwrap_or(local).write(&self.save_dir(profile, game))?;
            }
        }
        // The others are older now.
        if let Err(error) = self.settle_newest(profile, game, true) {
            warn!(%game, %error, "the saves that were not chosen go on waiting");
        }
        Ok(true)
    }

    /// The earlier saves of `game`, the last one first, without the copy of the one that the
    /// game goes on from.
    pub fn earlier_saves(&self, profile: &ProfileId, game: &GameId) -> Result<Vec<EarlierSave>> {
        let _saves = lock(&self.saves_lock);
        if self.keeps_sign_ins(game)? {
            return Ok(Vec::new());
        }
        // While the game runs, its save is another one than the copy made as it started.
        let current = if self.is_save_open(profile, game) {
            None
        } else {
            let current = self.current_save(profile, game, None)?;
            current.record().and_then(|local| local.save.content)
        };
        let earlier = self.earlier_entries(profile, game)?;
        let mut saves = Vec::new();
        for entry in earlier.into_iter().rev() {
            let content = entry.record.as_ref().and_then(|record| record.content);
            if content.is_some() && content == current {
                continue;
            }
            // One whose content is not that of its record cannot be returned to.
            saves.extend(self.earlier_save(game, &entry)?.map(|save| EarlierSave {
                number: entry.number,
                made: save.record.save.made,
                sent_by: entry.sent_by().map(ToOwned::to_owned),
                replaced: from_unix_seconds(entry.replaced.replaced),
                size: save.contents.size(),
            }));
        }
        Ok(saves)
    }

    /// The states of the save of `game` that other devices sent and that would go with it.
    pub(crate) fn arrived_saves(
        &self,
        profile: &ProfileId,
        game: &GameId,
    ) -> Result<BTreeSet<RevisionId>> {
        let here = LocalRecord::read(&self.save_dir(profile, game))
            .ok()
            .flatten();
        let here = here.filter(|local| local.arrived_from.is_some());
        let mut arrived: BTreeSet<_> = here
            .map(|local| local.save.revision.id)
            .into_iter()
            .collect();
        for directory in [
            self.waiting_dir_of(profile, game),
            self.carried_dir_of(profile, game),
        ] {
            arrived.extend(
                entries(&directory)?
                    .iter()
                    .filter_map(directory_name::<RevisionId>),
            );
        }
        Ok(arrived)
    }

    /// Goes back to the earlier save `number` of `game`, here and on every console. The save
    /// that it replaces goes to the history. False without such a save;
    /// [`Error::GameOpen`] while the game runs.
    pub fn return_to_save(&self, profile: &ProfileId, game: &GameId, number: u64) -> Result<bool> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        let settled = self.settle_newest(profile, game, true)?;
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
        let Some(earlier) = self.earlier_save(game, &entry)? else {
            return Ok(false);
        };
        let record = earlier.record.save.chosen_over(&current, made)?;
        let record = LocalRecord::new(record, BTreeSet::new());
        let new = (&record, earlier.contents.size());
        self.put_save(profile, game, new, true, &|to| {
            delete_dir(to)?;
            crate::saves::copy(&entry.save(), to)
        })?;
        info!(%profile, %game, "the player went back to an earlier save");
        self.tidy_history(profile, game, Some(&record), None)?;
        Ok(true)
    }

    /// Deletes what `profile` saved of `game`, with its history, here and on the consoles of
    /// the home. The others keep theirs in their history for a while. False when there is no
    /// save, or when one came from another device that is not among the `known` ones, those of
    /// [`Save::arrived`](crate::Save::arrived); [`Error::GameOpen`] while the game runs.
    pub fn delete_save_everywhere(
        &self,
        profile: &ProfileId,
        game: &GameId,
        known: &BTreeSet<RevisionId>,
    ) -> Result<bool> {
        let _saves = lock(&self.saves_lock);
        self.check_closed(profile, game)?;
        if !self.arrived_saves(profile, game)?.is_subset(known) {
            info!(%profile, %game, "a save came before the player deleted the one they knew");
            return Ok(false);
        }
        let settled = self.settle_newest(profile, game, true)?;
        let current = settled.current.record();
        if matches!(settled.current, Found::Unsettled) {
            return Ok(false);
        }
        let history = self.history_dir(profile, game);
        if settled.newest.is_empty()
            && settled.unreadable.is_empty()
            && current.is_none_or(|local| local.save.content.is_none())
        {
            // What a deletion left here, which the other consoles know of.
            let is_any = !entries(&history)?.is_empty();
            delete_dir(&history)?;
            return Ok(self.delete_saves_of_player_engines(profile, game)? || is_any);
        }
        let waiting = settled.newest.iter().chain(&settled.unreadable);
        let all: Vec<_> = current
            .map(|local| &local.save)
            .into_iter()
            .chain(waiting.map(|save| &save.offer.record))
            .collect();
        let made = self.made(profile, game, SessionId::generate()?, SystemTime::now())?;
        let record = Record::deleted(&all, made)?;
        self.put_deletion(profile, game, &record)?;
        delete_dir(&self.waiting_dir_of(profile, game))?;
        delete_dir(&history)?;
        self.delete_saves_of_player_engines(profile, game)?;
        info!(%profile, %game, "the player deleted a save everywhere");
        Ok(true)
    }

    /// Makes the save of `profile` ready for a run of `game`, which is about to start: the save
    /// as it is goes to the history, and one that a game could leave half written is marked
    /// so until the run has ended. `None` without such a profile. The saves of the engines that
    /// players bring stay here, and have no sessions: see [`Library::create_save_dir`].
    ///
    /// Ask [`Library::waiting_saves`] before: what waits then goes on waiting. The game starts
    /// whatever keeps its save from the history or from the other consoles, which is logged.
    pub fn begin_session(&self, profile: &ProfileId, game: &GameId) -> Result<Option<Session>> {
        let Some(save_dir) = self.create_save_dir(profile, game, None)? else {
            return Ok(None);
        };
        let _saves = lock(&self.saves_lock);
        let id = SessionId::generate()?;
        if self.keeps_sign_ins(game)? {
            return Ok(Some(Session { id, save_dir }));
        }
        // Another run of the same game would have ended without a word.
        lock(&self.home.open).end(profile, game);
        if let Err(error) = self.prepare_session(profile, game, id) {
            warn!(%profile, %game, %error, "a game starts with its save as it is");
        }
        lock(&self.home.open).begin(profile, game, id);
        Ok(Some(Session { id, save_dir }))
    }

    fn prepare_session(&self, profile: &ProfileId, game: &GameId, id: SessionId) -> Result<()> {
        let current = match self.settle_newest(profile, game, true) {
            Ok(settled) => settled.current,
            Err(error) => {
                warn!(%game, %error, "a game starts beside saves that go on waiting");
                self.current_save(profile, game, None)?
            }
        };
        if let Found::Save(save) = &current
            && let Err(error) = self.keep_current(profile, game, save)
        {
            warn!(%game, %error, "a game starts without its save in the history");
        }
        if self.may_be_cut(game)? && !matches!(current, Found::Unsettled) {
            let local = match current {
                Found::Save(CurrentSave { record, .. }) | Found::Nothing(Some(record)) => record,
                Found::Nothing(None) | Found::Unsettled => {
                    let made = self.made(profile, game, id, SystemTime::now())?;
                    let empty = Contents::default().digest();
                    LocalRecord::new(Record::first(empty, None, made)?, BTreeSet::new())
                }
            };
            let marked = LocalRecord {
                is_in_use: true,
                ..local
            };
            marked.write(&self.save_dir(profile, game))?;
        }
        Ok(())
    }

    /// Notes that a game that runs is paused and that its engine has saved all it had to, so
    /// that the other consoles get its save now. Nothing leaves of a game that could be
    /// writing, as those for a computer.
    pub fn hold_session(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        if self.may_be_cut(game)? {
            return Ok(());
        }
        let session = lock(&self.home.open).hold(profile, game, true);
        if session.is_some() {
            self.current_save(profile, game, session)?;
        }
        Ok(())
    }

    /// The open games that their player went on with on another console, from what they saved
    /// here, each with the save made there.
    pub fn gone_further(&self) -> Result<Vec<(ProfileId, GameId, SaveVersion)>> {
        let _saves = lock(&self.saves_lock);
        let mut further = Vec::new();
        let open = lock(&self.home.open).all();
        for (profile, game) in open {
            let Ok(Some(local)) = LocalRecord::read(&self.save_dir(&profile, &game)) else {
                continue;
            };
            let waiting = self.kept_in(&self.waiting_dir_of(&profile, &game))?;
            let newer = waiting.iter().find(|save| {
                let record = &save.offer.record;
                is_readable(record)
                    && record.content.is_some()
                    && record.relation(&local.save) == Relation::Newer
            });
            further.extend(newer.map(|save| {
                let size = save.offer.contents.size();
                let version = SaveVersion {
                    sent_by: Some(sender(&save.directory)),
                    ..version(&save.offer.record, size)
                };
                (profile, game, version)
            }));
        }
        Ok(further)
    }

    /// Notes that a paused game goes on, or is about to close, which may write its save too. A
    /// read of the save that goes on meanwhile comes to nothing.
    pub fn resume_session(&self, profile: &ProfileId, game: &GameId) {
        lock(&self.home.open).hold(profile, game, false);
    }

    /// Ends a run of `game`. `is_whole` tells whether the game ended as it should with all
    /// that it saved written: after a crash, or with a save that its engine could not write,
    /// what is there stays on this console until a later run has ended so. A save that
    /// arrived meanwhile takes its place, or waits for the next start.
    ///
    /// A game that a shell left running stays open for the next one, which ends it here as any
    /// other.
    pub fn end_session(&self, profile: &ProfileId, game: &GameId, is_whole: bool) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        let Some(session) = lock(&self.home.open).end(profile, game) else {
            return Ok(());
        };
        let is_in_use = !is_whole;
        match self.current_save(profile, game, Some(session))? {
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
        let settled = self.settle_newest(profile, game, false)?;
        self.tidy_history(profile, game, settled.current.record(), Some(session))
    }

    /// Copies the save of a game that ended to the history, so that its next start does not have
    /// to. The saves of the other games are free meanwhile. Nothing is done for a game that
    /// started again since: that start kept its save.
    pub fn keep_ended(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        let to_keep = || match self.current_save(profile, game, None)? {
            Found::Save(save) if !self.is_kept_last(profile, game, &save)? => Ok(Some(save)),
            _ => Ok::<_, Error>(None),
        };
        let (ended, begun) = {
            let _saves = lock(&self.saves_lock);
            if self.is_save_open(profile, game) || self.keeps_sign_ins(game)? {
                return Ok(());
            }
            let begun = lock(&self.home.open).begun(profile, game);
            (to_keep()?, begun)
        };
        let Some(ended) = ended else {
            return Ok(());
        };
        let copy = self.copy_current(profile, game, &ended)?;
        let _saves = lock(&self.saves_lock);
        if lock(&self.home.open).begun(profile, game) == begun
            && let Some(now) = to_keep()?
            && now.record.save.content == ended.record.save.content
        {
            self.enter_current(profile, game, &now, copy)?;
        }
        Ok(())
    }

    /// Ends the runs that a shell before this one left open, but for those of the games that
    /// still run. Nothing tells how they ended.
    pub fn end_other_sessions(&self, running: &[(ProfileId, GameId)]) {
        let open = lock(&self.home.open).all();
        for (profile, game) in open {
            if running.contains(&(profile, game)) {
                continue;
            }
            if let Err(error) = self.end_session(&profile, &game, false) {
                warn!(%profile, %game, %error, "a save stays as a game left it");
            }
        }
    }

    fn put_kept(
        &self,
        profile: &ProfileId,
        game: &GameId,
        kept: &KeptSave,
        record: LocalRecord,
        is_held: bool,
    ) -> Result<()> {
        let new = (&record, kept.offer.contents.size());
        self.put_save(profile, game, new, is_held, &|to| kept.lay_out(to))
    }

    /// Whether nothing of the save of `game` can be read now, because it runs.
    pub(super) fn is_running(&self, profile: &ProfileId, game: &GameId) -> bool {
        lock(&self.home.open).access(profile, game) == Access::Running
    }

    pub(crate) fn is_save_open(&self, profile: &ProfileId, game: &GameId) -> bool {
        lock(&self.home.open).is_open(profile, game)
    }

    fn check_closed(&self, profile: &ProfileId, game: &GameId) -> Result<()> {
        if self.is_save_open(profile, game) {
            return Err(Error::GameOpen);
        }
        Ok(())
    }

    /// Does all that needs no player for the save of `profile` for `game`, which does not run:
    /// the newest save takes its place, and the older ones go to the history. `is_starting`
    /// tells that the game is about to be played here, which makes what was carried for it
    /// an ordinary save. The caller holds `saves_lock`.
    pub(super) fn settle_newest(
        &self,
        profile: &ProfileId,
        game: &GameId,
        is_starting: bool,
    ) -> Result<Settled> {
        let settled = self.settle_all(profile, game, is_starting)?;
        if settled.has_set_aside {
            self.tidy_history(profile, game, settled.current.record(), None)?;
        }
        Ok(settled)
    }

    fn settle_all(&self, profile: &ProfileId, game: &GameId, is_starting: bool) -> Result<Settled> {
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
            has_set_aside: false,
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
        // Only what was played here may be nowhere else. A console that sends a save each time
        // that its game pauses replaces the ones that it sent before.
        let is_held = match &settled.current {
            Found::Save(current) => current.record.arrived_from.is_none(),
            Found::Nothing(_) | Found::Unsettled => false,
        };
        let from = Some(sender(&newest.directory));
        let not_chosen = settled.current.record().map(|local| &local.not_chosen);
        let record = LocalRecord {
            arrived_from: from.clone(),
            not_chosen: not_chosen.cloned().unwrap_or_default(),
            ..LocalRecord::new(newest.offer.record.clone(), BTreeSet::new())
        };
        match self.put_kept(profile, game, &newest, record, is_held) {
            Err(error) if is_lack_of_room(&error) => {
                warn!(%game, "a newer save waits for room");
                settled.lacks_room = true;
                settled.newest.push(newest);
                return Ok(settled);
            }
            // It is tried again each time, and the game goes on from the save that is here.
            Err(error) => {
                error!(%game, %error, "a newer save cannot take its place");
                settled.newest.push(newest);
                return Ok(settled);
            }
            Ok(()) => {}
        }
        delete_dir(&newest.directory)?;
        settled.is_current_newest = true;
        settled.current = self.current_save(profile, game, None)?;
        if let Found::Save(CurrentSave { record, .. }) = &mut settled.current
            && record.arrived_from.is_none()
        {
            // Without what this console keeps for itself in a save, it is another state, but
            // still none that was played here.
            record.arrived_from = from;
            record.write(&self.save_dir(profile, game))?;
        }
        settled.has_set_aside = true;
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
                Relation::Older => {
                    let is_held = local.not_chosen.contains(&save.offer.record.revision.id);
                    return self.set_waiting_aside(profile, game, settled, &save, is_held);
                }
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
                    self.set_waiting_aside(profile, game, settled, &other, false)?;
                }
                Relation::Older if !is_dropped => {
                    self.set_waiting_aside(profile, game, settled, &save, false)?;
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

    /// Moves a waiting save that another comes from to the history, held if the player did not
    /// choose it, or leaves it where it is until that is possible: no word of another device
    /// deletes a save. A deletion has nothing to keep.
    fn set_waiting_aside(
        &self,
        profile: &ProfileId,
        game: &GameId,
        settled: &mut Settled,
        save: &KeptSave,
        is_held: bool,
    ) -> Result<()> {
        if save.offer.record.content.is_none() {
            return Ok(delete_dir(&save.directory)?);
        }
        match self.keep_waiting(profile, game, save, is_held) {
            Ok(()) => settled.has_set_aside = true,
            Err(error) => {
                settled.lacks_room |= is_lack_of_room(&error);
                warn!(%game, %error, "an older save goes on waiting");
            }
        }
        Ok(())
    }

    /// Settles every save that something waits beside, after a power cut. A game that cannot be
    /// settled now is when it starts.
    pub(crate) fn settle_waiting_saves(&self) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        for profile in self.profiles()? {
            for entry in entries(&self.waiting_dir().join(profile.id.to_string()))? {
                let Some(game) = directory_name::<GameId>(&entry)
                    .filter(|game| !self.is_save_open(&profile.id, game))
                else {
                    continue;
                };
                if let Err(error) = self.settle_newest(&profile.id, &game, false) {
                    warn!(profile = %profile.id, %game, %error, "a save goes on waiting");
                }
            }
        }
        Ok(())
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

    pub(crate) fn waiting_dir_of_profile(&self, profile: &ProfileId) -> PathBuf {
        self.waiting_dir().join(profile.to_string())
    }

    pub(crate) fn waiting_dir_of(&self, profile: &ProfileId, game: &GameId) -> PathBuf {
        self.waiting_dir_of_profile(profile).join(game.to_string())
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
        sent_by: None,
    }
}

fn size_of(found: &Found) -> u64 {
    match found {
        Found::Save(save) => save.contents.size(),
        Found::Nothing(_) | Found::Unsettled => 0,
    }
}
