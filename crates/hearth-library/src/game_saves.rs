//! The saves that the player gives to apps
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md)).

use std::collections::HashSet;
use std::io;

use hearth_games::{GameId, ProfileId, SystemId};
use hearth_save::container::{self, Medium, Slots};
use rusqlite::params;

use crate::library::{Error, Game, IN_LIBRARY, Library, Result, decoded, lock};

/// A game that the player can give to an app.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct OfferedGame {
    pub game: GameId,
    pub given: bool,
    /// Whether its save can be read whole. One that cannot waits for the next start of the
    /// game, and no app gets it.
    pub readable: bool,
}

/// What the save directory of a game tells.
enum Saved {
    Nothing,
    Memory,
    Unsettled,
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
                Saved::Memory => true,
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
            Slots::Whole(content) if content.get(Medium::SaveRam).is_some() => Saved::Memory,
            Slots::Whole(_) | Slots::Empty => Saved::Nothing,
            Slots::Unsettled => Saved::Unsettled,
        })
    }
}
