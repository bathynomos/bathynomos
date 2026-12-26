//! The saves that others replaced, and bringing one back
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md#bringing-back-an-earlier-save)).
//!
//! ```text
//! <data>/history/<profile id>/<game id>/<number>/replaced.json   what replaced it, and when
//! <data>/history/<profile id>/<game id>/<number>/folders/save/   the whole save directory
//! ```
//!
//! The same history has what the save of a store replaced, whose folders are only some of
//! the files of a game: those entries are not listed here.
//!
//! The changes of one session of an app belong together: what it moved from a first game to
//! a second and then to a third would be doubled or lost if only the last two came back.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::num::ParseIntError;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::SystemTime;

use hearth_games::{GameId, ProfileId};
use hearth_save::container::{self, Slots, Snapshot};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use tracing::warn;
use uuid::Uuid;

use crate::exchange::{Change, NotExchanged, is_as_left_by};
use crate::library::{Library, Result, decoded, from_unix_seconds, lock, sync_dir, unix_seconds};
use crate::saves::{delete_dir, directory_name, entries};
use crate::whole::{read_whole, write_new};

/// What says where a save in the history comes from.
pub(crate) const REPLACED: &str = "replaced.json";

/// The folders of a save in the history.
pub(crate) const FOLDERS: &str = "folders";

/// The folder that is a whole save directory.
pub(crate) const WHOLE_SAVE: &str = "save";

/// How many replaced saves the history keeps of a game, for a profile.
const HISTORY_LENGTH: usize = 10;

const REPLACED_LIMIT: u64 = 1024 * 1024;

/// What replaced a save.
#[derive(Clone, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReplacedBy {
    /// An app, with the title it had.
    App { title: String },
    /// One of its own earlier saves, which the player brought back.
    EarlierSave,
}

/// Names a save in the history of its game.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct EarlierSaveId(u64);

impl FromStr for EarlierSaveId {
    type Err = ParseIntError;

    fn from_str(id: &str) -> std::result::Result<Self, Self::Err> {
        id.parse().map(Self)
    }
}

impl fmt::Display for EarlierSaveId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A save that another replaced, and that can come back.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct EarlierSave {
    pub id: EarlierSaveId,
    /// When it was replaced, by the clock of the console.
    pub replaced: SystemTime,
    pub by: ReplacedBy,
    /// What became of the save that replaced it.
    pub since: Since,
    /// The other games whose saves changed with this one.
    pub together: Vec<ChangedTogether>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ChangedTogether {
    pub game: GameId,
    /// Its last known title.
    pub title: Option<String>,
    pub since: Since,
}

/// What became of the save of a game since the change that an earlier save would undo.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Since {
    Unchanged,
    /// It was played or changed otherwise, which bringing back the earlier one loses.
    Changed,
    /// The history has no earlier one any more, so nothing of it can come back.
    Gone,
}

/// What came of bringing back an earlier save.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BroughtBack {
    /// These games have their earlier save.
    Done(Vec<GameId>),
    /// The history has no such save any more. Nothing changed.
    Gone,
    /// The present save of this game cannot be read whole, and waits for the next start of
    /// the game. Nothing changed.
    Unsettled(GameId),
    /// The console has no room to keep the present saves. Nothing changed.
    NoSpace,
}

/// Why saves are exchanged.
pub(crate) struct Cause {
    pub by: ReplacedBy,
    /// The same for all the changes that belong together, and for no other.
    pub session: String,
}

/// The record of an entry, as the stores write it too, with what only an exchange tells.
#[derive(Serialize, Deserialize)]
struct Replaced {
    from: String,
    replaced: i64,
    places: BTreeMap<String, String>,
    #[serde(default)]
    exchange: Option<Exchanged>,
}

#[derive(Serialize, Deserialize)]
struct Exchanged {
    by: ReplacedBy,
    session: String,
    /// The games whose saves changed in the same step, this one included.
    games: Vec<String>,
}

/// A whole save directory in the history.
struct Entry {
    game: GameId,
    number: u64,
    dir: PathBuf,
    replaced: i64,
    exchanged: Exchanged,
}

impl Entry {
    /// What the history has in `dir`; `None` for the entry of a store.
    fn read(game: GameId, number: u64, dir: PathBuf) -> io::Result<Option<Self>> {
        let replaced: Replaced =
            serde_json::from_slice(&read_whole(&dir.join(REPLACED), REPLACED_LIMIT)?)?;
        Ok(replaced.exchange.map(|exchanged| Self {
            game,
            number,
            dir,
            replaced: replaced.replaced,
            exchanged,
        }))
    }

    fn save(&self) -> PathBuf {
        self.dir.join(FOLDERS).join(WHOLE_SAVE)
    }

    /// `None` if there is no whole save in it.
    fn content(&self) -> Option<Snapshot> {
        match container::read(&self.save()) {
            Slots::Whole(content) => Some(content),
            Slots::Empty | Slots::Unsettled => None,
        }
    }
}

/// Makes `dir`, whose folder is a save directory of one of `games`, an entry of its history.
pub(crate) fn describe(dir: &Path, cause: &Cause, games: &[GameId]) -> io::Result<()> {
    let replaced = Replaced {
        from: "console".to_owned(),
        replaced: unix_seconds(SystemTime::now()),
        places: BTreeMap::from([(WHOLE_SAVE.to_owned(), String::new())]),
        exchange: Some(Exchanged {
            by: cause.by.clone(),
            session: cause.session.clone(),
            games: games.iter().map(GameId::to_string).collect(),
        }),
    };
    write_new(&dir.join(REPLACED), &serde_json::to_vec(&replaced)?)
}

/// Moves the entry `dir`, whole and synced, to the end of `history` in one step, and deletes
/// the oldest ones beyond its length.
pub(crate) fn enter(dir: &Path, history: &Path) -> io::Result<()> {
    let mut numbers = numbers(history)?;
    let number = numbers.last().map_or(1, |last| last + 1);
    fs::rename(dir, history.join(number.to_string()))?;
    sync_dir(history)?;
    numbers.push(number);
    let older = numbers.len().saturating_sub(HISTORY_LENGTH);
    for number in &numbers[..older] {
        delete_dir(&history.join(number.to_string()))?;
    }
    Ok(())
}

/// The numbers of the entries of `history`, the oldest first.
fn numbers(history: &Path) -> io::Result<Vec<u64>> {
    let mut numbers: Vec<u64> = entries(history)?
        .iter()
        .filter_map(directory_name)
        .collect();
    numbers.sort_unstable();
    Ok(numbers)
}

impl Library {
    /// The earlier saves of a game that can come back, the last replaced first.
    pub fn earlier_saves(&self, profile: &ProfileId, game: &GameId) -> Result<Vec<EarlierSave>> {
        let _saves = lock(&self.saves_lock);
        self.complete_exchanges();
        let history = self.entries_of(profile)?;
        let mut saves = Vec::new();
        for entry in history.iter().rev().filter(|entry| entry.game == *game) {
            if entry.content().is_none() {
                continue;
            }
            let mut together = Vec::new();
            for other in games_of_session(&history, &entry.exchanged.session) {
                if other == *game {
                    continue;
                }
                let since = match of_session(&history, &entry.exchanged.session, &other) {
                    Some(earlier) if earlier.content().is_some() => self.since(profile, earlier)?,
                    _ => Since::Gone,
                };
                together.push(ChangedTogether {
                    game: other,
                    title: self.known_title(&other)?,
                    since,
                });
            }
            saves.push(EarlierSave {
                id: EarlierSaveId(entry.number),
                replaced: from_unix_seconds(entry.replaced),
                by: entry.exchanged.by.clone(),
                since: self.since(profile, entry)?,
                together,
            });
        }
        Ok(saves)
    }

    /// Brings back an earlier save of a game, and with `together` those of the games that
    /// changed with it, but for the ones that are gone. The present saves go to the history,
    /// from where they can come back in the same way. None of the games is open.
    pub fn bring_back(
        &self,
        profile: &ProfileId,
        game: &GameId,
        save: &EarlierSaveId,
        together: bool,
    ) -> Result<BroughtBack> {
        let _saves = lock(&self.saves_lock);
        self.complete_exchanges();
        let history = self.entries_of(profile)?;
        let Some(chosen) = history
            .iter()
            .find(|entry| entry.game == *game && entry.number == save.0)
        else {
            return Ok(BroughtBack::Gone);
        };
        let session = &chosen.exchanged.session;
        let mut brought = vec![chosen];
        if together {
            let others = games_of_session(&history, session);
            brought.extend(
                others
                    .iter()
                    .filter(|other| *other != game)
                    .filter_map(|other| of_session(&history, session, other)),
            );
        }
        let mut games = Vec::new();
        let mut changes = Vec::new();
        for entry in brought {
            let Some(content) = entry.content() else {
                if entry.game == *game {
                    return Ok(BroughtBack::Gone);
                }
                continue;
            };
            games.push(entry.game);
            match container::read(&self.save_dir(profile, &entry.game)) {
                Slots::Unsettled => return Ok(BroughtBack::Unsettled(entry.game)),
                Slots::Whole(present) if present == content => {}
                Slots::Whole(_) | Slots::Empty => changes.push(Change {
                    game: entry.game,
                    from: entry.save(),
                    content,
                    is_kept: true,
                }),
            }
        }
        let cause = Cause {
            by: ReplacedBy::EarlierSave,
            session: Uuid::new_v4().simple().to_string(),
        };
        match self.exchange_saves(profile, &cause, &changes) {
            Ok(()) => Ok(BroughtBack::Done(games)),
            Err(NotExchanged::NoSpace) => Ok(BroughtBack::NoSpace),
            Err(NotExchanged::Failed(error)) => Err(error.into()),
        }
    }

    /// Whether the history of a game has its save from before the first change of `session`.
    pub(crate) fn has_kept(
        &self,
        profile: &ProfileId,
        game: &GameId,
        session: &str,
    ) -> io::Result<bool> {
        let history = self.entries_of_game(profile, *game)?;
        Ok(of_session(&history, session, game).is_some())
    }

    /// The last known title of a game, in the library or not.
    pub(crate) fn known_title(&self, game: &GameId) -> Result<Option<String>> {
        let title = self
            .db()
            .query_row(
                "SELECT title FROM games WHERE id = ?1",
                [game.to_string()],
                |row| decoded(row.get(0)),
            )
            .optional()?;
        Ok(title.flatten())
    }

    fn since(&self, profile: &ProfileId, entry: &Entry) -> io::Result<Since> {
        let save_dir = self.save_dir(profile, &entry.game);
        let is_unchanged = match container::read(&save_dir) {
            Slots::Whole(present) => is_as_left_by(&save_dir, &entry.exchanged.session, &present)?,
            Slots::Empty | Slots::Unsettled => false,
        };
        Ok(match is_unchanged {
            true => Since::Unchanged,
            false => Since::Changed,
        })
    }

    /// What exchanges left in the history of every game of a profile, the oldest first for
    /// each game.
    fn entries_of(&self, profile: &ProfileId) -> io::Result<Vec<Entry>> {
        let mut found = Vec::new();
        for game in entries(&self.profile_history_dir(profile))? {
            if let Some(game) = directory_name(&game) {
                found.extend(self.entries_of_game(profile, game)?);
            }
        }
        Ok(found)
    }

    fn entries_of_game(&self, profile: &ProfileId, game: GameId) -> io::Result<Vec<Entry>> {
        let history = self.history_dir(profile, &game);
        let mut found = Vec::new();
        for number in numbers(&history)? {
            match Entry::read(game, number, history.join(number.to_string())) {
                Ok(entry) => found.extend(entry),
                Err(error) => {
                    warn!(%profile, %game, number, %error, "an earlier save cannot be read");
                }
            }
        }
        Ok(found)
    }
}

/// The games whose saves changed in `session`, by what `history` still has of it.
fn games_of_session(history: &[Entry], session: &str) -> BTreeSet<GameId> {
    history
        .iter()
        .filter(|entry| entry.exchanged.session == session)
        .flat_map(|entry| &entry.exchanged.games)
        .filter_map(|game| game.parse().ok())
        .collect()
}

/// The save of `game` from before the first change of `session`.
fn of_session<'a>(history: &'a [Entry], session: &str, game: &GameId) -> Option<&'a Entry> {
    history
        .iter()
        .find(|entry| entry.game == *game && entry.exchanged.session == session)
}
