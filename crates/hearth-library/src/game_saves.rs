//! The saves that the player gives to apps
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md)).
//!
//! What an app sees is in a directory of its own for as long as it is open:
//!
//! ```text
//! <lent>/session                 the id of this session of the app
//! <lent>/games/<game id>/        what the app sees, read-only
//!     about.toml                 the title and the system of the game
//!     save                       a copy of its save memory
//!     game/                      where its files are bound
//! ```
//!
//! The copy is also what a proposal is compared with: an app that proposes a new save has
//! seen the one it replaces.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use hearth_games::{GameId, ProfileId, SystemId};
use hearth_save::container::{self, Medium, Slots, Snapshot};
use rusqlite::params;
use serde::Serialize;
use tracing::{error, warn};
use uuid::Uuid;

use crate::earlier_saves::{Cause, ReplacedBy};
use crate::exchange::{Change, NotExchanged};
use crate::library::{Error, Game, IN_LIBRARY, Library, Result, decoded, lock};
use crate::whole::{read_whole, write_new};

const SESSION: &str = "session";
const GAMES: &str = "games";
const ABOUT: &str = "about.toml";
const SAVE: &str = "save";
const FILES: &str = "game";

const SESSION_LIMIT: u64 = 64;

/// A game that the player can give to an app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OfferedGame {
    pub game: GameId,
    pub given: bool,
    /// Whether its save can be read whole. One that cannot waits for the next start of the
    /// game, and no app gets it.
    pub readable: bool,
}

/// Why no save that an app proposed was kept.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Refusal {
    /// One is of a game that the app does not have, or no longer.
    Access,
    /// The console has another save than the one that the app saw.
    Changed,
    /// One has not the size of the save it replaces.
    Size,
    NoSpace,
    Failed,
}

impl Refusal {
    /// As the app is told.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Access => "access",
            Self::Changed => "changed",
            Self::Size => "size",
            Self::NoSpace => "no-space",
            Self::Failed => "failed",
        }
    }
}

impl From<NotExchanged> for Refusal {
    fn from(error: NotExchanged) -> Self {
        match error {
            NotExchanged::NoSpace => Self::NoSpace,
            NotExchanged::Failed(error) => failed(error),
        }
    }
}

/// The refusal for an error that is not the app's.
fn failed(error: impl Into<Error>) -> Refusal {
    error!(error = %error.into(), "the saves that an app proposed cannot be kept");
    Refusal::Failed
}

/// What the save directory of a game tells.
enum Saved {
    Nothing,
    /// A save memory, with the other media.
    Memory(Snapshot),
    Unsettled,
}

#[derive(Serialize)]
struct About<'a> {
    title: &'a str,
    system: &'a str,
}

impl Library {
    /// The games of `systems` in the library that `profile` has a save of, by title, and
    /// which of them it gave to `app`.
    pub fn games_for_app(
        &self,
        app: &GameId,
        profile: &ProfileId,
        systems: &[SystemId],
    ) -> Result<Vec<OfferedGame>> {
        let _saves = lock(&self.saves_lock);
        self.complete_exchanges();
        let given = self.given_games(app, profile)?;
        let mut offered = Vec::new();
        for game in self.games_by_title(systems)? {
            let readable = match self.saved(profile, &game.id)? {
                Saved::Nothing => continue,
                Saved::Memory(_) => true,
                Saved::Unsettled => false,
            };
            offered.push(OfferedGame {
                game: game.id,
                given: given.contains(&game.id),
                readable,
            });
        }
        Ok(offered)
    }

    /// Gives the save of a game to an app, for one profile, or takes it back. No save that
    /// the app proposes for the game is put in place after that. An error when the console
    /// does not have the profile, the app or the game to give.
    pub fn give_game(
        &self,
        app: &GameId,
        profile: &ProfileId,
        game: &GameId,
        given: bool,
    ) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        let row = params![profile.to_string(), app.to_string(), game.to_string()];
        if !given {
            self.db().execute(
                "DELETE FROM given_games WHERE profile = ?1 AND app = ?2 AND game = ?3",
                row,
            )?;
            return Ok(());
        }
        let written = self.db().execute(
            &format!(
                "INSERT INTO given_games (profile, app, game)
                 SELECT ?1, ?2, ?3
                 WHERE EXISTS (SELECT 1 FROM profiles WHERE id = ?1 AND removed = 0)
                     AND EXISTS (SELECT 1 FROM programs WHERE game = ?2 AND kind = 'app')
                     AND EXISTS (SELECT 1 FROM games WHERE id = ?2 AND {IN_LIBRARY})
                     AND EXISTS (SELECT 1 FROM games WHERE id = ?3 AND {IN_LIBRARY})
                 ON CONFLICT DO UPDATE SET game = excluded.game"
            ),
            row,
        )?;
        match written {
            0 => Err(Error::NotInLibrary),
            _ => Ok(()),
        }
    }

    /// Fills the new directory `lent` with what `app` sees of the games of `systems` that
    /// `profile` gave it, and returns the files to bind on `game/` of each: a directory, or
    /// one file on that of its name. A game whose save cannot be read whole, or whose files
    /// are away, is left out, and so are all of them if the recipe of the app asks for none.
    pub fn lend_saves(
        &self,
        app: &GameId,
        profile: &ProfileId,
        systems: &[SystemId],
        lent: &Path,
    ) -> Result<Vec<(GameId, PathBuf)>> {
        fs::create_dir_all(lent)?;
        fs::create_dir(lent.join(GAMES))?;
        let session = Uuid::new_v4().simple().to_string();
        fs::write(lent.join(SESSION), session)?;
        let _saves = lock(&self.saves_lock);
        self.complete_exchanges();
        // An update may have taken its place since the caller read the recipe.
        if !self.works_with_saves(app)? {
            warn!(%app, "no save is lent to an app that does not work with them");
            return Ok(Vec::new());
        }
        let given = self.given_games(app, profile)?;
        let mut files = Vec::new();
        for game in self.games_by_title(systems)? {
            if !given.contains(&game.id) {
                continue;
            }
            let Some(content) = files_to_bind(&game) else {
                warn!(game = %game.id, "a game is not given to an app without its files");
                continue;
            };
            let Saved::Memory(save) = self.saved(profile, &game.id)? else {
                warn!(game = %game.id, "a game is not given to an app without a whole save");
                continue;
            };
            if files.is_empty() {
                self.add_save_reader(app, profile)?;
            }
            let dir = lent.join(GAMES).join(game.id.to_string());
            let bound = dir.join(FILES);
            fs::create_dir_all(&bound)?;
            if let (false, Some(name)) = (content.is_dir(), content.file_name()) {
                fs::write(bound.join(name), b"")?;
            }
            let about = About {
                title: &game.title,
                system: game.system.as_str(),
            };
            fs::write(
                dir.join(ABOUT),
                toml::to_string(&about).map_err(io::Error::other)?,
            )?;
            fs::write(dir.join(SAVE), save_ram(&save))?;
            files.push((game.id, content));
        }
        Ok(files)
    }

    /// Takes the copy of the save of `game` back from the open app of `lent`, and refuses
    /// what it proposes for the game until it is opened again.
    pub fn take_back(&self, lent: &Path, game: &GameId) -> Result<()> {
        let _saves = lock(&self.saves_lock);
        match fs::remove_file(lent_save(lent, game)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }

    /// Puts in place the saves that the open app of `lent` proposes, all of them or none, and
    /// makes them the copies it sees. Saves that are already in place are kept, so that a
    /// proposal can be taken again. None of the games is open.
    pub fn put_proposed_saves(
        &self,
        app: &GameId,
        profile: &ProfileId,
        lent: &Path,
        proposed: &[(GameId, Vec<u8>)],
    ) -> Result<(), Refusal> {
        let _saves = lock(&self.saves_lock);
        self.complete_exchanges();
        let given = self.given_games(app, profile).map_err(failed)?;
        let mut seen = Vec::new();
        let mut games = HashSet::new();
        for (game, save) in proposed {
            if !games.insert(game) {
                return Err(failed(io::Error::other("a game is proposed twice")));
            }
            if !given.contains(game) {
                return Err(Refusal::Access);
            }
            match fs::read(lent_save(lent, game)) {
                Ok(copy) => seen.push((game, copy, save)),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(Refusal::Access);
                }
                Err(error) => return Err(failed(error)),
            }
        }
        if seen.iter().any(|(_, copy, save)| copy.len() != save.len()) {
            return Err(Refusal::Size);
        }
        let session = session_of(lent).map_err(failed)?;
        let mut changes = Vec::new();
        for (game, copy, save) in &seen {
            let Saved::Memory(mut content) = self.saved(profile, game).map_err(failed)? else {
                return Err(Refusal::Changed);
            };
            let present = save_ram(&content);
            if present == save.as_slice() {
                continue;
            }
            if present != copy.as_slice() {
                return Err(Refusal::Changed);
            }
            content.update(Medium::SaveRam, save);
            changes.push(Change {
                game: **game,
                from: self.save_dir(profile, game),
                content,
                is_kept: !self.has_kept(profile, game, &session).map_err(failed)?,
            });
        }
        let title = self.known_title(app).map_err(failed)?.unwrap_or_default();
        let cause = Cause {
            by: ReplacedBy::App { title },
            session,
        };
        self.exchange_saves(profile, &cause, &changes)?;
        for (game, copy, save) in seen {
            if copy != *save
                && let Err(error) = renew(lent, game, save)
            {
                // What it proposes for the game next is then refused.
                error!(%game, %error, "an app does not see the save it wrote");
            }
        }
        Ok(())
    }

    fn works_with_saves(&self, app: &GameId) -> Result<bool> {
        let recipe = self.game(app)?.and_then(|app| self.recipe(&app));
        Ok(recipe.is_some_and(|recipe| recipe.game_saves.is_some()))
    }

    /// The games that `profile` gave to `app`.
    fn given_games(&self, app: &GameId, profile: &ProfileId) -> Result<HashSet<GameId>> {
        let db = self.db();
        let mut statement =
            db.prepare("SELECT game FROM given_games WHERE profile = ?1 AND app = ?2")?;
        let rows = statement.query_map([profile.to_string(), app.to_string()], |row| {
            decoded(row.get::<_, String>(0))
        })?;
        let mut games = HashSet::new();
        for row in rows {
            games.extend(row?.and_then(|game| game.parse::<GameId>().ok()));
        }
        Ok(games)
    }

    fn games_by_title(&self, systems: &[SystemId]) -> Result<Vec<Game>> {
        let mut games = self.games()?;
        games.retain(|game| systems.contains(&game.system));
        games.sort_by_cached_key(|game| (game.title.to_lowercase(), game.id));
        Ok(games)
    }

    /// Reads the save of a game. The caller holds `saves_lock`.
    fn saved(&self, profile: &ProfileId, game: &GameId) -> io::Result<Saved> {
        if self.awaits_exchange(profile, game)? {
            return Ok(Saved::Unsettled);
        }
        Ok(match container::read(&self.save_dir(profile, game)) {
            Slots::Whole(content) if content.get(Medium::SaveRam).is_some() => {
                Saved::Memory(content)
            }
            Slots::Whole(_) | Slots::Empty => Saved::Nothing,
            Slots::Unsettled => Saved::Unsettled,
        })
    }
}

fn save_ram(content: &Snapshot) -> &[u8] {
    content.get(Medium::SaveRam).unwrap_or_default()
}

/// The copy of a save that an app sees.
fn lent_save(lent: &Path, game: &GameId) -> PathBuf {
    lent.join(GAMES).join(game.to_string()).join(SAVE)
}

fn session_of(lent: &Path) -> io::Result<String> {
    let session = read_whole(&lent.join(SESSION), SESSION_LIMIT)?;
    String::from_utf8(session).map_err(io::Error::other)
}

/// Replaces the copy of a save that an app sees, in one step.
fn renew(lent: &Path, game: &GameId, save: &[u8]) -> io::Result<()> {
    let new = lent.join("save.new");
    match fs::remove_file(&new) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    write_new(&new, save)?;
    fs::rename(new, lent_save(lent, game))
}

/// The files of a game: a directory, or its only file. `None` when they are away.
fn files_to_bind(game: &Game) -> Option<PathBuf> {
    let files = game.files.as_ref()?;
    let path = files.content_dir.as_ref().unwrap_or(&files.content);
    path.exists().then(|| path.clone())
}
