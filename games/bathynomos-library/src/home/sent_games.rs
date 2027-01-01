//! The games that a player sends from a console to another
//! ([ADR 0104](../../../../docs/adr/0104-what-a-console-keeps-of-its-home.md#games)): those
//! that friends may get from here, in the table `given_games`, and who sent those that are to
//! come, in `sent_games`, beside the wish for each.

use std::collections::{BTreeMap, BTreeSet};

use bathynomos_games::GameId;
use bathynomos_peer::{GameKey, ListedGame, PublicKey};
use rusqlite::{OptionalExtension as _, params};
use tracing::error;

use super::games::{MAX_WANTED, is_listable};
use crate::library::{Library, Result, decoded};
use crate::title;

/// A game that another console sends, with a title that can be shown; `None` for what no
/// console says of a game.
pub fn shown_game(mut game: ListedGame) -> Option<ListedGame> {
    if !is_listable(&game) {
        return None;
    }
    game.title = title::sanitize(&game.title);
    Some(game)
}

impl Library {
    /// A game as another console is told of it when the player sends it there, with the size
    /// of all its files; `None` when it cannot leave this console, or when its files were not
    /// read yet.
    pub fn game_to_send(&self, game: &GameId) -> Result<Option<ListedGame>> {
        let Some(game) = self.game(game)? else {
            return Ok(None);
        };
        let Some(listed) = self.listed(&game)? else {
            return Ok(None);
        };
        let offer = self.offer_game(&listed.key)?;
        Ok(offer.map(|(offer, _)| ListedGame {
            size: offer.contents.size(),
            ..offer.listed
        }))
    }

    /// The same, once its files are read if they were not. That takes minutes for a large
    /// game.
    pub fn read_game_to_send(&self, game: &GameId) -> Result<Option<ListedGame>> {
        if let Some(game) = self.game(game)? {
            self.read_game(&game)?;
        }
        self.game_to_send(game)
    }

    /// Whether a game has files that can never leave this console, as opposed to one that
    /// could not be read.
    pub fn stays_here(&self, game: &GameId) -> Result<bool> {
        match self.game(game)? {
            Some(game) if game.can_leave() => self.was_read_as_staying(&game),
            game => Ok(game.is_some()),
        }
    }

    /// Asks for a game that the player accepted from the console `from`. False when too many
    /// are asked for.
    pub fn accept_game(&self, game: &ListedGame, from: &PublicKey) -> Result<bool> {
        let wanted = self.wanted_games()?;
        if !wanted.contains(&game.key) && wanted.len() >= MAX_WANTED {
            return Ok(false);
        }
        let (id, version) = (game.key.game.to_string(), game.key.version.to_string());
        let mut db = self.db();
        let transaction = db.transaction()?;
        transaction.execute(
            "INSERT INTO wanted_games (game, version, title) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
            [&id, &version, &game.title],
        )?;
        transaction.execute(
            "INSERT OR REPLACE INTO sent_games (game, version, sender, size)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                id,
                version,
                from.to_string(),
                i64::try_from(game.size).unwrap_or(i64::MAX)
            ],
        )?;
        transaction.commit()?;
        Ok(true)
    }

    /// The console that sent a game which is to come, and the size that the player accepted;
    /// `None` for one that the player found here.
    pub fn sender_of(&self, game: &GameKey) -> Result<Option<(PublicKey, u64)>> {
        let sent = self
            .db()
            .query_row(
                "SELECT sender, size FROM sent_games WHERE game = ?1 AND version = ?2",
                [game.game.to_string(), game.version.to_string()],
                |row| {
                    let sender = decoded(row.get::<_, String>(0))?;
                    let sender = sender.and_then(|sender| sender.parse().ok());
                    let size = decoded(row.get::<_, i64>(1))?;
                    Ok(sender.zip(size.and_then(|size| u64::try_from(size).ok())))
                },
            )
            .optional()?;
        Ok(sent.flatten())
    }

    /// Lets the console of a friend get a game that the player sent to it.
    pub fn give_game(&self, friend: &PublicKey, game: &GameKey) -> Result<()> {
        self.db().execute(
            "INSERT INTO given_games (friend, game, version) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
            [
                friend.to_string(),
                game.game.to_string(),
                game.version.to_string(),
            ],
        )?;
        Ok(())
    }

    /// The games that the consoles of friends may get from here.
    pub fn given_games(&self) -> Result<BTreeMap<PublicKey, BTreeSet<GameKey>>> {
        let db = self.db();
        let mut statement = db.prepare("SELECT friend, game, version FROM given_games")?;
        let rows = statement.query_map([], |row| {
            let column =
                |index| decoded(row.get::<_, String>(index)).map(Option::unwrap_or_default);
            Ok((column(0)?, column(1)?, column(2)?))
        })?;
        let mut given = BTreeMap::<_, BTreeSet<_>>::new();
        for row in rows {
            let (friend, game, version) = row?;
            if let (Ok(friend), Ok(game), Ok(version)) =
                (friend.parse(), game.parse(), version.parse())
            {
                given
                    .entry(friend)
                    .or_default()
                    .insert(GameKey { game, version });
            }
        }
        Ok(given)
    }

    /// Forgets the games given to the consoles that are no friend's any more, such as one that
    /// joined the home. They get none of them whether this is done or not, so a failure waits
    /// for the next change of the devices.
    pub(super) fn forget_games_given_to_former_friends(&self) {
        let forgotten = self.given_games().and_then(|given| {
            for console in given.keys() {
                if !self.is_friend(console)? {
                    self.db().execute(
                        "DELETE FROM given_games WHERE friend = ?1",
                        [console.to_string()],
                    )?;
                }
            }
            Ok(())
        });
        if let Err(error) = forgotten {
            error!(%error, "the games given to a former friend stay noted for now");
        }
    }

    /// Forgets the games that a friend may get, and those that it sent.
    pub(super) fn forget_games_of(&self, friend: &PublicKey) -> Result<()> {
        let mut db = self.db();
        let transaction = db.transaction()?;
        let friend = friend.to_string();
        transaction.execute("DELETE FROM given_games WHERE friend = ?1", [&friend])?;
        transaction.execute("DELETE FROM sent_games WHERE sender = ?1", [&friend])?;
        transaction.commit()?;
        Ok(())
    }

    /// Whether `from` may give `game`: a console of the home gives any, and that of a friend
    /// only what the player accepted from it.
    pub(super) fn may_give(&self, from: &PublicKey, game: &GameKey) -> Result<bool> {
        if self.may_give_games(from)? {
            return Ok(true);
        }
        if !self.is_friend(from)? {
            return Ok(false);
        }
        let sent = self.sender_of(game)?;
        Ok(sent.is_some_and(|(sender, _)| sender == *from))
    }
}
