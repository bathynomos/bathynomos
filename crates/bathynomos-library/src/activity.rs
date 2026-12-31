//! The activity of the profiles: each session, of what and for how long (ADR 0109). The
//! applications of BathynomOS keep theirs among their saves.

use std::fs;
use std::io;
use std::path::Path;

use bathynomos_games::{GameId, ProfileId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::library::sync_dir;
use crate::saves::entries;

/// A game taken up again this soon after it stopped running goes on with its session. So does
/// one whose clock was set back by no more than this.
const SAME_SESSION: i64 = 15 * 60;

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
                 AND started <= ?4 AND ended BETWEEN ?4 - ?5 AND ?4 + ?5
             ORDER BY started DESC LIMIT 1",
            params![profile, GAME, item, stretch.started, SAME_SESSION],
            |row| row.get(0),
        )
        .optional()?;
    let added = db.execute(
        "INSERT INTO activity_sessions
             (profile, kind, item, started, ended, seconds, ahead, details)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, json_patch('{}', json_object(
             'achievements',
             (SELECT nullif(count(DISTINCT achievement), 0)
              FROM achievement_unlocks JOIN achievement_games USING (source, key)
              WHERE profile = ?1 AND game = ?3 AND at BETWEEN ?4 AND ?5),
             -- Beaten by the unlocks up to the end of the session, and not by those made
             -- before it or elsewhere, which have no date.
             'finished',
             (SELECT 1
              FROM achievement_games AS g
              JOIN achievement_types AS t USING (source, key)
              LEFT JOIN achievement_accounts AS a ON a.profile = ?1 AND a.source = t.source
              LEFT JOIN achievement_unlocks AS u ON u.profile = ?1 AND u.source = t.source
                  AND u.user = a.user AND u.achievement = t.id
              WHERE g.game = ?3
              GROUP BY t.source, t.key
              HAVING sum(t.toward = 'progression'
                         AND (u.achievement IS NULL OR ifnull(u.at > ?5, 0))) = 0
                  AND (sum(t.toward = 'win') = 0
                       OR sum(t.toward = 'win' AND u.achievement IS NOT NULL
                              AND ifnull(u.at <= ?5, 1)) > 0)
                  AND NOT (sum(t.toward = 'progression'
                               AND (u.achievement IS NULL OR ifnull(u.at >= ?4, 0))) = 0
                           AND (sum(t.toward = 'win') = 0
                                OR sum(t.toward = 'win' AND u.achievement IS NOT NULL
                                       AND ifnull(u.at < ?4, 1)) > 0))
              LIMIT 1)))
         WHERE ?6 > 0
             AND NOT EXISTS (SELECT 1 FROM programs WHERE game = ?3 AND kind = 'app')
             AND NOT EXISTS (SELECT 1 FROM activity_off WHERE profile = ?1)
         ON CONFLICT (profile, kind, item, started) DO UPDATE SET
             ended = max(ended, excluded.ended),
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

/// Erases what the applications of BathynomOS keep in the saves of a profile, `saves` being
/// their directory: the files of `home/.local/state/bathynomos-*/activity/`, but for `off`,
/// which is the player's choice in the application. A failure in one save leaves the others
/// to be erased, and is returned at the end.
pub(crate) fn erase_applications(saves: &Path) -> io::Result<()> {
    let mut erased = Ok(());
    for save in entries(saves)? {
        erased = erased.and(erase_save(&save.path()));
    }
    erased
}

fn erase_save(save: &Path) -> io::Result<()> {
    let states = save.canonicalize()?.join("home/.local/state");
    if !is_own_directory(&states) {
        return Ok(());
    }
    for application in entries(&states)? {
        let name = application.file_name();
        let activity = application.path().join("activity");
        if !name.as_encoded_bytes().starts_with(b"bathynomos-") || !is_own_directory(&activity) {
            continue;
        }
        for file in entries(&activity)? {
            if file.file_type()?.is_file() && file.file_name() != "off" {
                match fs::remove_file(file.path()) {
                    // An application that is open renames the files that it writes.
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => {}
                }
            }
        }
        sync_dir(&activity)?;
    }
    Ok(())
}

/// Whether `path`, below a canonical directory, is a directory reached without a link: one
/// that a program made must not lead the console out of its saves.
fn is_own_directory(path: &Path) -> bool {
    path.canonicalize().is_ok_and(|real| real == path) && path.is_dir()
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
