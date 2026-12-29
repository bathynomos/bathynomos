//! What the players did with the games, beside the saves: favourites, play times, and the
//! buttons they chose. None of it is ever asked about
//! ([ADR 0070](../../../../docs/adr/0070-one-home-of-paired-devices.md#changed-on-both-sides)).
//!
//! `plays` stays what was done on this console. What the others tell is kept beside it, so
//! that an hour counts once whatever way it came.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use bathynomos_games::{GameId, ProfileId};
use bathynomos_peer::{Layout, Marks, PlayTime, PublicKey};
use bathynomos_save::{Revision, Shared};
use rusqlite::{Connection, params};
use serde_json::Value;
use tracing::warn;

use super::games::ElsewherePlay;
use super::players::{Players, read_json, to_json};
use crate::library::{Library, Play, Result, decoded, from_unix_seconds};

/// The games that players did something with, at most, for all the players of the home.
const MAX_MARKS: usize = 50_000;

/// The consoles that tell a play time of one game at most.
const MAX_CONSOLES: usize = 64;

/// The longest play time that is believed: a hundred years.
const MAX_SECONDS: u64 = 100 * 366 * 86_400;

/// The games with a layout of their own, and the bytes of one, at most.
const MAX_LAYOUTS: usize = 5000;
const MAX_LAYOUT: usize = 4096;

/// The states that a favourite or a layout comes from at most.
const MAX_ANCESTORS: usize = 4096;

type Key = (ProfileId, GameId);

impl Library {
    /// What the players of the home did with the games, as far as this console knows.
    pub(super) fn marks(&self) -> Result<Vec<Marks>> {
        let players = self.players_known()?;
        let (key, is_own) = self.own_keys()?;
        let db = self.db();
        let mut marks: BTreeMap<Key, Marks> = BTreeMap::new();
        let of = |player: ProfileId, game: GameId| Marks {
            player,
            game,
            favourite: None,
            plays: BTreeMap::new(),
        };
        for ((player, game), favourite) in favourites(&db, &players)? {
            let marks = marks
                .entry((player, game))
                .or_insert_with(|| of(player, game));
            marks.favourite = Some(favourite);
        }
        let told = plays(&db, |player| players.canonical(player))?;
        for ((player, game), consoles) in &told {
            let marks = marks
                .entry((*player, *game))
                .or_insert_with(|| of(*player, *game));
            let others = consoles.iter().filter(|(console, _)| **console != key);
            marks
                .plays
                .extend(others.map(|(console, time)| (*console, *time)));
        }
        for shared in &players.shared {
            for (game, seconds, last_played) in own_plays(&db, &shared.profile)? {
                // What it told of itself under a key it had before is counted there.
                let before = told
                    .get(&(shared.profile, game))
                    .into_iter()
                    .flatten()
                    .filter(|(console, _)| **console != key && is_own(console))
                    .fold(0u64, |sum, (_, time)| sum.saturating_add(time.seconds));
                if seconds == 0 && last_played.is_none() {
                    continue;
                }
                let marks = marks
                    .entry((shared.profile, game))
                    .or_insert_with(|| of(shared.profile, game));
                let time = PlayTime {
                    seconds: seconds.saturating_sub(before),
                    last_played,
                };
                marks.plays.insert(key, time);
            }
        }
        Ok(marks.into_values().collect())
    }

    /// Takes in what another device knows of the marks.
    pub(super) fn learn_marks(&self, marks: Vec<Marks>) -> Result<()> {
        let players = self.players_known()?;
        let (key, _) = self.own_keys()?;
        let ids = self.other_ids()?;
        let mut db = self.db();
        let transaction = db.transaction()?;
        let mut favourites = favourites(&transaction, &players)?;
        let mut told = plays(&transaction, |player| players.canonical(player))?;
        for marks in marks.into_iter().take(MAX_MARKS) {
            // Players are learnt before: nobody of the home has these.
            let Some(player) = players.canonical(&marks.player) else {
                continue;
            };
            let at = (player, ids.here(&marks.game));
            if favourites.len().max(told.len()) >= MAX_MARKS
                && !favourites.contains_key(&at)
                && !told.contains_key(&at)
            {
                warn!("the home has more marks than this console keeps");
                break;
            }
            if let Some(favourite) = marks.favourite
                && favourite.revision.ancestors.len() <= MAX_ANCESTORS
            {
                let known = favourites.get(&at);
                // When both sides moved, a favourite stays one.
                let merged = known.map_or_else(
                    || favourite.clone(),
                    |known| known.merged(&favourite, |value| *value),
                );
                if known != Some(&merged) {
                    let is_here = players.profile_of(&player) == Some(player);
                    store_favourite(&transaction, &at, &merged, is_here)?;
                    favourites.insert(at, merged);
                }
            }
            for (console, time) in marks.plays.into_iter().take(MAX_CONSOLES) {
                // This console alone counts its own.
                if console == key || time.seconds > MAX_SECONDS {
                    continue;
                }
                let consoles = told.entry(at).or_default();
                let known = consoles.get(&console);
                // A console only ever counts up.
                let is_later = known.is_none_or(|known| order(&time) > order(known));
                if is_later && (known.is_some() || consoles.len() < MAX_CONSOLES) {
                    write_play_time(&transaction, &at, &console, &time)?;
                    consoles.insert(console, time);
                }
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// What the profiles of this console did with each game, on this console and on the others.
    pub(super) fn plays_everywhere(&self) -> Result<BTreeMap<GameId, Vec<ElsewherePlay>>> {
        let players = self.players_known()?;
        let (key, is_own) = self.own_keys()?;
        let profiles = self.profiles()?;
        let db = self.db();
        let mut told = plays(&db, |player| players.profile_of(player))?;
        for profile in profiles {
            for (game, seconds, last_played) in own_plays(&db, &profile.id)? {
                let consoles = told.entry((profile.id, game)).or_default();
                // What it told of itself is counted in `plays`.
                consoles.retain(|console, _| !is_own(console));
                consoles.insert(
                    key,
                    PlayTime {
                        seconds,
                        last_played,
                    },
                );
            }
        }
        let mut everywhere: BTreeMap<GameId, Vec<ElsewherePlay>> = BTreeMap::new();
        for ((profile, game), consoles) in told {
            let seconds = consoles
                .values()
                .fold(0u64, |sum, time| sum.saturating_add(time.seconds));
            let last = (consoles.iter())
                .filter_map(|(console, time)| {
                    Some((from_unix_seconds(time.last_played?), *console))
                })
                .max();
            if let Some((last, console)) = last {
                everywhere.entry(game).or_default().push(ElsewherePlay {
                    profile,
                    time: Duration::from_secs(seconds),
                    last,
                    console,
                });
            }
        }
        Ok(everywhere)
    }

    /// `play`, which `profile` has of `game` on this console, with what the player did with
    /// it on the others.
    pub(crate) fn with_other_consoles(
        &self,
        profile: &ProfileId,
        game: &GameId,
        play: Play,
    ) -> Result<Play> {
        let mut plays = self.plays_elsewhere(profile)?;
        let elsewhere = plays.remove(game);
        Ok(elsewhere.map_or(play, |elsewhere| sum(play, &elsewhere)))
    }

    /// The play times that the other consoles tell of the player that `profile` is.
    pub(crate) fn plays_elsewhere(
        &self,
        profile: &ProfileId,
    ) -> Result<BTreeMap<GameId, Vec<PlayTime>>> {
        let is_any = self.db().query_row(
            "SELECT EXISTS (SELECT 1 FROM home_plays) AND EXISTS
                 (SELECT 1 FROM home_profiles WHERE profile = ?1 AND shared = 1)",
            [profile.to_string()],
            |row| row.get::<_, bool>(0),
        )?;
        // Most consoles are alone, and their keys are not made for a look at the games.
        if !is_any {
            return Ok(BTreeMap::new());
        }
        let players = self.players_known()?;
        let (_, is_own) = self.own_keys()?;
        let of_the_player = |id: &ProfileId| {
            players
                .canonical(id)
                .filter(|canonical| canonical == profile)
        };
        let told = plays(&self.db(), of_the_player)?;
        let elsewhere = told.into_iter().map(|((_, game), consoles)| {
            let others = consoles.into_iter().filter(|(console, _)| !is_own(console));
            (game, others.map(|(_, time)| time).collect())
        });
        Ok(elsewhere.collect())
    }

    /// The buttons that the players gave to the games, as the shell stores them.
    pub fn layouts(&self) -> Result<BTreeMap<GameId, Value>> {
        let layouts = layouts(&self.db())?.into_iter();
        Ok(layouts
            .map(|(game, layout)| (game, layout.value))
            .filter(|(_, buttons)| !buttons.is_null())
            .collect())
    }

    /// Stores the buttons of a game, or, with `None`, that it follows the console's setting
    /// again. False for more than a layout takes.
    pub fn set_layout(&self, game: &GameId, buttons: Option<Value>) -> Result<bool> {
        let value = buttons.unwrap_or(Value::Null);
        if to_json(&value)?.len() > MAX_LAYOUT {
            return Ok(false);
        }
        let mut db = self.db();
        let transaction = db.transaction()?;
        let layouts = layouts(&transaction)?;
        let known = layouts.get(game);
        if known.map_or(&Value::Null, |known| &known.value) == &value {
            return Ok(true);
        }
        if known.is_none() && layouts.len() >= MAX_LAYOUTS {
            return Ok(false);
        }
        let layout = Shared {
            revision: Revision::from_all(known.map(|known| &known.revision))?,
            value,
        };
        write_layout(&transaction, game, &layout)?;
        transaction.commit()?;
        Ok(true)
    }

    pub(super) fn shared_layouts(&self) -> Result<Vec<Layout>> {
        let layouts = layouts(&self.db())?.into_iter();
        Ok(layouts
            .map(|(game, buttons)| Layout { game, buttons })
            .collect())
    }

    pub(super) fn learn_layouts(&self, learnt: Vec<Layout>) -> Result<()> {
        let mut db = self.db();
        let transaction = db.transaction()?;
        let mut layouts = layouts(&transaction)?;
        for Layout { game, buttons } in learnt.into_iter().take(MAX_LAYOUTS) {
            if buttons.revision.ancestors.len() > MAX_ANCESTORS
                || to_json(&buttons.value)?.len() > MAX_LAYOUT
            {
                warn!(%game, "another device tells of a layout that is too long");
                continue;
            }
            let known = layouts.get(&game);
            if known.is_none() && layouts.len() >= MAX_LAYOUTS {
                break;
            }
            let merged = known.map_or_else(
                || buttons.clone(),
                |known| known.merged(&buttons, |_| false),
            );
            if known != Some(&merged) {
                write_layout(&transaction, &game, &merged)?;
                layouts.insert(game, merged);
            }
        }
        transaction.commit()?;
        Ok(())
    }

    /// The key of this console, and what tells whether another was its own before.
    fn own_keys(&self) -> Result<(PublicKey, impl Fn(&PublicKey) -> bool + use<>)> {
        self.with_own(|own| {
            let keys = own.keys();
            Ok((own.key(), move |key: &PublicKey| keys.contains(key)))
        })
    }
}

/// Gives `profile` the favourites that the player of the home with these `ids` has, now that
/// both are the same: the ones of either.
pub(super) fn join_favourites(
    db: &Connection,
    profile: &ProfileId,
    ids: &BTreeSet<ProfileId>,
) -> Result<()> {
    let own = |id: &ProfileId| (id == profile).then_some(*profile);
    let mut here = told_favourites(db, own)?;
    note_favourites(db, profile, &mut here)?;
    let home = told_favourites(db, |id| {
        (id != profile && ids.contains(id)).then_some(*profile)
    })?;
    for ((_, game), favourite) in home {
        let at = (*profile, game);
        let merged = match here.remove(&at) {
            Some(known) => known.merged(&favourite, |value| *value),
            None => favourite,
        };
        store_favourite(db, &at, &merged, true)?;
    }
    for id in ids.iter().filter(|id| *id != profile) {
        db.execute(
            "DELETE FROM home_favourites WHERE player = ?1",
            [id.to_string()],
        )?;
    }
    Ok(())
}

/// Stores a favourite of the home, and shows it on the profile when it is one's here.
fn store_favourite(
    db: &Connection,
    at: &Key,
    favourite: &Shared<bool>,
    is_here: bool,
) -> Result<()> {
    write_favourite(db, at, favourite)?;
    if is_here {
        db.execute(
            "INSERT INTO plays (profile, game, favourite) VALUES (?1, ?2, ?3)
             ON CONFLICT (profile, game) DO UPDATE SET favourite = excluded.favourite",
            params![at.0.to_string(), at.1.to_string(), favourite.value],
        )?;
    }
    Ok(())
}

/// The play time and the date of a game on every console.
pub(crate) fn sum(play: Play, elsewhere: &[PlayTime]) -> Play {
    elsewhere.iter().fold(play, |sum, time| Play {
        play_time: sum
            .play_time
            .saturating_add(Duration::from_secs(time.seconds)),
        last_played: sum.last_played.max(time.last_played.map(from_unix_seconds)),
        ..sum
    })
}

/// What tells which of two reports of one console is the later one.
fn order(time: &PlayTime) -> (u64, Option<i64>) {
    (time.seconds, time.last_played)
}

/// The favourites of everyone of the home, by the id that this console keeps them under.
fn favourites(db: &Connection, players: &Players) -> Result<BTreeMap<Key, Shared<bool>>> {
    let mut favourites = told_favourites(db, |player| players.canonical(player))?;
    for shared in &players.shared {
        note_favourites(db, &shared.profile, &mut favourites)?;
    }
    Ok(favourites)
}

/// The favourites as they were last told, of the players that `canonical` names.
fn told_favourites(
    db: &Connection,
    canonical: impl Fn(&ProfileId) -> Option<ProfileId>,
) -> Result<BTreeMap<Key, Shared<bool>>> {
    let mut statement = db.prepare("SELECT player, game, favourite FROM home_favourites")?;
    let rows = statement.query_map([], |row| {
        let favourite: Option<Shared<bool>> = read_json(row.get(2))?;
        Ok(key_of_row(row)?.zip(favourite))
    })?;
    let mut favourites: BTreeMap<Key, Shared<bool>> = BTreeMap::new();
    for row in rows {
        let Some(((player, game), favourite)) = row? else {
            continue;
        };
        // Two players of the home that were joined since had one each.
        if let Some(player) = canonical(&player) {
            let merged = match favourites.remove(&(player, game)) {
                Some(known) => known.merged(&favourite, |value| *value),
                None => favourite,
            };
            favourites.insert((player, game), merged);
        }
    }
    Ok(favourites)
}

/// Brings the favourites of `profile` up to date with `plays`, whatever version of BathynomOS
/// changed it: each that is not the one of `favourites` gets a new revision.
fn note_favourites(
    db: &Connection,
    profile: &ProfileId,
    favourites: &mut BTreeMap<Key, Shared<bool>>,
) -> Result<()> {
    let mut statement = db.prepare("SELECT game, favourite FROM plays WHERE profile = ?1")?;
    let rows = statement.query_map([profile.to_string()], |row| {
        let game = decoded(row.get::<_, String>(0))?.and_then(|game| game.parse().ok());
        Ok(game.zip(decoded(row.get::<_, bool>(1))?))
    })?;
    for row in rows {
        let Some((game, now)): Option<(GameId, bool)> = row? else {
            continue;
        };
        let at = (*profile, game);
        let known = favourites.get(&at);
        if known.is_some_and(|known| known.value) == now {
            continue;
        }
        let favourite = Shared {
            value: now,
            revision: Revision::from_all(known.map(|known| &known.revision))?,
        };
        write_favourite(db, &at, &favourite)?;
        favourites.insert(at, favourite);
    }
    Ok(())
}

/// The play times that other consoles told, of the players that `canonical` names.
fn plays(
    db: &Connection,
    canonical: impl Fn(&ProfileId) -> Option<ProfileId>,
) -> Result<BTreeMap<Key, BTreeMap<PublicKey, PlayTime>>> {
    let mut statement =
        db.prepare("SELECT player, game, console, seconds, last_played FROM home_plays")?;
    let rows = statement.query_map([], |row| {
        let console = decoded(row.get::<_, String>(2))?.and_then(|key| key.parse().ok());
        let time = decoded(row.get::<_, i64>(3).and_then(|seconds| {
            Ok(PlayTime {
                seconds: u64::try_from(seconds).unwrap_or(0),
                last_played: row.get(4)?,
            })
        }))?;
        let told: Option<(PublicKey, PlayTime)> = console.zip(time);
        Ok(key_of_row(row)?.zip(told))
    })?;
    let mut plays: BTreeMap<Key, BTreeMap<PublicKey, PlayTime>> = BTreeMap::new();
    for row in rows {
        let Some(((player, game), (console, time))) = row? else {
            continue;
        };
        let Some(player) = canonical(&player) else {
            continue;
        };
        let known = plays.entry((player, game)).or_default();
        let known = known.entry(console).or_insert(time);
        if order(&time) > order(known) {
            *known = time;
        }
    }
    Ok(plays)
}

/// What `profile` did on this console with each game.
fn own_plays(db: &Connection, profile: &ProfileId) -> Result<Vec<(GameId, u64, Option<i64>)>> {
    let mut statement =
        db.prepare("SELECT game, play_seconds, last_played FROM plays WHERE profile = ?1")?;
    let rows = statement.query_map([profile.to_string()], |row| {
        let game = decoded(row.get::<_, String>(0))?.and_then(|game| game.parse().ok());
        let seconds: i64 = decoded(row.get(1))?.unwrap_or_default();
        let last_played = decoded(row.get(2))?.flatten();
        Ok(game.map(|game| (game, u64::try_from(seconds).unwrap_or(0), last_played)))
    })?;
    let plays: Result<Vec<_>, _> = rows.filter_map(Result::transpose).collect();
    Ok(plays?)
}

fn layouts(db: &Connection) -> Result<BTreeMap<GameId, Shared<Value>>> {
    let mut statement = db.prepare("SELECT game, buttons FROM layouts")?;
    let rows = statement.query_map([], |row| {
        let game = decoded(row.get::<_, String>(0))?.and_then(|game| game.parse().ok());
        Ok(game.zip(read_json(row.get(1))?))
    })?;
    let layouts: Result<BTreeMap<_, _>, _> = rows.filter_map(Result::transpose).collect();
    Ok(layouts?)
}

fn write_favourite(db: &Connection, (player, game): &Key, favourite: &Shared<bool>) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO home_favourites (player, game, favourite) VALUES (?1, ?2, ?3)",
        params![player.to_string(), game.to_string(), to_json(favourite)?],
    )?;
    Ok(())
}

fn write_play_time(
    db: &Connection,
    (player, game): &Key,
    console: &PublicKey,
    time: &PlayTime,
) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO home_plays (player, game, console, seconds, last_played)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            player.to_string(),
            game.to_string(),
            console.to_string(),
            time.seconds.cast_signed(),
            time.last_played
        ],
    )?;
    Ok(())
}

fn write_layout(db: &Connection, game: &GameId, layout: &Shared<Value>) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO layouts (game, buttons) VALUES (?1, ?2)",
        params![game.to_string(), to_json(layout)?],
    )?;
    Ok(())
}

/// The player and the game in the first columns of a row.
fn key_of_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Option<Key>> {
    let player = decoded(row.get::<_, String>(0))?.and_then(|player| player.parse().ok());
    let game = decoded(row.get::<_, String>(1))?.and_then(|game| game.parse().ok());
    Ok(player.zip(game))
}
