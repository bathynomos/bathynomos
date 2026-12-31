//! The activity of the profiles: each session, of what and for how long (ADR 0109).

use bathynomos_games::{GameId, ProfileId};
use rusqlite::{Connection, OptionalExtension, params};

/// A game taken up again this soon after it stopped running goes on with its session.
const SAME_SESSION: i64 = 15 * 60;

/// How far the clock may be corrected between two stretches that go on with one another. A
/// session that ends later than that after a stretch started is another one.
const CLOCK_SLACK: i64 = 60;

/// The kind of the items that are games, whose key is the id of the game.
const GAME: &str = "game";

/// Time that a game ran without a stop, in seconds since 1 January 1970.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Stretch {
    pub started: i64,
    pub ended: i64,
    pub seconds: i64,
    /// The seconds that the player's clock was ahead of UTC when it started.
    pub ahead: i64,
}

/// Adds a `stretch` that `profile` played `game`. An app has no play time, and a profile may
/// keep no activity.
pub(crate) fn record(
    db: &Connection,
    profile: &ProfileId,
    game: &GameId,
    stretch: Stretch,
) -> rusqlite::Result<()> {
    let (profile, item) = (profile.to_string(), game.to_string());
    let gone_on = db
        .query_row(
            "SELECT started FROM activity_sessions
             WHERE profile = ?1 AND kind = ?2 AND item = ?3
                 AND started <= ?4 AND ended BETWEEN ?4 - ?5 AND ?4 + ?6
             ORDER BY started DESC LIMIT 1",
            params![
                profile,
                GAME,
                item,
                stretch.started,
                SAME_SESSION,
                CLOCK_SLACK
            ],
            |row| row.get(0),
        )
        .optional()?;
    let added = db.execute(
        "INSERT INTO activity_sessions
             (profile, kind, item, started, ended, seconds, ahead, details)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, json_patch('{}', json_object('achievements',
             (SELECT nullif(count(DISTINCT achievement), 0)
              FROM achievement_unlocks JOIN achievement_games USING (source, key)
              WHERE profile = ?1 AND game = ?3 AND at BETWEEN ?4 AND ?5)))
         WHERE ?6 > 0
             AND NOT EXISTS (SELECT 1 FROM programs WHERE game = ?3 AND kind = 'app')
             AND NOT EXISTS (SELECT 1 FROM activity_off WHERE profile = ?1)
         ON CONFLICT (profile, kind, item, started) DO UPDATE SET
             ended = excluded.ended,
             seconds = seconds + excluded.seconds,
             details = json_patch(details, excluded.details)",
        params![
            profile,
            GAME,
            item,
            gone_on.unwrap_or(stretch.started),
            stretch.ended,
            stretch.seconds,
            stretch.ahead
        ],
    )?;
    if added > 0 {
        db.execute(
            "INSERT INTO activity_titles (kind, item, title, details)
             SELECT ?1, id, title, json_object('system', system) FROM games WHERE id = ?2
             ON CONFLICT (kind, item) DO UPDATE SET
                 title = excluded.title,
                 details = json_patch(details, excluded.details)",
            [GAME, &item],
        )?;
    }
    Ok(())
}

/// Deletes the activity of `profile`, and the titles that no other profile has.
pub(crate) fn delete_profile(db: &Connection, profile: &ProfileId) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM activity_sessions WHERE profile = ?1",
        [profile.to_string()],
    )?;
    // One pass over the sessions, which have no index by item.
    db.execute(
        "DELETE FROM activity_titles
         WHERE (kind, item) NOT IN (SELECT kind, item FROM activity_sessions)",
        [],
    )?;
    Ok(())
}
