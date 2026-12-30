//! Who reads on each application, and the places that each reader is at.
//!
//! The readers are the players of the home. As long as none is known, a player of the service's
//! own stands in, whom no console hears of: the first one who takes over takes its places too.

use std::collections::HashMap;

use bathynomos_peer::{BookId, BookPlace, ChosenReader, Held, Place, PlaceMove, PublicKey};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::database::Result;

/// Someone who reads for a device.
struct Reader {
    player: i64,
    chosen: ChosenReader,
}

/// The player for whom `device` reads. The only one there is, or the stand-in, is chosen here,
/// and stays when others come.
fn reader(db: &Connection, device: &PublicKey) -> Result<Option<Reader>> {
    let known = |db: &Connection| {
        db.prepare_cached("SELECT player, choice FROM readers WHERE device = ?1")?
            .query_row([device.as_bytes()], |row| {
                Ok(Reader {
                    player: row.get(0)?,
                    chosen: ChosenReader(row.get(1)?),
                })
            })
            .optional()
    };
    let players = db
        .prepare_cached("SELECT player FROM looks LIMIT 2")?
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    if let [only] = players[..] {
        take_over(db, only)?;
    }
    if let Some(reader) = known(db)? {
        return Ok(Some(reader));
    }
    let player = match players[..] {
        [] => stand_in(db)?,
        [only] => only,
        _ => return Ok(None),
    };
    set(db, device, player)?;
    Ok(known(db)?)
}

/// Makes `player` the reader of `device`. The places of the former one stay with that one,
/// unless it only stood in.
pub(crate) fn choose(db: &Connection, device: &PublicKey, player: i64) -> Result<()> {
    let is_stood_in = db
        .prepare_cached("SELECT 1 FROM readers JOIN home ON player = stand_in WHERE device = ?1")?
        .exists([device.as_bytes()])?;
    if is_stood_in {
        return take_over(db, player);
    }
    set(db, device, player)
}

fn set(db: &Connection, device: &PublicKey, player: i64) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO readers (device, player, choice) VALUES (?1, ?2, 1)
         ON CONFLICT (device) DO UPDATE SET player = ?2, choice = choice + 1
         WHERE player <> ?2",
    )?
    .execute(params![device.as_bytes(), player])?;
    Ok(())
}

/// The player that stands in for those to come.
fn stand_in(db: &Connection) -> Result<i64> {
    let known: Option<i64> = db.query_row("SELECT stand_in FROM home", [], |row| row.get(0))?;
    if let Some(player) = known {
        return Ok(player);
    }
    db.execute("INSERT INTO players DEFAULT VALUES", [])?;
    let player = db.last_insert_rowid();
    db.execute("UPDATE home SET stand_in = ?1", [player])?;
    Ok(player)
}

/// Gives to `player` what the stand-in read, if there is one.
fn take_over(db: &Connection, player: i64) -> Result<()> {
    let known: Option<i64> = db.query_row("SELECT stand_in FROM home", [], |row| row.get(0))?;
    if let Some(stand_in) = known {
        unite(db, player, stand_in)?;
        db.execute("UPDATE home SET stand_in = NULL", [])?;
        db.execute("DELETE FROM players WHERE id = ?1", [stand_in])?;
    }
    Ok(())
}

/// A device that is at another place than the one kept hears of it when it moves its own.
pub(super) fn unite(db: &Connection, united: i64, other: i64) -> Result<()> {
    for sql in [
        "INSERT OR IGNORE INTO places SELECT ?1, book, place FROM places WHERE player = ?2",
        "UPDATE readers SET player = ?1 WHERE player = ?2",
    ] {
        db.execute(sql, [united, other])?;
    }
    db.execute("DELETE FROM places WHERE player = ?1", [other])?;
    Ok(())
}

/// The player for whom each device reads.
pub(crate) fn all(db: &Connection) -> Result<HashMap<PublicKey, i64>> {
    let mut query = db.prepare("SELECT device, player FROM readers")?;
    let readers = query.query_map([], |row| {
        Ok((PublicKey::from_bytes(row.get(0)?), row.get(1)?))
    })?;
    Ok(readers.collect::<rusqlite::Result<_>>()?)
}

/// Forgets who read on the devices for which `is_gone` holds. The places stay.
pub(crate) fn forget_devices(db: &Connection, is_gone: impl Fn(&PublicKey) -> bool) -> Result<()> {
    for device in all(db)?.keys().filter(|device| is_gone(device)) {
        db.execute("DELETE FROM readers WHERE device = ?1", [device.as_bytes()])?;
    }
    Ok(())
}

/// The places of the reader of `device`; `None` when nobody was chosen.
pub(crate) fn places(
    db: &Connection,
    device: &PublicKey,
) -> Result<Option<(ChosenReader, Vec<BookPlace>)>> {
    let Some(Reader { player, chosen }) = reader(db, device)? else {
        return Ok(None);
    };
    let mut query =
        db.prepare_cached("SELECT book, place FROM places WHERE player = ?1 ORDER BY book")?;
    let mut rows = query.query([player])?;
    let mut places = Vec::new();
    while let Some(row) = rows.next()? {
        places.push(BookPlace {
            book: BookId::from_bytes(row.get(0)?),
            place: serde_json::from_str(&row.get::<_, String>(1)?)?,
        });
    }
    Ok(Some((chosen, places)))
}

/// Moves the place of the reader of `device` in `book`, if it is still where the device
/// believes; `None` when nobody was chosen, or no longer the one that it names.
pub(crate) fn move_place(
    db: &Connection,
    device: &PublicKey,
    book: &BookId,
    asked: &PlaceMove,
) -> Result<Option<Held>> {
    let reader = reader(db, device)?.filter(|reader| reader.chosen == asked.reader);
    let Some(Reader { player, .. }) = reader else {
        return Ok(None);
    };
    let held: Option<String> = db
        .prepare_cached("SELECT place FROM places WHERE player = ?1 AND book = ?2")?
        .query_row(params![player, book.as_bytes()], |row| row.get(0))
        .optional()?;
    let held: Option<Place> = held.map(|held| serde_json::from_str(&held)).transpose()?;
    if held != asked.from {
        return Ok(Some(Held(held)));
    }
    match &asked.to {
        Some(place) => db
            .prepare_cached(
                "INSERT OR REPLACE INTO places (player, book, place) VALUES (?1, ?2, ?3)",
            )?
            .execute(params![
                player,
                book.as_bytes(),
                serde_json::to_string(place)?
            ])?,
        None => db
            .prepare_cached("DELETE FROM places WHERE player = ?1 AND book = ?2")?
            .execute(params![player, book.as_bytes()])?,
    };
    Ok(Some(Held(asked.to)))
}
