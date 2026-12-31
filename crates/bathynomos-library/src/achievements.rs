//! The record of achievements: the lists of the games, the accounts of the profiles, and what
//! each profile unlocked ([ADR 0090](../../../docs/adr/0090-achievements.md)).
//!
//! Every source of achievements has its lists, its accounts and its ids there. RetroAchievements
//! is the one that this module fills. A list is kept by the key that its source knows a game
//! by, so that two versions of a game with the same one share it: for RetroAchievements, a
//! digest. An unlock belongs to a profile and to the account it was made with: what is read is
//! always that of the accounts the profile is signed in with, and a profile without one has no
//! achievements. What a source says is bounded and cleaned before it is kept.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::time::{Duration, SystemTime};

use bathynomos_achievements::talk::{self, SignedIn};
use bathynomos_achievements::watch::{Session, WatchList, Watched};
use bathynomos_games::{GameId, ProfileId};
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use rusqlite::{Connection, OptionalExtension, Row, Statement, named_params, params};
use tracing::warn;

use crate::library::{
    Error, Game, IN_LIBRARY, Library, Result, decoded, from_unix_seconds, unix_seconds,
};
use crate::title::{sanitize, sanitize_text};

/// The source whose digests, conditions and conversations are here.
const RETRO_ACHIEVEMENTS: &str = "retroachievements";

/// Achievements kept of a list at most.
const ACHIEVEMENT_LIMIT: usize = 2_000;

/// Longest description kept, in characters.
const DESCRIPTION_LIMIT: usize = 500;

/// Longest condition kept, in bytes. A longer one is never cut: its achievement is shown, and
/// not watched.
const CONDITION_LIMIT: usize = 64 * 1024;

/// Conditions kept of a list at most, in bytes. The achievements after them are shown, and not
/// watched.
const CONDITIONS_LIMIT: usize = 4 * 1024 * 1024;

/// Longest digest, name of a picture and user of an account in bytes, and longest name shown of
/// an account in characters.
const NAME_LIMIT: usize = 64;

/// Longest token, in bytes.
const TOKEN_LIMIT: usize = 1024;

/// The account of a profile.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AchievementAccount {
    /// The name that tells it from another account.
    pub user: String,
    /// The name to show.
    pub name: String,
    /// What to talk to the service with. None once the service refused it: the player has to
    /// sign in again.
    pub access: Option<talk::Account>,
}

/// An achievement of a game, as a profile has it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Achievement {
    /// Where it comes from.
    pub source: String,
    /// Its own among those of its source.
    pub id: String,
    /// Its place in the order of its source, from 0.
    pub position: u32,
    pub title: String,
    pub description: String,
    /// The name of its picture, which is a plain file name.
    pub picture: Option<String>,
    pub state: AchievementState,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AchievementState {
    Locked(Option<AchievementProgress>),
    /// When, by the console's clock; None for one unlocked on another machine.
    Unlocked(Option<SystemTime>),
}

/// How far a player is in an achievement that counts something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct AchievementProgress {
    pub value: u32,
    pub target: u32,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub struct AchievementCount {
    pub unlocked: u32,
    pub total: u32,
}

impl AchievementCount {
    pub fn of(achievements: &[Achievement]) -> Self {
        let is_unlocked = |it: &&Achievement| matches!(it.state, AchievementState::Unlocked(_));
        let unlocked = achievements.iter().filter(is_unlocked).count();
        Self {
            unlocked: u32::try_from(unlocked).unwrap_or(u32::MAX),
            total: u32::try_from(achievements.len()).unwrap_or(u32::MAX),
        }
    }
}

impl Library {
    /// The account of a profile, if it has one.
    pub fn achievement_account(&self, profile: &ProfileId) -> Result<Option<AchievementAccount>> {
        account(&self.db(), profile)
    }

    /// Signs a profile in. Every list is to be fetched again; with another account than
    /// before, the profile has none until then. False when the console has no such profile.
    pub fn sign_in_achievements(&self, profile: &ProfileId, account: &SignedIn) -> Result<bool> {
        let SignedIn { user, name, token } = account;
        if !is_line(user, NAME_LIMIT) || !is_line(token, TOKEN_LIMIT) {
            return Err(Error::InvalidAccount);
        }
        let name = match sanitize_text(name, NAME_LIMIT) {
            name if name.is_empty() => user.clone(),
            name => name,
        };
        let mut db = self.db();
        let transaction = db.transaction()?;
        let id = profile.to_string();
        if signed_in_user(&transaction, profile)?.as_ref() == Some(user) {
            transaction.execute(
                "UPDATE achievement_lists SET fetched = NULL WHERE profile = ?1 AND source = ?2",
                [id.as_str(), RETRO_ACHIEVEMENTS],
            )?;
        } else {
            delete_lists(&transaction, &id)?;
        }
        let written = transaction.execute(
            "INSERT INTO achievement_accounts (profile, source, user, name, token)
             SELECT id, ?2, ?3, ?4, ?5 FROM profiles WHERE id = ?1 AND removed = 0
             ON CONFLICT DO UPDATE SET user = ?3, name = ?4, token = ?5",
            params![id, RETRO_ACHIEVEMENTS, user, name, token],
        )?;
        transaction.commit()?;
        Ok(written == 1)
    }

    /// Signs a profile out. Its unlocks stay, and wait for the same account. False when it
    /// has no account.
    pub fn sign_out_achievements(&self, profile: &ProfileId) -> Result<bool> {
        let mut db = self.db();
        let transaction = db.transaction()?;
        let deleted = delete_account(&transaction, profile)?;
        transaction.commit()?;
        Ok(deleted)
    }

    /// Records that the service refused `access`, which the profile then has to replace by
    /// signing in again. False when the profile no longer uses it.
    pub fn refuse_achievement_access(
        &self,
        profile: &ProfileId,
        access: &talk::Account,
    ) -> Result<bool> {
        let talk::Account::Token { user, token } = access else {
            return Ok(false);
        };
        let changed = self.db().execute(
            "UPDATE achievement_accounts SET token = NULL
             WHERE profile = ?1 AND source = ?2 AND user = ?3 AND token = ?4",
            params![profile.to_string(), RETRO_ACHIEVEMENTS, user, token],
        )?;
        Ok(changed == 1)
    }

    /// The games whose digest was not computed yet, or whose files changed since, but for
    /// those of a drive that is away.
    pub fn games_without_achievement_digest(&self) -> Result<Vec<Game>> {
        let mut games = self.games_where(&format!(
            "id NOT IN (SELECT game FROM achievement_games WHERE source = '{RETRO_ACHIEVEMENTS}')"
        ))?;
        games.retain(|game| game.files.is_some());
        Ok(games)
    }

    /// Records the digest by which the service knows a game, None when it can have none.
    /// False when the library never had the game.
    pub fn set_achievement_digest(&self, game: &GameId, digest: Option<&str>) -> Result<bool> {
        if digest.is_some_and(|digest| !is_digest(digest)) {
            return Err(Error::InvalidDigest);
        }
        let written = self.db().execute(
            "INSERT INTO achievement_games (game, source, key)
             SELECT id, ?2, ?3 FROM games WHERE id = ?1
             ON CONFLICT DO UPDATE SET key = excluded.key",
            params![game.to_string(), RETRO_ACHIEVEMENTS, digest],
        )?;
        Ok(written == 1)
    }

    /// The digest by which the service knows a game; None when it can have none, or when it
    /// was not computed yet.
    pub fn achievement_digest(&self, game: &GameId) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT key FROM achievement_games WHERE game = ?1 AND source = ?2",
                [&game.to_string(), RETRO_ACHIEVEMENTS],
                |row| decoded(row.get(0)),
            )
            .optional()?
            .flatten()
            .flatten())
    }

    /// The digests of the games of the library whose list a profile has to ask for: those it
    /// never got, then those of the games it played since it got them, more than `max_age`
    /// before `now`, and those it got after `now`, which a clock set back leaves. The games
    /// last played or added come first in both. Empty for a
    /// profile without an account.
    pub fn achievement_lists_to_fetch(
        &self,
        profile: &ProfileId,
        now: SystemTime,
        max_age: Duration,
    ) -> Result<Vec<String>> {
        let now = unix_seconds(now);
        let max_age = i64::try_from(max_age.as_secs()).unwrap_or(i64::MAX);
        let db = self.db();
        if signed_in_user(&db, profile)?.is_none() {
            return Ok(Vec::new());
        }
        let mut statement = db.prepare(&format!(
            "SELECT known.key
             FROM achievement_games AS known
             JOIN games ON games.id = known.game
             LEFT JOIN plays ON plays.profile = :profile AND plays.game = known.game
             LEFT JOIN achievement_lists AS list
                 ON list.profile = :profile AND list.source = known.source
                     AND list.key = known.key
             WHERE known.source = :source AND known.key IS NOT NULL AND {IN_LIBRARY}
                 AND (fetched IS NULL OR fetched > :now
                     OR (fetched < :before AND last_played >= fetched))
             GROUP BY known.key
             ORDER BY fetched IS NOT NULL, {LAST_USED} DESC, known.key"
        ))?;
        strings(
            &mut statement,
            named_params! {
                ":profile": profile.to_string(),
                ":source": RETRO_ACHIEVEMENTS,
                ":before": now.saturating_sub(max_age),
                ":now": now,
            },
        )
    }

    /// Keeps what the service answered at `now` for a game, asked for with the account
    /// `user`: its list takes the place of the last one, and what the account unlocked on
    /// other machines joins what the profile did here. An unlock is never taken back, even
    /// that of an achievement that left the list, which shows again if it returns.
    ///
    /// False, and nothing changes, when the profile no longer has that account or no game
    /// has that digest.
    pub fn store_achievements(
        &self,
        profile: &ProfileId,
        user: &str,
        game: &talk::Game,
        now: SystemTime,
    ) -> Result<bool> {
        let mut db = self.db();
        let transaction = db.transaction()?;
        let is_known: bool = transaction.query_row(
            "SELECT EXISTS (SELECT 1 FROM achievement_games WHERE source = ?1 AND key = ?2)",
            [RETRO_ACHIEVEMENTS, &game.digest],
            |row| row.get(0),
        )?;
        if !is_known || signed_in_user(&transaction, profile)?.as_deref() != Some(user) {
            return Ok(false);
        }
        replace_list(&transaction, game)?;
        let id = profile.to_string();
        transaction.execute(
            "INSERT INTO achievement_lists (profile, source, key, fetched) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT DO UPDATE SET fetched = excluded.fetched",
            params![id, RETRO_ACHIEVEMENTS, game.digest, unix_seconds(now)],
        )?;
        {
            let mut unlock = transaction.prepare(
                "INSERT INTO achievement_unlocks (profile, source, user, achievement, key)
                 SELECT ?1, source, ?3, id, key FROM achievements
                 WHERE source = ?2 AND key = ?4 AND id = ?5
                 ON CONFLICT DO UPDATE SET waiting = 0",
            )?;
            for achievement in game.unlocked.iter().collect::<HashSet<_>>() {
                unlock.execute(params![
                    id,
                    RETRO_ACHIEVEMENTS,
                    user,
                    game.digest,
                    achievement.to_string()
                ])?;
            }
        }
        transaction.commit()?;
        Ok(true)
    }

    /// What the engine of a game has to watch for a profile, the achievements it has not
    /// unlocked, and what to record its unlocks with. None when there is nothing to watch, or
    /// when achievements are off for it.
    pub fn achievements_to_watch(
        &self,
        profile: &ProfileId,
        game: &GameId,
    ) -> Result<Option<(Session, WatchList)>> {
        let db = self.db();
        let kept = db
            .query_row(
                "SELECT account.user, known.key, conditions
                 FROM achievement_accounts AS account
                 JOIN profiles
                     ON profiles.id = account.profile AND removed = 0 AND shows_achievements <> 0
                 JOIN achievement_games AS known ON known.source = account.source
                 JOIN achievement_lists AS list
                     ON list.profile = account.profile AND list.source = known.source
                         AND list.key = known.key
                 JOIN achievement_conditions ON digest = known.key
                 WHERE account.profile = ?1 AND account.source = ?2 AND known.game = ?3",
                [&profile.to_string(), RETRO_ACHIEVEMENTS, &game.to_string()],
                |row| {
                    let session = Session {
                        user: row.get(0)?,
                        digest: row.get(1)?,
                    };
                    Ok((session, row.get::<_, Vec<u8>>(2)?))
                },
            )
            .optional()?;
        let Some((session, packed)) = kept else {
            return Ok(None);
        };
        let mut list = match unpacked(&packed) {
            Ok(list) => list,
            Err(error) => {
                warn!(digest = session.digest, %error, "conditions that cannot be read");
                return Ok(None);
            }
        };
        let mut statement = db.prepare(
            "SELECT CAST(achievement AS INTEGER) FROM achievement_unlocks
             WHERE profile = ?1 AND source = ?2 AND user = ?3",
        )?;
        let unlocked: Vec<u32> = rows(
            &mut statement,
            [
                &profile.to_string(),
                RETRO_ACHIEVEMENTS,
                session.user.as_str(),
            ],
            |row| row.get(0),
        )?;
        let unlocked: HashSet<_> = unlocked.into_iter().collect();
        list.achievements
            .retain(|watched| !unlocked.contains(&watched.id));
        Ok((!list.achievements.is_empty()).then_some((session, list)))
    }

    /// Records what a profile unlocked in a game that was started with `session`: the ids
    /// and the times that `Unlocked` of `org.bathynomos.Game1` gives. Returns those that were
    /// not recorded yet, to tell the player: none once the profile left the account, and
    /// none that the list no longer has. Nothing is recorded while achievements are off for it.
    pub fn record_unlocks(
        &self,
        profile: &ProfileId,
        session: &Session,
        unlocked: &[(u32, u64)],
    ) -> Result<Vec<Achievement>> {
        let Session { user, digest } = session;
        let mut db = self.db();
        let transaction = db.transaction()?;
        let id = profile.to_string();
        let mut new = HashSet::new();
        {
            let mut unlock = transaction.prepare(
                "INSERT INTO achievement_unlocks
                     (profile, source, user, achievement, key, at, waiting)
                 SELECT id, ?2, ?3, ?4, ?5, ?6, 1 FROM profiles
                 WHERE id = ?1 AND removed = 0 AND shows_achievements <> 0
                 ON CONFLICT DO NOTHING",
            )?;
            for (achievement, at) in unlocked {
                let at = i64::try_from(*at).unwrap_or(i64::MAX);
                let achievement = achievement.to_string();
                let written = unlock.execute(params![
                    id,
                    RETRO_ACHIEVEMENTS,
                    user,
                    achievement,
                    digest,
                    at
                ])?;
                if written == 1 {
                    new.insert(achievement);
                }
            }
        }
        let mut achievements = Vec::new();
        if !new.is_empty() {
            achievements = shown(
                &transaction,
                "account.profile = ?1 AND account.source = ?2 AND account.user = ?3
                     AND list.key = ?4",
                [&id, RETRO_ACHIEVEMENTS, user, digest],
            )?;
            achievements.retain(|achievement| new.contains(&achievement.id));
        }
        transaction.commit()?;
        Ok(achievements)
    }

    /// Records how far a profile is in a game that was started with `session`: the ids,
    /// counts and targets that `Progress` of `org.bathynomos.Game1` gives. An achievement that
    /// is not among them keeps its progress: a game that has not loaded its save yet counts
    /// nothing. Nothing is recorded while achievements are off for the profile.
    pub fn record_achievement_progress(
        &self,
        profile: &ProfileId,
        session: &Session,
        progress: &[(u32, u32, u32)],
    ) -> Result<()> {
        let mut db = self.db();
        let transaction = db.transaction()?;
        {
            let mut write = transaction.prepare(
                "INSERT INTO achievement_progress
                     (profile, source, user, achievement, value, target)
                 SELECT id, ?2, ?3, ?4, ?5, ?6 FROM profiles
                 WHERE id = ?1 AND removed = 0 AND shows_achievements <> 0
                 ON CONFLICT DO UPDATE SET value = excluded.value, target = excluded.target",
            )?;
            for (achievement, value, target) in progress {
                write.execute(params![
                    profile.to_string(),
                    RETRO_ACHIEVEMENTS,
                    session.user,
                    achievement.to_string(),
                    value.min(target),
                    target
                ])?;
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// What a profile unlocked with its account and the service does not have, in the
    /// order it was recorded, whatever the clock said.
    pub fn unlocks_to_send(&self, profile: &ProfileId) -> Result<Vec<talk::Unlock>> {
        let db = self.db();
        let Some(user) = signed_in_user(&db, profile)? else {
            return Ok(Vec::new());
        };
        let mut statement = db.prepare(
            "SELECT CAST(achievement AS INTEGER), key, at FROM achievement_unlocks
             WHERE profile = ?1 AND source = ?2 AND user = ?3 AND waiting <> 0 ORDER BY rowid",
        )?;
        rows(
            &mut statement,
            params![profile.to_string(), RETRO_ACHIEVEMENTS, user],
            |row| {
                Ok(talk::Unlock {
                    achievement: row.get(0)?,
                    game: row.get(1)?,
                    at: row.get::<_, i64>(2)?.try_into().unwrap_or(0),
                })
            },
        )
    }

    /// Records that nothing is left to send of an unlock made with the account `user`: the
    /// service has it, or will never take it. The profile keeps it either way.
    pub fn unlock_sent(&self, profile: &ProfileId, user: &str, achievement: u32) -> Result<()> {
        self.db().execute(
            "UPDATE achievement_unlocks SET waiting = 0
             WHERE profile = ?1 AND source = ?2 AND user = ?3 AND achievement = ?4",
            params![
                profile.to_string(),
                RETRO_ACHIEVEMENTS,
                user,
                achievement.to_string()
            ],
        )?;
        Ok(())
    }

    /// The names of the pictures that the lists of a profile need for the games of the
    /// library and that `dir` does not hold as `<name>.png`, those of the games last played
    /// or added first.
    pub fn missing_achievement_pictures(
        &self,
        profile: &ProfileId,
        dir: &Path,
    ) -> Result<Vec<String>> {
        let present = names_in(dir)?;
        let db = self.db();
        let mut statement = db.prepare(&format!(
            "SELECT picture
             FROM achievement_accounts AS account
             JOIN achievement_lists AS list
                 ON list.profile = account.profile AND list.source = account.source
             JOIN achievement_games AS known
                 ON known.source = list.source AND known.key = list.key
             JOIN games ON games.id = known.game
             JOIN achievements
                 ON achievements.source = known.source AND achievements.key = known.key
             LEFT JOIN plays ON plays.profile = account.profile AND plays.game = known.game
             WHERE account.profile = ?1 AND account.source = ?2 AND picture IS NOT NULL AND {IN_LIBRARY}
             GROUP BY picture
             ORDER BY {LAST_USED} DESC, known.key, position"
        ))?;
        let mut pictures = strings(&mut statement, [&profile.to_string(), RETRO_ACHIEVEMENTS])?;
        pictures.retain(|name| !present.contains(&format!("{name}.png")));
        Ok(pictures)
    }

    /// The achievements of a game as a profile has them, in the order of their source. Empty
    /// for a profile without an account.
    pub fn achievements(&self, profile: &ProfileId, game: &GameId) -> Result<Vec<Achievement>> {
        shown(
            &self.db(),
            "account.profile = ?1 AND (list.source, list.key) IN (
                 SELECT source, key FROM achievement_games WHERE game = ?2)",
            [profile.to_string(), game.to_string()],
        )
    }

    /// How many achievements each game of the library has, and how many of them a profile
    /// unlocked, the last played first. A game without any is left out.
    pub fn achievement_counts(
        &self,
        profile: &ProfileId,
    ) -> Result<Vec<(GameId, AchievementCount)>> {
        let db = self.db();
        let mut statement = db.prepare(&format!(
            "SELECT COUNT(done.achievement), COUNT(*), known.game
             FROM achievement_accounts AS account
             JOIN achievement_lists AS list
                 ON list.profile = account.profile AND list.source = account.source
             JOIN achievement_games AS known
                 ON known.source = list.source AND known.key = list.key
             JOIN games ON games.id = known.game
             JOIN achievements
                 ON achievements.source = known.source AND achievements.key = known.key
             LEFT JOIN achievement_unlocks AS done
                 ON done.profile = account.profile AND done.source = account.source
                     AND done.user = account.user AND done.achievement = achievements.id
             LEFT JOIN plays ON plays.profile = account.profile AND plays.game = known.game
             WHERE account.profile = ?1 AND {IN_LIBRARY}
             GROUP BY known.game
             ORDER BY {LAST_USED} DESC, known.game"
        ))?;
        let counts = rows(&mut statement, [profile.to_string()], |row| {
            Ok((row.get::<_, String>(2)?, count_of_row(row)?))
        })?;
        Ok(counts
            .into_iter()
            .filter_map(|(game, count)| Some((game.parse().ok()?, count)))
            .collect())
    }

    /// The last achievements that a profile unlocked in the games of the library, the last one
    /// first, and those of an unknown date at the end: at most `of_each` for each game.
    pub fn latest_unlocks(
        &self,
        profile: &ProfileId,
        of_each: usize,
    ) -> Result<Vec<(GameId, Achievement)>> {
        let db = self.db();
        // The cross join keeps the order: a game leads to its achievements, then to its unlocks.
        let mut statement = db.prepare(&format!(
            "SELECT * FROM (
                 SELECT known.game, achievements.source, achievements.id, position,
                     achievements.title, description, picture, 1 AS is_unlocked, at,
                     NULL AS value, NULL AS target,
                     ROW_NUMBER() OVER (
                         PARTITION BY known.game ORDER BY at DESC, position) AS place
                 FROM achievement_accounts AS account
                 JOIN achievement_lists AS list
                     ON list.profile = account.profile AND list.source = account.source
                 JOIN achievement_games AS known
                     ON known.source = list.source AND known.key = list.key
                 JOIN games ON games.id = known.game
                 JOIN achievements
                     ON achievements.source = known.source AND achievements.key = known.key
                 CROSS JOIN achievement_unlocks AS done
                     ON done.profile = account.profile AND done.source = account.source
                         AND done.user = account.user AND done.achievement = achievements.id
                 WHERE account.profile = ?1 AND {IN_LIBRARY})
             WHERE place <= ?2
             ORDER BY at DESC, game, place"
        ))?;
        let unlocks = rows(
            &mut statement,
            params![
                profile.to_string(),
                i64::try_from(of_each).unwrap_or(i64::MAX)
            ],
            |row| Ok((row.get::<_, String>("game")?, achievement_of_row(row)?)),
        )?;
        Ok(unlocks
            .into_iter()
            .filter_map(|(game, achievement)| Some((game.parse().ok()?, achievement)))
            .collect())
    }

    /// How many achievements all the games of a profile have, and how many of them it
    /// unlocked. A game removed from the library counts if the profile unlocked something in
    /// it, and an achievement that several games share counts once.
    pub fn profile_achievement_count(&self, profile: &ProfileId) -> Result<AchievementCount> {
        Ok(self.db().query_row(
            &format!(
                "WITH accounts AS (
                     SELECT source, user FROM achievement_accounts WHERE profile = :profile),
                 counted AS (
                     SELECT source, key FROM achievement_lists WHERE profile = :profile
                     INTERSECT SELECT * FROM (
                         SELECT source, key FROM achievement_games JOIN games ON id = game
                         WHERE {IN_LIBRARY}
                         UNION SELECT source, key
                         FROM accounts JOIN achievement_unlocks USING (source, user)
                         WHERE profile = :profile))
                 SELECT COUNT(achievement), COUNT(*)
                 FROM (SELECT DISTINCT source, id FROM achievements
                       JOIN counted USING (source, key))
                 JOIN accounts USING (source)
                 LEFT JOIN achievement_unlocks AS done
                     ON done.profile = :profile AND done.source = accounts.source
                         AND done.user = accounts.user AND achievement = id"
            ),
            named_params! { ":profile": profile.to_string() },
            count_of_row,
        )?)
    }
}

/// The tables with rows of a profile.
const PROFILE_TABLES: [&str; 4] = [
    "achievement_accounts",
    "achievement_lists",
    "achievement_unlocks",
    "achievement_progress",
];

/// When the games of a group were last played or added.
const LAST_USED: &str = "MAX(MAX(added, IFNULL(last_played, 0)))";

/// Deletes all that is recorded of a profile.
pub(crate) fn delete_profile(db: &Connection, profile: &ProfileId) -> rusqlite::Result<()> {
    for table in PROFILE_TABLES {
        db.execute(
            &format!("DELETE FROM {table} WHERE profile = ?1"),
            [profile.to_string()],
        )?;
    }
    delete_unused_conditions(db)
}

/// Gives all that is recorded of the profile `from` to `to`.
pub(crate) fn move_profile(db: &Connection, from: &str, to: &str) -> rusqlite::Result<()> {
    for table in PROFILE_TABLES {
        db.execute(
            &format!("UPDATE {table} SET profile = ?2 WHERE profile = ?1"),
            [from, to],
        )?;
    }
    Ok(())
}

/// Deletes the account of a profile, and which lists it got. False when it had no account.
fn delete_account(db: &Connection, profile: &ProfileId) -> rusqlite::Result<bool> {
    let id = profile.to_string();
    let deleted = db.execute(
        "DELETE FROM achievement_accounts WHERE profile = ?1 AND source = ?2",
        [&id, RETRO_ACHIEVEMENTS],
    )?;
    delete_lists(db, &id)?;
    delete_unused_conditions(db)?;
    Ok(deleted == 1)
}

/// Forgets which lists the account of a profile got.
fn delete_lists(db: &Connection, profile: &str) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM achievement_lists WHERE profile = ?1 AND source = ?2",
        [profile, RETRO_ACHIEVEMENTS],
    )?;
    Ok(())
}

/// Deletes the conditions once no profile has an account: the service gives them to a player
/// who is signed in.
fn delete_unused_conditions(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM achievement_conditions
         WHERE NOT EXISTS (SELECT 1 FROM achievement_accounts WHERE source = ?1)",
        [RETRO_ACHIEVEMENTS],
    )?;
    Ok(())
}

fn account(db: &Connection, profile: &ProfileId) -> Result<Option<AchievementAccount>> {
    Ok(db
        .query_row(
            "SELECT user, achievement_accounts.name, token
             FROM achievement_accounts JOIN profiles ON id = profile
             WHERE profile = ?1 AND source = ?2 AND removed = 0",
            [&profile.to_string(), RETRO_ACHIEVEMENTS],
            |row| {
                decoded(row.get::<_, String>(0).and_then(|user| {
                    let token = decoded(row.get::<_, Option<String>>(2))?.flatten();
                    Ok(AchievementAccount {
                        name: decoded(row.get(1))?.unwrap_or_else(|| user.clone()),
                        access: token.map(|token| talk::Account::Token {
                            user: user.clone(),
                            token,
                        }),
                        user,
                    })
                }))
            },
        )
        .optional()?
        .flatten())
}

/// The account a profile is signed in with, its token refused or not.
fn signed_in_user(db: &Connection, profile: &ProfileId) -> Result<Option<String>> {
    Ok(account(db, profile)?.map(|account| account.user))
}

/// Writes the list of a game in the place of the one it had.
fn replace_list(db: &Connection, game: &talk::Game) -> Result<()> {
    let digest = &game.digest;
    db.execute(
        "DELETE FROM achievement_conditions WHERE digest = ?1",
        [digest],
    )?;
    for table in ["achievements", "achievement_types"] {
        db.execute(
            &format!("DELETE FROM {table} WHERE source = ?1 AND key = ?2"),
            [RETRO_ACHIEVEMENTS, digest],
        )?;
    }
    if game.achievements.len() > ACHIEVEMENT_LIMIT {
        warn!(
            digest,
            achievements = game.achievements.len(),
            "list of achievements cut"
        );
    }
    let mut insert = db.prepare(
        "INSERT INTO achievements (source, key, id, position, title, description, picture)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT DO NOTHING",
    )?;
    let mut insert_type = db.prepare(
        "INSERT INTO achievement_types (source, key, id, toward) VALUES (?1, ?2, ?3, ?4)",
    )?;
    let mut watched = Vec::new();
    let mut room = CONDITIONS_LIMIT;
    let listed = game.achievements.iter().take(ACHIEVEMENT_LIMIT);
    for (position, achievement) in (0u32..).zip(listed) {
        let talk::Achievement {
            id,
            title,
            description,
            condition,
            picture,
            toward,
        } = achievement;
        let is_new = *id != 0
            && insert.execute(params![
                RETRO_ACHIEVEMENTS,
                digest,
                id.to_string(),
                position,
                sanitize(title),
                sanitize_text(description, DESCRIPTION_LIMIT),
                is_file_name(picture).then_some(picture),
            ])? == 1;
        if !is_new {
            warn!(digest, id, "achievement without an id of its own left out");
            continue;
        }
        if let Some(toward) = toward {
            let toward = match toward {
                talk::Toward::Progression => "progression",
                talk::Toward::Win => "win",
            };
            insert_type.execute(params![RETRO_ACHIEVEMENTS, digest, id.to_string(), toward])?;
        }
        if is_line(condition, room.min(CONDITION_LIMIT)) {
            room -= condition.len();
            watched.push(Watched {
                id: *id,
                condition: condition.clone(),
            });
        } else {
            warn!(digest, id, "condition that cannot be watched left out");
        }
    }
    db.execute(
        "INSERT INTO achievement_conditions (digest, conditions) VALUES (?1, ?2)",
        params![digest, packed(&WatchList::new(watched))?],
    )?;
    Ok(())
}

/// A list as the database keeps it: its file, compressed.
fn packed(list: &WatchList) -> io::Result<Vec<u8>> {
    let text = list.write().map_err(io::Error::other)?;
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(text.as_bytes())?;
    encoder.finish()
}

fn unpacked(packed: &[u8]) -> io::Result<WatchList> {
    let mut text = String::new();
    ZlibDecoder::new(packed).read_to_string(&mut text)?;
    WatchList::read(&text).map_err(io::Error::other)
}

/// The achievements of the lists that profiles got, where the SQL `condition` is met.
fn shown(
    db: &Connection,
    condition: &str,
    params: impl rusqlite::Params,
) -> Result<Vec<Achievement>> {
    let mut statement = db.prepare(&format!(
        "SELECT achievements.source, achievements.id, position, title, description, picture,
             done.achievement IS NOT NULL AS is_unlocked, at, value, target
         FROM achievement_accounts AS account
         JOIN achievement_lists AS list
             ON list.profile = account.profile AND list.source = account.source
         JOIN achievements
             ON achievements.source = list.source AND achievements.key = list.key
         LEFT JOIN achievement_unlocks AS done
             ON done.profile = account.profile AND done.source = account.source
                 AND done.user = account.user AND done.achievement = achievements.id
         LEFT JOIN achievement_progress AS progress
             ON progress.profile = account.profile AND progress.source = account.source
                 AND progress.user = account.user AND progress.achievement = achievements.id
         WHERE {condition}
         ORDER BY list.source, position"
    ))?;
    rows(&mut statement, params, achievement_of_row)
}

fn achievement_of_row(row: &Row<'_>) -> rusqlite::Result<Achievement> {
    let state = if row.get("is_unlocked")? {
        let at: Option<i64> = decoded(row.get("at"))?.flatten();
        AchievementState::Unlocked(at.map(from_unix_seconds))
    } else {
        let value: Option<u32> = decoded(row.get("value"))?.flatten();
        let target: Option<u32> = decoded(row.get("target"))?.flatten();
        AchievementState::Locked(
            value
                .zip(target)
                .map(|(value, target)| AchievementProgress { value, target }),
        )
    };
    Ok(Achievement {
        source: row.get("source")?,
        id: row.get("id")?,
        position: row.get("position")?,
        title: row.get("title")?,
        description: row.get("description")?,
        picture: row
            .get::<_, Option<String>>("picture")?
            .filter(|name| is_file_name(name)),
        state,
    })
}

/// The counts in the first two columns of a row.
fn count_of_row(row: &Row<'_>) -> rusqlite::Result<AchievementCount> {
    Ok(AchievementCount {
        unlocked: row.get(0)?,
        total: row.get(1)?,
    })
}

/// What `read` makes of each row; one that does not decode is left out.
fn rows<T>(
    statement: &mut Statement<'_>,
    params: impl rusqlite::Params,
    read: impl Fn(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>> {
    Ok(statement
        .query_map(params, |row| decoded(read(row)))?
        .filter_map(rusqlite::Result::transpose)
        .collect::<rusqlite::Result<_>>()?)
}

/// The texts in the first column.
fn strings(statement: &mut Statement<'_>, params: impl rusqlite::Params) -> Result<Vec<String>> {
    rows(statement, params, |row| row.get(0))
}

/// The names of the files in `dir`; none when it does not exist.
fn names_in(dir: &Path) -> io::Result<HashSet<String>> {
    let entries = match fs::read_dir(dir) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(HashSet::new()),
        entries => entries?,
    };
    entries
        .map(|entry| Ok(entry?.file_name().into_string().ok()))
        .filter_map(io::Result::transpose)
        .collect()
}

fn is_digest(digest: &str) -> bool {
    (1..=NAME_LIMIT).contains(&digest.len())
        && digest.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

/// Whether `name` can name a file, in a directory or in an address.
fn is_file_name(name: &str) -> bool {
    (1..=NAME_LIMIT).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Whether `text` is a line of 1 to `limit` bytes.
fn is_line(text: &str, limit: usize) -> bool {
    (1..=limit).contains(&text.len()) && !text.contains(char::is_control)
}
