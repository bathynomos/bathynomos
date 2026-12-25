//! Putting several saves of a profile in place together
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md#together)).
//!
//! ```text
//! <data>/saves/.arriving/exchange-<id>.new/    an exchange being prepared, worth nothing yet
//! <data>/saves/.arriving/exchange-<id>/        one that is decided, until it is over
//!     <profile id>-<game id>/                  the part of a game: an entry of its history
//!         folders/save/                        the new save directory, then the replaced one
//!             .exchange                        in the new one, the exchange it comes from
//!         replaced.json                        unless the replaced one is not to be kept
//! ```
//!
//! Taking the final name decides an exchange. From then on, each part swaps its directory
//! with that of the game in one step, then goes to the history in another. Where a part is
//! shows from the disk alone: it is still to swap as long as the directory in it is the new
//! one, and it is over once it is gone. So [`Library::complete_exchanges`] goes on from any
//! step, whatever other exchanges are under way.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use hearth_games::{GameId, ProfileId};
use hearth_save::container::{self, Medium, Snapshot};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde::{Deserialize, Serialize};
use tracing::{error, info};
use uuid::Uuid;

use crate::earlier_saves::{self, Cause, FOLDERS, REPLACED, WHOLE_SAVE};
use crate::import::{is_storage_full, space};
use crate::library::{Library, sync_dir};
use crate::saves::{delete_dir, entries, measure};
use crate::stores::ARRIVING;
use crate::whole::{digest, hexadecimal, read_whole, write_new};

/// Which exchange a save directory comes from, in it.
pub(crate) const MARK: &str = ".exchange";

const EXCHANGE: &str = "exchange-";
const PREPARED: &str = ".new";

const MARK_LIMIT: u64 = 4096;

/// Room for the directories and the records of an exchange, beside its saves.
const MARGIN: u64 = 1024 * 1024;

/// The new save of a game.
pub(crate) struct Change {
    pub game: GameId,
    /// The save directory that the new one is a copy of.
    pub from: PathBuf,
    /// What both slots of the new one hold.
    pub content: Snapshot,
    /// Whether the save that is replaced goes to the history.
    pub is_kept: bool,
}

/// Why no save changed.
#[derive(Debug)]
pub(crate) enum NotExchanged {
    NoSpace,
    Failed(io::Error),
}

impl From<io::Error> for NotExchanged {
    fn from(error: io::Error) -> Self {
        if is_storage_full(&error) {
            Self::NoSpace
        } else {
            Self::Failed(error)
        }
    }
}

/// What a new save directory says of itself, until revisions do.
#[derive(Serialize, Deserialize)]
struct Mark {
    exchange: String,
    /// That of [`Cause`].
    session: String,
    /// SHA-256 of the save memory that the exchange wrote.
    save_ram: String,
}

impl Mark {
    /// That of a save directory; `None` without one that can be understood, as in a save that
    /// comes from no exchange.
    fn read(save_dir: &Path) -> io::Result<Option<Self>> {
        match read_whole(&save_dir.join(MARK), MARK_LIMIT) {
            Ok(mark) => Ok(serde_json::from_slice(&mark).ok()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::InvalidInput
                        | io::ErrorKind::FileTooLarge
                ) =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

/// Whether `save_dir` is one that the exchange `id` puts in place, and not one it replaced.
fn comes_from(save_dir: &Path, id: &str) -> io::Result<bool> {
    Ok(Mark::read(save_dir)?.is_some_and(|mark| mark.exchange == id))
}

/// Whether the save in `save_dir`, whose content is `content`, is as the last exchange of
/// `session` left it.
pub(crate) fn is_as_left_by(
    save_dir: &Path,
    session: &str,
    content: &Snapshot,
) -> io::Result<bool> {
    Ok(Mark::read(save_dir)?
        .is_some_and(|mark| mark.session == session && mark.save_ram == digest_of(content)))
}

fn digest_of(content: &Snapshot) -> String {
    hexadecimal(&digest(content.get(Medium::SaveRam).unwrap_or_default()))
}

/// The part of a game in an exchange.
struct Part {
    dir: PathBuf,
    profile: ProfileId,
    game: GameId,
}

impl Part {
    fn new(exchange: &Path, profile: ProfileId, game: GameId) -> Self {
        Self {
            dir: exchange.join(format!("{profile}-{game}")),
            profile,
            game,
        }
    }

    /// The parts of an exchange, but for those that are over.
    fn all(exchange: &Path) -> io::Result<Vec<Self>> {
        entries(exchange)?
            .iter()
            .map(|entry| {
                let name = entry.file_name();
                let ids = name.to_str().and_then(|name| {
                    let (profile, game) = name.split_once('-')?;
                    Some((profile.parse().ok()?, game.parse().ok()?))
                });
                let (profile, game) = ids.ok_or_else(|| {
                    io::Error::other(format!("{name:?} is no part of an exchange"))
                })?;
                Ok(Self::new(exchange, profile, game))
            })
            .collect()
    }

    /// The new save directory before the swap, the replaced one after it.
    fn save(&self) -> PathBuf {
        self.dir.join(FOLDERS).join(WHOLE_SAVE)
    }

    /// Swaps the save directory of the game with the one of this part, unless that was done.
    fn swap(&self, save_dir: &Path, id: &str) -> io::Result<()> {
        let save = self.save();
        if comes_from(&save, id)? {
            renameat_with(CWD, &save, CWD, save_dir, RenameFlags::EXCHANGE)?;
        }
        for dir in [save.parent(), save_dir.parent()].into_iter().flatten() {
            sync_dir(dir)?;
        }
        Ok(())
    }

    /// Whether what it replaces goes to the history.
    fn is_kept(&self) -> io::Result<bool> {
        self.dir.join(REPLACED).try_exists()
    }
}

/// An exchange that is prepared or decided.
struct Exchange {
    dir: PathBuf,
    id: String,
}

impl Library {
    /// Gives the games of `changes` their new saves, all of them or none, which `cause`
    /// explains. None of the games is open, and the caller holds `saves_lock`.
    ///
    /// Once it is decided, a failure is logged, and the exchange completed before one of the
    /// saves is read again.
    pub(crate) fn exchange_saves(
        &self,
        profile: &ProfileId,
        cause: &Cause,
        changes: &[Change],
    ) -> Result<(), NotExchanged> {
        if changes.is_empty() {
            return Ok(());
        }
        for change in changes {
            if self.exchange_part(profile, &change.game)?.is_some() {
                let error = io::Error::other("another exchange of the save is not over");
                return Err(NotExchanged::Failed(error));
            }
        }
        let prepared = self.prepare_exchange(profile, cause, changes)?;
        let decided = prepared.decide()?;
        info!(%profile, exchange = decided.id, games = changes.len(), "saves are exchanged");
        if let Err(error) = self.complete_exchange(&decided) {
            error!(exchange = decided.id, %error, "saves wait to be put in their place");
        }
        Ok(())
    }

    /// Completes the exchanges that are decided, and deletes those that are not. One that
    /// fails is logged. The caller holds `saves_lock`.
    pub(crate) fn complete_exchanges(&self) {
        let completed = self.exchanges().map(|exchanges| {
            for exchange in exchanges {
                let completed = if exchange.is_decided() {
                    self.complete_exchange(&exchange)
                } else {
                    delete_dir(&exchange.dir)
                };
                if let Err(error) = completed {
                    error!(exchange = exchange.id, %error, "saves wait to be put in their place");
                }
            }
        });
        if let Err(error) = completed {
            error!(%error, "cannot list the exchanges of saves");
        }
    }

    /// Whether the save of a game waits for the end of an exchange, so that its directory has
    /// the one from before. The caller holds `saves_lock`.
    pub(crate) fn awaits_exchange(&self, profile: &ProfileId, game: &GameId) -> io::Result<bool> {
        match self.exchange_part(profile, game)? {
            Some((part, id)) => comes_from(&part.save(), &id),
            None => Ok(false),
        }
    }

    /// The part of a game in an exchange that is not over, with the id of the exchange.
    fn exchange_part(
        &self,
        profile: &ProfileId,
        game: &GameId,
    ) -> io::Result<Option<(Part, String)>> {
        for exchange in self.exchanges()? {
            let part = Part::new(&exchange.dir, *profile, *game);
            if exchange.is_decided() && part.dir.try_exists()? {
                return Ok(Some((part, exchange.id)));
            }
        }
        Ok(None)
    }

    fn exchanges(&self) -> io::Result<Vec<Exchange>> {
        let arriving = entries(&self.saves_dir().join(ARRIVING))?;
        Ok(arriving
            .iter()
            .filter_map(|entry| {
                let name = entry.file_name();
                let id = name.to_str()?.strip_prefix(EXCHANGE)?;
                Some(Exchange {
                    dir: entry.path(),
                    id: id.to_owned(),
                })
            })
            .collect())
    }

    /// Prepares whole new saves, or leaves nothing.
    fn prepare_exchange(
        &self,
        profile: &ProfileId,
        cause: &Cause,
        changes: &[Change],
    ) -> Result<Exchange, NotExchanged> {
        let mut size = MARGIN;
        for change in changes {
            let (files, _) = measure(&change.from)?.unwrap_or((0, std::time::UNIX_EPOCH));
            // The copy may have a slot more.
            size = size.saturating_add(files.saturating_mul(2));
        }
        if space(self.saves_dir())?.free < size {
            return Err(NotExchanged::NoSpace);
        }
        let arriving = self.saves_dir().join(ARRIVING);
        fs::create_dir_all(&arriving)?;
        sync_dir(self.saves_dir())?;
        let id = Uuid::new_v4().simple().to_string();
        let dir = arriving.join(format!("{EXCHANGE}{id}{PREPARED}"));
        let exchange = Exchange { dir, id };
        let games: Vec<GameId> = changes.iter().map(|change| change.game).collect();
        let prepared = changes
            .iter()
            .try_for_each(|change| {
                let part = Part::new(&exchange.dir, *profile, change.game);
                self.prepare_part(&part, &exchange.id, cause, change, &games)
            })
            .and_then(|()| Ok(rustix::fs::syncfs(File::open(&exchange.dir)?)?));
        match prepared {
            Ok(()) => Ok(exchange),
            Err(error) => {
                exchange.give_up();
                Err(error.into())
            }
        }
    }

    fn prepare_part(
        &self,
        part: &Part,
        id: &str,
        cause: &Cause,
        change: &Change,
        games: &[GameId],
    ) -> io::Result<()> {
        let save = part.save();
        copy_save(&change.from, &save)?;
        let present = self.save_dir(&part.profile, &part.game);
        if change.from != present {
            carry_set_aside(&present, &save)?;
        }
        container::write_both(&save, &change.content)
            .map_err(|error| error.downcast().unwrap_or_else(io::Error::other))?;
        let mark = Mark {
            exchange: id.to_owned(),
            session: cause.session.clone(),
            save_ram: digest_of(&change.content),
        };
        let path = save.join(MARK);
        if path.try_exists()? {
            fs::remove_file(&path)?;
        }
        write_new(&path, &serde_json::to_vec(&mark)?)?;
        if change.is_kept {
            earlier_saves::describe(&part.dir, cause, games)?;
        }
        Ok(())
    }

    /// Goes on with a decided exchange from wherever it is, to its end.
    fn complete_exchange(&self, exchange: &Exchange) -> io::Result<()> {
        let parts = Part::all(&exchange.dir)?;
        for part in &parts {
            let save_dir = self.save_dir(&part.profile, &part.game);
            if save_dir.try_exists()? {
                part.swap(&save_dir, &exchange.id)?;
            }
        }
        for part in &parts {
            let save_dir = self.save_dir(&part.profile, &part.game);
            // A save deleted meanwhile has no history either.
            if save_dir.try_exists()? && part.is_kept()? {
                self.keep_replaced(part)?;
            } else {
                self.discard(exchange, part)?;
            }
        }
        fs::remove_dir(&exchange.dir)?;
        sync_dir(&self.saves_dir().join(ARRIVING))
    }

    /// Moves the save that a part replaced to the history of its game.
    fn keep_replaced(&self, part: &Part) -> io::Result<()> {
        let history = self.history_dir(&part.profile, &part.game);
        fs::create_dir_all(&history)?;
        for dir in history.ancestors().skip(1).take(3) {
            sync_dir(dir)?;
        }
        earlier_saves::enter(&part.dir, &history)
    }

    /// Deletes a part, which is out of the exchange in one step first: what a deletion cut
    /// short left of a save would pass for one.
    fn discard(&self, exchange: &Exchange, part: &Part) -> io::Result<()> {
        let name = format!("{}-{}", part.profile, part.game);
        let removed_name = format!("{}-{name}", exchange.id);
        match self.set_aside(&exchange.dir, &name, &removed_name)? {
            Some(removed) => removed.delete(),
            None => Ok(()),
        }
    }
}

impl Exchange {
    fn is_decided(&self) -> bool {
        !self
            .dir
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(PREPARED.as_bytes())
    }

    /// Gives a prepared exchange its final name. After a failure it is gone.
    fn decide(self) -> io::Result<Self> {
        let decided = Self {
            dir: self.dir.with_file_name(format!("{EXCHANGE}{}", self.id)),
            id: self.id.clone(),
        };
        let parent = self.dir.parent().unwrap_or(&self.dir).to_owned();
        if let Err(error) = fs::rename(&self.dir, &decided.dir) {
            self.give_up();
            return Err(error);
        }
        // Decided all the same if it cannot be taken back.
        if let Err(error) = sync_dir(&parent)
            && fs::rename(&decided.dir, &self.dir).is_ok()
        {
            self.give_up();
            return Err(error);
        }
        Ok(decided)
    }

    /// Deletes a prepared exchange. What stays is deleted with the next one.
    fn give_up(&self) {
        if let Err(error) = delete_dir(&self.dir) {
            error!(exchange = self.id, %error, "cannot delete what an exchange prepared");
        }
    }
}

/// Copies the save directory `from` to the new directory `to`. As everywhere, links and what
/// overlays leave are no part of a save: an overlay leaves directories that nobody can open.
fn copy_save(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    let listed = match entries(from) {
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Ok(()),
        listed => listed?,
    };
    for entry in listed {
        let (path, target) = (entry.path(), to.join(entry.file_name()));
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_save(&path, &target)?;
        } else if kind.is_file() {
            copy_file(&path, &target)?;
        }
    }
    Ok(())
}

/// Copies a file with the time it was written.
fn copy_file(from: &Path, to: &Path) -> io::Result<()> {
    fs::copy(from, to)?;
    let written = fs::metadata(from)?.modified()?;
    File::open(to)?.set_modified(written)
}

/// Copies to `to` the files that an engine set aside in `from`, but for those already there.
fn carry_set_aside(from: &Path, to: &Path) -> io::Result<()> {
    for entry in entries(from)? {
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|name| container::is_set_aside(name)) else {
            continue;
        };
        if !entry.file_type()?.is_file() {
            continue;
        }
        let bytes = fs::read(entry.path())?;
        let slot = name.trim_end_matches(|c: char| c.is_ascii_digit());
        let names = std::iter::once(name.to_owned())
            .chain((0u32..).map(|number| format!("{slot}{number}")));
        for name in names {
            let target = to.join(name);
            if !target.try_exists()? {
                copy_file(&entry.path(), &target)?;
                break;
            }
            if fs::read(&target)? == bytes {
                break;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use hearth_save::container::{Slots, Store};
    use tempfile::TempDir;

    use super::*;
    use crate::earlier_saves::{BroughtBack, ReplacedBy, Since};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// What a cut leaves of an exchange that is prepared, decided, that swaps three saves,
    /// keeps two of the replaced ones, deletes the third in two steps, and is over.
    const STEPS: usize = 9;
    const DECIDED: usize = 2;

    const KEPT: [u8; 2] = [1, 2];
    const NOT_KEPT: u8 = 3;
    const GAMES: [u8; 3] = [1, 2, 3];

    struct Console {
        dir: TempDir,
        library: Library,
        player: ProfileId,
    }

    fn open(data: &Path) -> crate::Result<Library> {
        Library::open(data, &data.join("catalog"), Path::new("disc"))
    }

    fn game(number: u8) -> GameId {
        GameId::from_digest([number; 32])
    }

    fn content(value: u8) -> Snapshot {
        let mut content = Snapshot::default();
        content.update(Medium::SaveRam, &[value; 64]);
        content.update(Medium::Rtc, &[7; 8]);
        content
    }

    /// The save of a game before the exchange, and after it.
    fn before(number: u8) -> Snapshot {
        content(number)
    }

    fn after(number: u8) -> Snapshot {
        content(number + 100)
    }

    fn cause() -> Cause {
        Cause {
            by: ReplacedBy::App {
                title: "Boxes".to_owned(),
            },
            session: "session".to_owned(),
        }
    }

    impl Console {
        /// A console where a player has a save of each game.
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let dir = tempfile::tempdir()?;
            let library = open(dir.path())?;
            let player = library.create_profile("cat")?.id;
            let console = Self {
                dir,
                library,
                player,
            };
            for number in GAMES {
                console.play(number, &content(0))?;
                console.play(number, &before(number))?;
                let core = console.save_dir(number).join("core");
                fs::create_dir(&core)?;
                fs::write(core.join("card"), [number])?;
            }
            Ok(console)
        }

        fn play(&self, number: u8, save: &Snapshot) -> TestResult {
            let created = self.library.create_save_dir(&self.player, &game(number))?;
            Store::open(&created.ok_or("no such profile")?)?.commit(save)?;
            Ok(())
        }

        fn save_dir(&self, number: u8) -> PathBuf {
            self.library.save_dir(&self.player, &game(number))
        }

        fn saved(&self, number: u8) -> Slots {
            container::read(&self.save_dir(number))
        }

        fn changes(&self, numbers: &[u8]) -> Vec<Change> {
            numbers
                .iter()
                .map(|&number| Change {
                    game: game(number),
                    from: self.save_dir(number),
                    content: after(number),
                    is_kept: number != NOT_KEPT,
                })
                .collect()
        }

        fn decided(&self, numbers: &[u8]) -> Result<Exchange, Box<dyn std::error::Error>> {
            let changes = self.changes(numbers);
            let prepared = self
                .library
                .prepare_exchange(&self.player, &cause(), &changes)
                .map_err(|error| format!("{error:?}"))?;
            Ok(prepared.decide()?)
        }

        fn part(&self, exchange: &Exchange, number: u8) -> Part {
            Part::new(&exchange.dir, self.player, game(number))
        }

        fn swap(&self, exchange: &Exchange, number: u8) -> io::Result<()> {
            let part = self.part(exchange, number);
            part.swap(&self.save_dir(number), &exchange.id)
        }

        /// Runs the first `steps` of the exchange of every game.
        fn cut_after(&self, steps: usize) -> TestResult {
            if steps == 0 {
                return Ok(());
            }
            let changes = self.changes(&GAMES);
            let prepared = self
                .library
                .prepare_exchange(&self.player, &cause(), &changes)
                .map_err(|error| format!("{error:?}"))?;
            if steps == 1 {
                return Ok(());
            }
            let exchange = prepared.decide()?;
            let library = &self.library;
            let last = self.part(&exchange, NOT_KEPT);
            let name = last.dir.file_name().ok_or("no name")?.to_owned();
            let name = name.to_str().ok_or("no name")?;
            let mut removed = None;
            for step in DECIDED + 1..=steps {
                match step {
                    3..=5 => self.swap(&exchange, GAMES[step - 3])?,
                    6..=7 => library.keep_replaced(&self.part(&exchange, KEPT[step - 6]))?,
                    8 => removed = library.set_aside(&exchange.dir, name, name)?,
                    _ => {
                        removed.take().ok_or("nothing to delete")?.delete()?;
                        fs::remove_dir(&exchange.dir)?;
                    }
                }
            }
            Ok(())
        }

        fn reopen(self) -> Result<Self, Box<dyn std::error::Error>> {
            let Self {
                dir,
                library,
                player,
            } = self;
            drop(library);
            let library = open(dir.path())?;
            Ok(Self {
                dir,
                library,
                player,
            })
        }

        fn left_in(&self, name: &str) -> io::Result<usize> {
            Ok(entries(&self.library.saves_dir().join(name))?.len())
        }

        fn history(&self, number: u8) -> io::Result<Vec<Slots>> {
            let history = self.library.history_dir(&self.player, &game(number));
            let entries = entries(&history)?;
            let saves = entries
                .iter()
                .map(|entry| container::read(&entry.path().join(FOLDERS).join(WHOLE_SAVE)));
            Ok(saves.collect())
        }

        /// Checks that the exchange was done whole, or not at all.
        fn check(&self, is_done: bool) -> TestResult {
            for number in GAMES {
                let save = match is_done {
                    true => after(number),
                    false => before(number),
                };
                assert_eq!(self.saved(number), Slots::Whole(save));
                assert_eq!(fs::read(self.save_dir(number).join("core/card"))?, [number]);
                let kept = match is_done && KEPT.contains(&number) {
                    true => vec![Slots::Whole(before(number))],
                    false => vec![],
                };
                assert_eq!(self.history(number)?, kept);
            }
            assert_eq!(self.left_in(ARRIVING)?, 0);
            assert_eq!(self.left_in(".removed")?, 0);
            Ok(())
        }
    }

    #[test]
    fn an_exchange_cut_after_any_step_is_whole_when_the_library_opens() -> TestResult {
        for steps in 0..=STEPS {
            let console = Console::new()?;
            console.cut_after(steps)?;
            let console = console.reopen()?;
            console.check(steps >= DECIDED)?;
            console.reopen()?.check(steps >= DECIDED)?;
        }
        Ok(())
    }

    #[test]
    fn an_exchange_cut_after_any_step_is_whole_before_any_of_its_games_starts() -> TestResult {
        for steps in 0..STEPS {
            for number in GAMES {
                let console = Console::new()?;
                console.cut_after(steps)?;
                let created = console
                    .library
                    .create_save_dir(&console.player, &game(number))?;
                assert_eq!(created, Some(console.save_dir(number)));
                for number in GAMES {
                    let save = match steps >= DECIDED {
                        true => after(number),
                        false => before(number),
                    };
                    assert_eq!(console.saved(number), Slots::Whole(save));
                }
            }
        }
        Ok(())
    }

    #[test]
    fn a_preparation_cut_short_leaves_nothing() -> TestResult {
        let console = Console::new()?;
        console.cut_after(1)?;
        let prepared = console.library.exchanges()?.pop().ok_or("not prepared")?;
        fs::remove_file(console.part(&prepared, 2).save().join("save.0"))?;
        fs::remove_file(console.part(&prepared, 1).dir.join(REPLACED))?;
        console.reopen()?.check(false)
    }

    #[test]
    fn a_new_save_that_loses_a_slot_brings_no_older_one_back() -> TestResult {
        for slot in ["save.0", "save.1"] {
            let console = Console::new()?;
            let changes = console.changes(&GAMES);
            console
                .library
                .exchange_saves(&console.player, &cause(), &changes)
                .map_err(|error| format!("{error:?}"))?;
            console.check(true)?;
            for number in GAMES {
                fs::write(console.save_dir(number).join(slot), b"garbage")?;
                let store = Store::open(&console.save_dir(number))?;
                assert_eq!(store.current(), Some(&after(number)));
            }
        }
        Ok(())
    }

    #[test]
    fn a_save_deleted_meanwhile_stays_deleted_and_the_others_are_exchanged() -> TestResult {
        for steps in DECIDED..=5 {
            let console = Console::new()?;
            console.cut_after(steps)?;
            // As a version that knows nothing of exchanges deletes it.
            fs::remove_dir_all(console.save_dir(1))?;
            let console = console.reopen()?;
            assert!(!console.save_dir(1).exists());
            assert_eq!(console.history(1)?, []);
            for number in [2, 3] {
                assert_eq!(console.saved(number), Slots::Whole(after(number)));
            }
            assert_eq!(console.left_in(ARRIVING)?, 0);
            console
                .library
                .create_save_dir(&console.player, &game(1))?
                .ok_or("no such profile")?;
            assert_eq!(console.saved(1), Slots::Empty);
        }
        Ok(())
    }

    #[test]
    fn the_exchanges_of_a_removed_profile_go_with_it() -> TestResult {
        for steps in 1..STEPS {
            for is_reopened in [false, true] {
                let console = Console::new()?;
                console.library.create_profile("dog")?;
                console.cut_after(steps)?;
                assert!(console.library.remove_profile(&console.player)?);
                let console = match is_reopened {
                    true => console.reopen()?,
                    false => console,
                };
                assert_eq!(console.left_in(ARRIVING)?, 0);
                let player = console.player.to_string();
                assert!(!console.library.saves_dir().join(&player).exists());
                assert!(!console.library.history.join(&player).exists());
                assert_eq!(console.library.profiles()?.len(), 1);
            }
        }
        Ok(())
    }

    #[test]
    fn several_unfinished_exchanges_are_told_apart() -> TestResult {
        let console = Console::new()?;
        let first = console.decided(&[1])?;
        console.swap(&first, 1)?;
        let second = console.decided(&[2, 3])?;
        console.swap(&second, 3)?;
        console
            .library
            .prepare_exchange(&console.player, &cause(), &console.changes(&GAMES))
            .map_err(|error| format!("{error:?}"))?;
        for (number, awaits) in [(1, false), (2, true), (3, false)] {
            let library = &console.library;
            let found = library.awaits_exchange(&console.player, &game(number))?;
            assert_eq!(found, awaits, "{number}");
        }
        // Another change of a save waits until its last one is over.
        let again =
            console
                .library
                .exchange_saves(&console.player, &cause(), &console.changes(&[1]));
        assert!(matches!(again, Err(NotExchanged::Failed(_))), "{again:?}");
        console.reopen()?.check(true)
    }

    #[test]
    fn a_game_waits_for_a_save_that_cannot_be_put_in_its_place() -> TestResult {
        let console = Console::new()?;
        let exchange = console.decided(&[1, 2])?;
        console.swap(&exchange, 1)?;
        let stray = exchange.dir.join("stray");
        fs::create_dir(&stray)?;
        let library = &console.library;
        assert!(library.create_save_dir(&console.player, &game(2)).is_err());
        for number in [1, 3] {
            library.create_save_dir(&console.player, &game(number))?;
        }
        fs::remove_dir(stray)?;
        library.create_save_dir(&console.player, &game(2))?;
        assert_eq!(console.saved(2), Slots::Whole(after(2)));
        assert_eq!(console.left_in(ARRIVING)?, 0);
        Ok(())
    }

    #[test]
    fn a_replaced_save_that_cannot_be_kept_yet_waits_and_the_game_starts() -> TestResult {
        let console = Console::new()?;
        fs::write(&console.library.history, b"")?;
        console
            .library
            .exchange_saves(&console.player, &cause(), &console.changes(&[1]))
            .map_err(|error| format!("{error:?}"))?;
        console.play(1, &content(50))?;
        assert_eq!(console.left_in(ARRIVING)?, 1);

        fs::remove_file(&console.library.history)?;
        let console = console.reopen()?;
        assert_eq!(console.saved(1), Slots::Whole(content(50)));
        assert_eq!(console.history(1)?, [Slots::Whole(before(1))]);
        assert_eq!(console.left_in(ARRIVING)?, 0);
        Ok(())
    }

    #[test]
    fn without_room_nothing_changes_and_nothing_is_left() -> TestResult {
        let console = Console::new()?;
        let large = File::create(console.save_dir(2).join("core/large"))?;
        large.set_len(1 << 43)?;
        let exchanged =
            console
                .library
                .exchange_saves(&console.player, &cause(), &console.changes(&GAMES));
        assert!(
            matches!(exchanged, Err(NotExchanged::NoSpace)),
            "{exchanged:?}"
        );
        console.check(false)
    }

    #[test]
    fn a_preparation_that_fails_leaves_nothing() -> TestResult {
        let console = Console::new()?;
        fs::write(console.save_dir(3).join("save.1"), b"garbage")?;
        let exchanged =
            console
                .library
                .exchange_saves(&console.player, &cause(), &console.changes(&GAMES));
        assert!(
            matches!(exchanged, Err(NotExchanged::Failed(_))),
            "{exchanged:?}"
        );
        for number in [1, 2] {
            assert_eq!(console.saved(number), Slots::Whole(before(number)));
            assert_eq!(console.history(number)?, []);
        }
        assert_eq!(console.left_in(ARRIVING)?, 0);
        Ok(())
    }

    #[test]
    fn what_is_no_part_of_a_save_is_not_copied() -> TestResult {
        let console = Console::new()?;
        let save_dir = console.save_dir(1);
        let closed = save_dir.join("work");
        fs::create_dir(&closed)?;
        fs::set_permissions(&closed, fs::Permissions::from_mode(0o000))?;
        let secret = console.dir.path().join("secret");
        fs::write(&secret, b"secret")?;
        for name in ["link", "save.0.new", MARK] {
            std::os::unix::fs::symlink(&secret, save_dir.join(name))?;
        }
        console
            .library
            .exchange_saves(&console.player, &cause(), &console.changes(&[1]))
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(console.saved(1), Slots::Whole(after(1)));
        assert_eq!(console.history(1)?, [Slots::Whole(before(1))]);
        assert!(!save_dir.join("link").is_symlink());
        assert_eq!(fs::read(&secret)?, b"secret");
        assert_eq!(console.left_in(ARRIVING)?, 0);
        Ok(())
    }

    #[test]
    fn a_save_that_comes_back_takes_along_the_files_set_aside_since() -> TestResult {
        let console = Console::new()?;
        let aside = |number: u8, bytes: &[u8]| {
            let name = format!("save.0.damaged-{number}");
            fs::write(console.save_dir(1).join(name), bytes)
        };
        aside(0, b"old")?;
        let library = &console.library;
        library
            .exchange_saves(&console.player, &cause(), &console.changes(&[1]))
            .map_err(|error| format!("{error:?}"))?;
        aside(1, b"new")?;
        // As if the file of the same name had been deleted by the player in between.
        aside(0, b"other")?;
        let earlier = library.earlier_saves(&console.player, &game(1))?;
        let [earlier] = &earlier[..] else {
            return Err("not in the history".into());
        };
        assert_eq!(earlier.since, Since::Unchanged);
        let back = library.bring_back(&console.player, &game(1), &earlier.id, true)?;
        assert_eq!(back, BroughtBack::Done(vec![game(1)]));
        assert_eq!(console.saved(1), Slots::Whole(before(1)));
        let mut kept = Vec::new();
        for entry in entries(&console.save_dir(1))? {
            if entry
                .file_name()
                .to_str()
                .is_some_and(container::is_set_aside)
            {
                kept.push(fs::read(entry.path())?);
            }
        }
        kept.sort();
        assert_eq!(kept, [b"new".to_vec(), b"old".to_vec(), b"other".to_vec()]);
        Ok(())
    }
}
