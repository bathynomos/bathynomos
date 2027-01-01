//! The saves of one player and game, and what each new one changes to the others. Nothing
//! here reads or writes: the store loads a [`History`], and writes back what changed.

use std::io;

use bathynomos_save::{Earlier, Record, Relation, Spread};

/// The earlier saves kept of each game.
const SPREAD: Spread = Spread {
    sessions: 3,
    days: 7,
    weeks: 4,
};

/// Sessions of the game that follow, during which a save stays that was replaced otherwise
/// than by playing on from it on the same console.
const HELD_SESSIONS: u32 = 5;

/// [`Save::held`] of a save that has just been replaced.
const NEWLY_HELD: u32 = HELD_SESSIONS + 1;

pub(super) struct Save {
    /// In the order in which the service got them.
    pub id: i64,
    pub record: Record,
    pub is_current: bool,
    /// The sessions during which it is held, this one included: 0 once that is over, `None` if
    /// it never was.
    pub held: Option<u32>,
    /// Whether one of its files was found damaged.
    pub is_damaged: bool,
    pub is_changed: bool,
    /// The bytes of the record, when it is not the one stored.
    pub new_record: Option<Vec<u8>>,
}

#[derive(Default)]
pub(super) struct History {
    /// By id.
    pub saves: Vec<Save>,
    /// The ids of those that leave.
    pub gone: Vec<i64>,
}

/// What a save offered is to those here.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Verdict {
    /// Its revision is that of a save with another content.
    Reused,
    /// Its content is that of the current save at this index.
    Same(usize),
    Older,
    /// It comes from every current save or from some, or it is apart from all, but for the
    /// damaged ones, which may never be whole again.
    New,
}

impl Save {
    pub fn is_held(&self) -> bool {
        self.held.is_some_and(|sessions| sessions > 0)
    }
}

impl History {
    pub fn judge(&self, offered: &Record) -> Verdict {
        let is_reused = self.saves.iter().any(|save| {
            save.record.revision.id == offered.revision.id && save.record.content != offered.content
        });
        if is_reused {
            return Verdict::Reused;
        }
        let relation = |save: &Save| offered.relation(&save.record);
        let current = || self.saves.iter().enumerate().filter(|(_, s)| s.is_current);
        if let Some((index, _)) = current().find(|(_, save)| relation(save) == Relation::Same) {
            Verdict::Same(index)
        } else if current().any(|(_, save)| !save.is_damaged && relation(save) == Relation::Older) {
            Verdict::Older
        } else {
            Verdict::New
        }
    }

    /// The files of the save at `index` came again.
    pub fn repair(&mut self, index: usize) {
        self.saves[index].is_damaged = false;
    }

    /// Settles the saves again after files of some were found damaged, or whole again.
    pub fn resettle(&mut self) -> io::Result<()> {
        self.settle()?;
        self.thin();
        Ok(())
    }

    /// Joins the record offered, `bytes` as it came, to that of the current save at `index`,
    /// which has the same content. A choice comes so when the one chosen is here.
    pub fn join(&mut self, index: usize, offered: &Record, bytes: &[u8]) -> io::Result<()> {
        let save = &mut self.saves[index];
        let joined = save.record.joined(offered);
        if joined != save.record {
            save.new_record = Some(if joined == *offered {
                bytes.to_vec()
            } else {
                joined.to_bytes()?
            });
            save.record = joined;
            save.is_changed = true;
        }
        self.settle()?;
        self.hold_named(offered);
        self.thin();
        Ok(())
    }

    /// Makes room for the new save `offered`, which is among the current ones already.
    /// `is_new_session` tells whether no save of its session came before.
    pub fn add(&mut self, offered: &Record, is_new_session: bool) -> io::Result<()> {
        if is_new_session {
            for save in self.saves.iter_mut().filter(|save| save.is_held()) {
                save.held = save.held.map(|left| left - 1);
                save.is_changed = true;
            }
        }
        self.settle()?;
        self.hold_named(offered);
        self.thin();
        Ok(())
    }

    /// Settles the saves of two players who turned out to be one.
    pub fn unite(&mut self) -> io::Result<()> {
        self.settle()?;
        self.drop_twins();
        self.thin();
        Ok(())
    }

    /// Leaves as current only saves apart from one another, and beside a damaged one the newest
    /// whole save that it comes from: it may be all that is left.
    fn settle(&mut self) -> io::Result<()> {
        self.join_same()?;
        self.retire_older();
        self.bring_back();
        self.join_same()?;
        self.retire_older();
        Ok(())
    }

    fn join_same(&mut self) -> io::Result<()> {
        while let Some((one, other)) = self.current_pair(Relation::Same) {
            let is_other = self.saves[one].is_damaged && !self.saves[other].is_damaged;
            let (kept, left) = if is_other { (other, one) } else { (one, other) };
            let joined = self.saves[kept].record.joined(&self.saves[left].record);
            let save = &mut self.saves[kept];
            if joined != save.record {
                save.new_record = Some(joined.to_bytes()?);
                save.record = joined;
                save.is_changed = true;
            }
            self.remove(left);
        }
        Ok(())
    }

    fn retire_older(&mut self) {
        while let Some((older, newer)) = self.current_pair(Relation::Older) {
            self.retire(older, newer);
        }
    }

    /// Makes current again, for each damaged current save, the newest whole one before it.
    fn bring_back(&mut self) {
        for damaged in 0..self.saves.len() {
            if !self.saves[damaged].is_current || !self.saves[damaged].is_damaged {
                continue;
            }
            let is_older = |save: &Save, than: &Save| {
                !save.is_damaged && save.record.relation(&than.record) == Relation::Older
            };
            // One that another whole save replaced is not needed.
            let is_replaced = |save: &Save| {
                let mut whole = self
                    .saves
                    .iter()
                    .filter(|it| it.is_current && !it.is_damaged);
                whole.any(|by| is_older(save, by))
            };
            let before: Vec<usize> = (0..self.saves.len())
                .filter(|index| {
                    let save = &self.saves[*index];
                    is_older(save, &self.saves[damaged]) && !is_replaced(save)
                })
                .collect();
            let is_newest = |index: &&usize| {
                let record = &self.saves[**index].record;
                let is_after =
                    |other: &usize| record.relation(&self.saves[*other].record) == Relation::Older;
                !before.iter().any(is_after)
            };
            if let Some(index) = before.iter().rev().find(is_newest).copied()
                && !self.saves[index].is_current
            {
                let save = &mut self.saves[index];
                save.is_current = true;
                save.is_changed = true;
            }
        }
    }

    /// Two current saves of which the first is `relation` to the second. A whole save is not
    /// older than a damaged one, which cannot take its place.
    fn current_pair(&self, relation: Relation) -> Option<(usize, usize)> {
        let current = |index: &usize| self.saves[*index].is_current;
        (0..self.saves.len()).filter(current).find_map(|one| {
            (0..self.saves.len())
                .filter(current)
                .find(|other| {
                    let (one, other) = (&self.saves[one], &self.saves[*other]);
                    let is_settled =
                        relation == Relation::Older && other.is_damaged && !one.is_damaged;
                    one.id != other.id
                        && !is_settled
                        && one.record.relation(&other.record) == relation
                })
                .map(|other| (one, other))
        })
    }

    /// Makes an earlier save of the current one at `older`. A deletion leaves nothing to go
    /// back to, and what replaced it has it among its ancestors.
    fn retire(&mut self, older: usize, newer: usize) {
        if self.saves[older].record.content.is_none() {
            self.remove(older);
            return;
        }
        let new = &self.saves[newer].record;
        let old = &self.saves[older].record;
        let is_held = new.made.console != old.made.console || puts_aside(new, old);
        let save = &mut self.saves[older];
        save.is_current = false;
        save.held = is_held.then_some(NEWLY_HELD);
        save.is_changed = true;
    }

    /// Holds the earlier saves that the player put aside for `offered`, those included that
    /// another save had already replaced here.
    fn hold_named(&mut self, offered: &Record) {
        let named = self.saves.iter_mut().filter(|save| {
            !save.is_current && save.held.is_none() && puts_aside(offered, &save.record)
        });
        for save in named {
            save.held = Some(NEWLY_HELD);
            save.is_changed = true;
        }
    }

    /// Leaves one of each earlier save that both players had.
    fn drop_twins(&mut self) {
        let mut index = 0;
        while index < self.saves.len() {
            let save = &self.saves[index];
            let twin = (index + 1..self.saves.len()).find(|later| {
                let later = &self.saves[*later];
                !save.is_current
                    && !later.is_current
                    && later.record.revision.id == save.record.revision.id
                    && later.record.content == save.record.content
            });
            let Some(twin) = twin else {
                index += 1;
                continue;
            };
            let held = save.held.max(self.saves[twin].held);
            let (kept, left) = if self.saves[twin].is_damaged {
                (index, twin)
            } else {
                (twin, index)
            };
            self.saves[kept].held = held;
            self.saves[kept].is_changed = true;
            self.remove(left);
        }
    }

    /// Drops the earlier saves that the spread does not keep.
    fn thin(&mut self) {
        let current: Vec<&Record> = self
            .saves
            .iter()
            .filter(|save| save.is_current)
            .map(|save| &save.record)
            .collect();
        let (indexes, earlier): (Vec<usize>, Vec<Earlier<'_>>) = self
            .saves
            .iter()
            .enumerate()
            .filter(|(_, save)| !save.is_current)
            .map(|(index, save)| {
                let earlier = Earlier {
                    record: &save.record,
                    is_held: save.is_held(),
                };
                (index, earlier)
            })
            .unzip();
        let kept = SPREAD.keeps(&earlier, &current);
        for (index, is_kept) in indexes.into_iter().zip(kept).rev() {
            if !is_kept {
                self.remove(index);
            }
        }
    }

    fn remove(&mut self, index: usize) {
        self.gone.push(self.saves.remove(index).id);
    }
}

/// Whether the player put `old` aside for `new`.
fn puts_aside(new: &Record, old: &Record) -> bool {
    new.replaced.contains(&old.revision.id)
}
