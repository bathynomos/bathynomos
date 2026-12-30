//! The save of a player for a game as this console has it: which state it is, and how another
//! takes its place
//! ([ADR 0046](../../../../docs/adr/0046-saves-and-profiles-across-consoles.md#which-save-is-newer)).
//!
//! The record of a save is brought up to date each time the save is compared, sent or kept,
//! and never by the engine. To read every file of every save each time would take minutes,
//! so the table `save_states` has what each save held when it was last read, with what the
//! file system said of its files then.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::ops::Not as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

use bathynomos_container::{Medium, SlotError};
use bathynomos_games::{GameId, ProfileId, SystemId};
use bathynomos_peer::SaveOffer;
use bathynomos_recipe::Kind;
use bathynomos_save::{
    Contents, Digest, Entry, LocalRecord, Made, Meaning, Part, RECORD_FILE, ReadError, Record,
    SessionId,
};
use rusqlite::{OptionalExtension, params};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use sha2::{Digest as _, Sha256};
use tracing::{error, info, warn};

use super::kept::{KeptSave, write_json};
use super::open::Access;
use super::players::{read_json, to_json};
use super::sent::sender;
use crate::import::space;
use crate::library::{Error, Library, Result, decoded, lock, sync_dir, unix_seconds};
use crate::saves::{
    EarlierEntry, NewSave, Prepared, REMOVED, Replacement, delete_dir, emptied, entries,
};
use crate::whole::read_whole;

/// What stands for the container of ADR 0013 in the digest of a save, whichever slot has the
/// newest generation.
const CONTAINER: &str = "save";

/// The layers that a program writes in, each with a directory of the kernel's beside it.
const LAYERS: [&str; 4] = ["environment", "game", "home", "program"];

/// A file that was written less than this long before it was read may have changed since
/// without a sign.
const SETTLED: Duration = Duration::from_secs(2);

/// Bytes that stay free when a save is copied: the engines go on writing meanwhile.
const ROOM_LEFT: u64 = 32 * 1000 * 1000;

/// What an earlier save holds, beside it in the history, once it was read.
const CONTENTS_FILE: &str = "contents.json";
const CONTENTS_LIMIT: u64 = 64 * 1024 * 1024;

/// The save of a player for a game.
#[derive(Clone, Debug)]
pub(super) struct CurrentSave {
    pub record: LocalRecord,
    pub contents: Contents,
}

/// What a save directory has.
#[derive(Clone, Debug)]
pub(super) enum Found {
    /// No save, with the record of the one that was deleted if there is one.
    Nothing(Option<LocalRecord>),
    Save(CurrentSave),
    /// Files that only the next start of the game can deal with. The save is left alone.
    Unsettled,
}

impl Found {
    /// The record that tells which state this is, that of a deletion included.
    pub fn record(&self) -> Option<&LocalRecord> {
        match self {
            Self::Save(save) => Some(&save.record),
            Self::Nothing(Some(local)) if local.save.content.is_none() => Some(local),
            Self::Nothing(_) | Self::Unsettled => None,
        }
    }
}

/// What the file system says of a save, without its files being read.
struct Look {
    seen: Digest,
    /// When a file was last written.
    written: SystemTime,
    /// Whether a later change will show.
    is_settled: bool,
}

impl Library {
    /// Where and when a save of `profile` was made, `written` by the clock of this console.
    pub(crate) fn made(
        &self,
        profile: &ProfileId,
        game: &GameId,
        session: SessionId,
        written: SystemTime,
    ) -> Result<Made> {
        let (console, console_name) =
            self.with_own(|own| Ok((own.key().to_string(), own.name().to_owned())))?;
        let played: Option<i64> = self
            .db()
            .query_row(
                "SELECT play_seconds FROM plays WHERE profile = ?1 AND game = ?2",
                [profile.to_string(), game.to_string()],
                |row| decoded(row.get(0)),
            )
            .optional()?
            .flatten();
        let elsewhere = self.plays_elsewhere(profile)?.remove(game);
        let elsewhere = elsewhere.unwrap_or_default();
        let play_time = elsewhere.iter().fold(
            u64::try_from(played.unwrap_or_default()).unwrap_or(0),
            |sum, time| sum.saturating_add(time.seconds),
        );
        Ok(Made {
            session,
            console,
            console_name,
            written: unix_seconds(written).saturating_add(self.home.wall_clock(written)),
            play_time,
        })
    }

    /// The save of `profile` for `game`, its record brought up to date: a content that is not
    /// the one of the record is a new state, of the run `session`, or of one that is not
    /// known. It is unsettled while the game runs. The caller holds `saves_lock`.
    pub(super) fn current_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        session: Option<SessionId>,
    ) -> Result<Found> {
        self.settle_save(profile, game)?;
        let access = lock(&self.home.open).access(profile, game);
        if access == Access::Running {
            return Ok(Found::Unsettled);
        }
        let dir = self.save_dir(profile, game);
        if !dir.is_dir() {
            return Ok(Found::Nothing(None));
        }
        let look = match look(&dir) {
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                return Ok(unreadable(&dir, &error));
            }
            look => look?,
        };
        let previous = match LocalRecord::read(&dir) {
            Ok(previous) => previous,
            Err(ReadError::Damaged(error)) => {
                warn!(path = %dir.display(), %error, "a save has no known ancestor");
                None
            }
            Err(ReadError::Io(error)) => return Err(error.into()),
        };
        if let Some(record) = &previous
            && let Some(contents) = self.last_contents(profile, game, &look.seen)?
            && record.save.content == Some(contents.digest())
        {
            return Ok(Found::Save(CurrentSave {
                record: record.clone(),
                contents,
            }));
        }
        let contents = match read_contents(&dir, &self.local_paths(game)?) {
            Ok(Some(contents)) => contents,
            Ok(None) => return Ok(Found::Unsettled),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::InvalidData | io::ErrorKind::PermissionDenied
                ) =>
            {
                return Ok(unreadable(&dir, &error));
            }
            Err(error) => return Err(error.into()),
        };
        if holds_nothing(&contents) {
            return Ok(Found::Nothing(previous));
        }
        let session = session.map_or_else(SessionId::generate, Ok)?;
        let made = self.made(profile, game, session, look.written)?;
        // A game that goes on waits for the record to be written, and for nothing else.
        let open = lock(&self.home.open);
        if open.access(profile, game) != access {
            return Ok(Found::Unsettled);
        }
        let record = LocalRecord::of_content(
            previous.as_ref(),
            contents.digest(),
            set_aside(&dir)?,
            None,
            made,
        )?;
        if previous.as_ref() != Some(&record) {
            record.write(&dir)?;
        }
        drop(open);
        if look.is_settled {
            self.db().execute(
                "INSERT OR REPLACE INTO save_states (profile, game, seen, contents)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    profile.to_string(),
                    game.to_string(),
                    look.seen.to_string(),
                    to_json(&contents)?
                ],
            )?;
        }
        Ok(Found::Save(CurrentSave { record, contents }))
    }

    /// Brings the record of a save up to date before an app replaces it, so that the history
    /// knows which one it was.
    pub(crate) fn describe_save(&self, profile: &ProfileId, game: &GameId) {
        let _saves = lock(&self.saves_lock);
        if self.is_save_open(profile, game) {
            return;
        }
        let described = self.keeps_sign_ins(game).and_then(|is_kept| {
            is_kept
                .not()
                .then(|| self.current_save(profile, game, None))
                .transpose()
        });
        if let Err(error) = described {
            warn!(%profile, %game, %error, "a save is replaced with an old record");
        }
    }

    /// What a save held when its files were as `seen` says.
    fn last_contents(
        &self,
        profile: &ProfileId,
        game: &GameId,
        seen: &Digest,
    ) -> Result<Option<Contents>> {
        Ok(self
            .db()
            .query_row(
                "SELECT contents FROM save_states WHERE profile = ?1 AND game = ?2 AND seen = ?3",
                [profile.to_string(), game.to_string(), seen.to_string()],
                |row| read_json(row.get(0)),
            )
            .optional()?
            .flatten())
    }

    /// The paths in the save directory of `game` that its recipe says belong to the console.
    fn local_paths(&self, game: &GameId) -> Result<Vec<String>> {
        let recipe = self.game(game)?.and_then(|game| self.recipe(&game));
        let local = recipe.into_iter().flat_map(|recipe| recipe.local);
        Ok(local
            .map(|local| format!("{}/{}", local.layer.as_str(), local.path))
            .collect())
    }

    /// The last title that this console knows of a game.
    pub(super) fn title_of(&self, game: &GameId) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT title FROM games WHERE id = ?1",
                [game.to_string()],
                |row| decoded(row.get(0)),
            )
            .optional()?
            .flatten())
    }

    pub(super) fn offer_of_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &CurrentSave,
    ) -> Result<SaveOffer> {
        Ok(SaveOffer {
            player: *profile,
            game: *game,
            title: self.title_of(game)?.unwrap_or_default(),
            record: save.record.save.clone(),
            contents: save.contents.clone(),
        })
    }

    /// Whether the console has `size` bytes that nothing else is promised.
    pub(super) fn has_free(&self, size: u64) -> Result<bool> {
        let free = self.free_at(&self.console())?;
        Ok(u64::try_from(free).is_ok_and(|free| free >= size))
    }

    /// Fails unless `size` more bytes leave some room on the console.
    pub(super) fn check_room(&self, size: u64) -> Result<()> {
        if space(self.saves_dir())?.free < size.saturating_add(ROOM_LEFT) {
            return Err(Error::NoRoom);
        }
        Ok(())
    }

    /// Copies the save of `profile` for `game`, which is about to be played, to the history.
    /// The caller holds `saves_lock`.
    pub(super) fn keep_current(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &CurrentSave,
    ) -> Result<()> {
        if self.is_kept_last(profile, game, save)? {
            return Ok(());
        }
        let copy = self.copy_current(profile, game, save)?;
        self.enter_current(profile, game, save, copy)
    }

    /// Whether the last save of the history is this one.
    pub(super) fn is_kept_last(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &CurrentSave,
    ) -> Result<bool> {
        let earlier = self.earlier_entries(profile, game)?;
        let last = earlier.last().and_then(|last| last.record.as_ref());
        Ok(last.is_some_and(|last| last.content == save.record.save.content))
    }

    /// Copies the save for the history, which [`Self::enter_current`] then puts there.
    pub(super) fn copy_current(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &CurrentSave,
    ) -> Result<Prepared> {
        self.check_room(save.contents.size())?;
        self.copy_save(profile, game)?.ok_or(Error::NoRoom)
    }

    /// Puts the copy of a save that did not change since in the history. The caller holds
    /// `saves_lock`.
    pub(super) fn enter_current(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &CurrentSave,
        copy: Prepared,
    ) -> Result<()> {
        self.enter_copy(profile, *game, &copy)?;
        self.describe_earlier(profile, game, &save.contents);
        Ok(())
    }

    /// Writes beside the save that entered the history last what it holds, if this is it, so
    /// that nothing has to read it again. Without it, the save is read when it is asked for.
    fn describe_earlier(&self, profile: &ProfileId, game: &GameId, contents: &Contents) {
        let described = self.earlier_entries(profile, game).and_then(|earlier| {
            let last = earlier.last().filter(|last| {
                let record = last.record.as_ref();
                record.is_some_and(|record| record.content == Some(contents.digest()))
            });
            match last {
                Some(last) => Ok(write_json(&last.directory, CONTENTS_FILE, contents)?),
                None => Ok(()),
            }
        });
        if let Err(error) = described {
            warn!(%profile, %game, %error, "an earlier save is to be read again");
        }
    }

    /// What the save of `profile` for `game` held when it was last read, that of its record.
    fn known_contents(&self, profile: &ProfileId, game: &GameId) -> Option<Contents> {
        self.db()
            .query_row(
                "SELECT contents FROM save_states WHERE profile = ?1 AND game = ?2",
                [profile.to_string(), game.to_string()],
                |row| read_json(row.get(0)),
            )
            .optional()
            .unwrap_or_else(|error| {
                warn!(%profile, %game, %error, "what a save held is not known");
                None
            })
            .flatten()
    }

    /// Moves a save that waits to the history. `is_held` for one that the player did not choose.
    pub(super) fn keep_waiting(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &KeptSave,
        is_held: bool,
    ) -> Result<()> {
        self.check_room(save.offer.contents.size())?;
        let record = &save.offer.record;
        let mut prepare = |copy: &Path| {
            save.lay_out(copy)?;
            LocalRecord {
                arrived_from: Some(sender(&save.directory)),
                ..LocalRecord::new(record.clone(), BTreeSet::new())
            }
            .write(copy)
        };
        let new = NewSave {
            game: *game,
            seen: None,
            is_whole: true,
            prepare: &mut prepare,
        };
        self.keep_beside_current(profile, new, is_held)?;
        self.describe_earlier(profile, game, &save.offer.contents);
        Ok(delete_dir(&save.directory)?)
    }

    fn keep_beside_current(
        &self,
        profile: &ProfileId,
        save: NewSave<'_>,
        is_held: bool,
    ) -> Result<()> {
        if self.make_save_dir(profile, &save.game, None)?.is_none()
            || !self.keep_save(profile, save, is_held)?
        {
            return Err(Error::NoRoom);
        }
        Ok(())
    }

    /// Puts what `lay_out` makes in an empty directory, a save of `size` bytes with the record
    /// `local`, in the place of the save of `profile` for `game`, in one step. The one that it
    /// replaces goes to the history, held or not. What the console keeps for itself beside a
    /// save stays: the files that the engine set aside, what a recipe calls local, and the
    /// records of the library. The caller holds `saves_lock`, and the game does not run.
    pub(super) fn put_save(
        &self,
        profile: &ProfileId,
        game: &GameId,
        (local, size): (&LocalRecord, u64),
        is_held: bool,
        lay_out: &dyn Fn(&Path) -> io::Result<()>,
    ) -> Result<()> {
        self.check_room(size)?;
        let Some(dir) = self.make_save_dir(profile, game, None)? else {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        };
        let mut prepare = self.new_save(&dir, game, local, lay_out)?;
        let replaced = self.known_contents(profile, game);
        let new = NewSave {
            game: *game,
            seen: crate::saves::read(&dir)?,
            is_whole: true,
            prepare: &mut prepare,
        };
        match self.replace_save(profile, new, is_held)? {
            Replacement::Done => {}
            Replacement::NoRoom => return Err(Error::NoRoom),
            Replacement::Changed(_) | Replacement::NoProfile => {
                return Err(io::Error::other("a save changed while another took its place").into());
            }
        }
        self.settle_save(profile, game)?;
        if let Some(replaced) = replaced {
            self.describe_earlier(profile, game, &replaced);
        }
        info!(%profile, %game, "a save took the place of another");
        Ok(())
    }

    /// Leaves the record of a deletion in the place of the save of `profile` for `game`, which
    /// is then gone. The caller holds `saves_lock`, and the game does not run.
    pub(super) fn put_deletion(
        &self,
        profile: &ProfileId,
        game: &GameId,
        record: &Record,
    ) -> Result<()> {
        let Some(dir) = self.make_save_dir(profile, game, None)? else {
            return Err(io::Error::from(io::ErrorKind::NotFound).into());
        };
        // Emptied when the library opens, whichever of the two a power cut leaves there.
        let removed = self.saves_dir().join(REMOVED);
        let new = removed.join(format!("{profile}-{game}-deleted"));
        emptied(&new)?;
        let deleted = LocalRecord::new(record.clone(), BTreeSet::new());
        self.new_save(&dir, game, &deleted, &|_| Ok(()))?(&new)?;
        rustix::fs::syncfs(fs::File::open(&new)?).map_err(io::Error::from)?;
        renameat_with(CWD, &new, CWD, &dir, RenameFlags::EXCHANGE).map_err(io::Error::from)?;
        for parent in [dir.parent(), Some(&removed)] {
            parent.map_or(Ok(()), sync_dir)?;
        }
        if let Err(error) = delete_dir(&new) {
            error!(path = %new.display(), %error, "a save that was deleted stays for now");
        }
        Ok(())
    }

    /// Makes the empty directory that it is given the one of the new save, as `put_save` says.
    fn new_save<'a>(
        &self,
        dir: &'a Path,
        game: &GameId,
        local: &'a LocalRecord,
        lay_out: &'a dyn Fn(&Path) -> io::Result<()>,
    ) -> Result<impl FnMut(&Path) -> io::Result<()> + use<'a>> {
        let set_aside = set_aside(dir)?;
        let mut own = self.local_paths(game)?;
        own.extend(set_aside.iter().cloned());
        for entry in entries(dir)? {
            if let Ok(name) = entry.file_name().into_string()
                && is_of_the_library(&name)
                && !name.starts_with(RECORD_FILE)
            {
                own.push(name);
            }
        }
        Ok(move |new: &Path| {
            lay_out(new)?;
            for path in &own {
                carry_over(dir, new, path)?;
            }
            LocalRecord {
                set_aside: set_aside.clone(),
                ..local.clone()
            }
            .write(new)
        })
    }

    /// What an earlier save is; `None` for one that is damaged. Its files are read once.
    pub(super) fn earlier_save(
        &self,
        game: &GameId,
        entry: &EarlierEntry,
    ) -> Result<Option<CurrentSave>> {
        let known = read_whole(&entry.directory.join(CONTENTS_FILE), CONTENTS_LIMIT);
        let known = known.and_then(|text| Ok(serde_json::from_slice::<Contents>(&text)?));
        let contents = match known {
            Ok(contents) => contents,
            Err(_) => {
                let save = entry.save();
                let state = crate::saves::read(&save)?.map(|state| state.digest);
                if state != entry.replaced.digest {
                    warn!(path = %save.display(), "an earlier save is damaged");
                    return Ok(None);
                }
                let Some(contents) = read_contents(&save, &self.local_paths(game)?)? else {
                    return Ok(None);
                };
                write_json(&entry.directory, CONTENTS_FILE, &contents)?;
                contents
            }
        };
        let digest = contents.digest();
        let record = match &entry.record {
            Some(record) if record.content == Some(digest) => record.clone(),
            _ => return Ok(None),
        };
        Ok(Some(CurrentSave {
            record: LocalRecord::new(record, BTreeSet::new()),
            contents,
        }))
    }

    /// Whether what `game` saves is the data of an app, which holds its sign-ins: it is none of the
    /// saves that consoles share or go back to.
    pub(super) fn keeps_sign_ins(&self, game: &GameId) -> Result<bool> {
        let program = self.program_record(game)?;
        Ok(program.is_some_and(|program| program.kind == Kind::App))
    }

    /// Whether the engine of a game cannot tell if it was writing when it is cut.
    pub(super) fn may_be_cut(&self, game: &GameId) -> Result<bool> {
        let system = self.game(game)?.map(|game| game.system);
        Ok(matches!(system, Some(SystemId::Pc | SystemId::Native)))
    }
}

/// A save that the game wrote in a way that nothing else can read.
fn unreadable(dir: &Path, error: &io::Error) -> Found {
    warn!(path = %dir.display(), %error, "a save stays on this console");
    Found::Unsettled
}

/// Reads what the save in `dir` holds, but for the paths `local`; `None` when a slot of its
/// container cannot be read, or is of another version.
fn read_contents(dir: &Path, local: &[String]) -> io::Result<Option<Contents>> {
    let newest = match bathynomos_container::newest(dir) {
        Ok(newest) => newest,
        Err(
            error @ (SlotError::Unreadable(..)
            | SlotError::Damaged(..)
            | SlotError::OtherVersion(_)),
        ) => {
            warn!(path = %dir.display(), %error, "a save waits for the next start of its game");
            return Ok(None);
        }
    };
    let contents = Contents::read(dir, |path| {
        if is_of_this_console(path) || local.iter().any(|local| local == path) {
            return Ok(Part::None);
        }
        if !bathynomos_container::SLOTS.contains(&path) {
            return Ok(Part::Whole);
        }
        Ok(match &newest {
            Some((slot, media)) if *slot == path => Part::Meaning(meaning(media)),
            // The generation before, or a directory in the place of a slot.
            _ => Part::None,
        })
    })?;
    Ok(Some(contents))
}

/// What the media of a container say, without those that change by themselves.
pub(super) fn meaning(media: &bathynomos_container::Snapshot) -> Meaning {
    let mut digest = Sha256::new_with_prefix(b"bathynomos container 1\n");
    let media = Medium::ALL
        .into_iter()
        .filter(|medium| !medium.changes_by_itself())
        .filter_map(|medium| Some((medium, media.get(medium)?)));
    for (medium, bytes) in media {
        digest.update([match medium {
            Medium::SaveRam => 0,
            Medium::Rtc => 1,
            Medium::Disc => 2,
        }]);
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Meaning {
        name: CONTAINER.to_owned(),
        digest: Digest::from_bytes(digest.finalize().into()),
    }
}

/// Whether a path of a save directory is the library's or the kernel's.
pub(super) fn is_of_this_console(path: &str) -> bool {
    is_of_the_library(path)
        || path
            .strip_suffix(".work")
            .is_some_and(|layer| LAYERS.contains(&layer))
}

/// Whether a path of a save directory is, or is in, a record of the library's.
fn is_of_the_library(path: &str) -> bool {
    path.starts_with('.')
}

/// Whether a save directory has nothing that a game saved: an engine makes directories
/// before the game writes a file.
fn holds_nothing(contents: &Contents) -> bool {
    contents
        .entries()
        .all(|(_, entry)| matches!(entry, Entry::Directory { .. }))
}

/// The damaged files that the engine set aside in the save directory `dir`.
fn set_aside(dir: &Path) -> io::Result<BTreeSet<String>> {
    let names = entries(dir)?.into_iter().filter_map(|entry| {
        let name = entry.file_name().into_string().ok()?;
        let is_set_aside = bathynomos_container::SLOTS.iter().any(|slot| {
            name.strip_prefix(slot)
                .is_some_and(|rest| rest.starts_with(".damaged-"))
        });
        is_set_aside.then_some(name)
    });
    Ok(names.collect())
}

/// Copies what is at `path` of the save directory `from` to the same place in `to`, unless a
/// directory on the way to it is missing there or is a link.
fn carry_over(from: &Path, to: &Path, path: &str) -> io::Result<()> {
    let source = match path.rsplit_once('/') {
        Some((parent, name)) => crate::tree::find(from, parent).map(|dir| dir.join(name)),
        None => Some(from.join(path)),
    };
    let Some(source) = source.filter(|source| fs::symlink_metadata(source).is_ok()) else {
        return Ok(());
    };
    let mut target = to.to_owned();
    let mut names = path.split('/').peekable();
    while let Some(name) = names.next() {
        target.push(name);
        let there = fs::symlink_metadata(&target)
            .ok()
            .map(|there| there.is_dir());
        match (names.peek().is_some(), there) {
            (true, None) => fs::create_dir(&target)?,
            (true, Some(true)) => {}
            (true, Some(false)) => return Ok(()),
            (false, None) => {}
            (false, Some(true)) => delete_dir(&target)?,
            (false, Some(false)) => fs::remove_file(&target)?,
        }
    }
    copy_tree(&source, &target)
}

/// Copies a file, a link or a directory with all that is in it. What is neither is left.
fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(from)?.file_type();
    if kind.is_dir() {
        fs::create_dir(to)?;
        for entry in entries(from)? {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if kind.is_file() {
        fs::copy(from, to)?;
    } else if kind.is_symlink() {
        std::os::unix::fs::symlink(fs::read_link(from)?, to)?;
    }
    Ok(())
}

/// Looks at the save directory `dir`, without reading a file.
fn look(dir: &Path) -> io::Result<Look> {
    let mut found = Vec::new();
    let mut pending = vec![String::new()];
    let mut written = SystemTime::UNIX_EPOCH;
    let mut changed = i64::MIN;
    while let Some(parent) = pending.pop() {
        for entry in entries(&dir.join(&parent))? {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = match parent.as_str() {
                "" => name.into_owned(),
                parent => format!("{parent}/{name}"),
            };
            if is_of_this_console(&path) {
                continue;
            }
            let metadata = match entry.metadata() {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            changed = changed.max(metadata.ctime());
            if metadata.is_dir() {
                pending.push(path.clone());
            } else {
                written = written.max(metadata.modified()?);
            }
            let said = [
                i64::from(metadata.mode()),
                metadata.len().cast_signed(),
                metadata.ino().cast_signed(),
                metadata.mtime(),
                metadata.mtime_nsec(),
                metadata.ctime(),
                metadata.ctime_nsec(),
            ];
            found.push((path, said));
        }
    }
    found.sort_unstable();
    let mut digest = Sha256::new();
    for (path, said) in found {
        digest.update((path.len() as u64).to_le_bytes());
        digest.update(path);
        said.iter().for_each(|one| digest.update(one.to_le_bytes()));
    }
    let now = unix_seconds(SystemTime::now());
    Ok(Look {
        seen: Digest::from_bytes(digest.finalize().into()),
        written,
        is_settled: now.saturating_sub(changed).unsigned_abs() > SETTLED.as_secs(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = std::result::Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn what_belongs_to_the_console_is_no_content_and_is_carried_over() -> TestResult {
        let (old, new) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let write = |dir: &Path, path: &str, text: &str| -> io::Result<()> {
            let path = dir.join(path);
            fs::create_dir_all(path.parent().unwrap_or(dir))?;
            fs::write(path, text)
        };
        let video = "home/.config/quest/video.cfg";
        write(old.path(), video, "1080p")?;
        write(old.path(), "home/quest.sav", "old")?;
        write(old.path(), "home.work/work", "kernel")?;
        write(old.path(), ".store.json", "{}")?;
        let local = [video.to_owned()];
        let contents = read_contents(old.path(), &local)?.ok_or("unsettled")?;
        let paths: Vec<_> = contents.entries().map(|(path, _)| path).collect();
        let expected = [
            "home",
            "home/.config",
            "home/.config/quest",
            "home/quest.sav",
        ];
        assert_eq!(paths, expected);

        write(new.path(), "home/quest.sav", "new")?;
        carry_over(old.path(), new.path(), video)?;
        carry_over(old.path(), new.path(), "home/missing")?;
        assert_eq!(fs::read(new.path().join(video))?, b"1080p");
        assert_eq!(fs::read(new.path().join("home/quest.sav"))?, b"new");
        Ok(())
    }

    #[test]
    fn nothing_is_carried_over_through_a_link() -> TestResult {
        let (old, new) = (tempfile::tempdir()?, tempfile::tempdir()?);
        let out = tempfile::tempdir()?;
        fs::create_dir(old.path().join("home"))?;
        fs::write(old.path().join("home/video.cfg"), "1080p")?;
        std::os::unix::fs::symlink(out.path(), new.path().join("home"))?;
        carry_over(old.path(), new.path(), "home/video.cfg")?;
        assert_eq!(entries(out.path())?.len(), 0);
        Ok(())
    }
}
