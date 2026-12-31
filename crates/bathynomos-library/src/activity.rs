//! The activity of the profiles: what each spent time on, day by day (ADR 0108).

use std::iter;

use bathynomos_games::{GameId, ProfileId};
use rusqlite::{Connection, params};

const DAY: i64 = 24 * 60 * 60;

/// Each day has four parts of six hours, the first from midnight.
const PART: i64 = DAY / 4;

/// The kind of the items that are games, whose key is the id of the game.
const GAME: &str = "game";

/// Play time within one part of one day.
#[derive(Debug, PartialEq, Eq)]
struct Slice {
    /// Days since 1 January 1970.
    day: i64,
    part: i64,
    seconds: i64,
}

/// Adds the `seconds` that `profile` played `game` until `ended`, in seconds since 1 January
/// 1970 as the player's clock showed them. An app has no play time, and a profile may keep no
/// activity.
pub(crate) fn record(
    db: &Connection,
    profile: &ProfileId,
    game: &GameId,
    ended: i64,
    seconds: i64,
) -> rusqlite::Result<()> {
    let item = game.to_string();
    let mut add = db.prepare_cached(
        "INSERT INTO activity (profile, kind, item, day, part, seconds)
         SELECT ?1, ?2, ?3, ?4, ?5, ?6
         WHERE NOT EXISTS (SELECT 1 FROM programs WHERE game = ?3 AND kind = 'app')
             AND NOT EXISTS (SELECT 1 FROM activity_off WHERE profile = ?1)
         ON CONFLICT (profile, kind, item, day, part) DO UPDATE SET
             seconds = seconds + excluded.seconds",
    )?;
    let mut added = 0;
    for slice in slices(ended, seconds) {
        added += add.execute(params![
            profile.to_string(),
            GAME,
            item,
            slice.day,
            slice.part,
            slice.seconds
        ])?;
    }
    if added > 0 {
        db.execute(
            "INSERT INTO activity_items (kind, item, title)
             SELECT ?1, id, title FROM games WHERE id = ?2
             ON CONFLICT (kind, item) DO UPDATE SET title = excluded.title",
            [GAME, &item],
        )?;
    }
    Ok(())
}

/// Deletes the activity of `profile`, and the items that no other profile has.
pub(crate) fn delete_profile(db: &Connection, profile: &ProfileId) -> rusqlite::Result<()> {
    db.execute(
        "DELETE FROM activity WHERE profile = ?1",
        [profile.to_string()],
    )?;
    // One pass over the activity, which has no index by item.
    db.execute(
        "DELETE FROM activity_items WHERE (kind, item) NOT IN (SELECT kind, item FROM activity)",
        [],
    )?;
    Ok(())
}

/// The `seconds` that end at `ended`, cut where a part of a day ends.
fn slices(ended: i64, seconds: i64) -> impl Iterator<Item = Slice> {
    let mut from = ended.saturating_sub(seconds);
    iter::from_fn(move || {
        (from < ended).then(|| {
            let to = ((from.div_euclid(PART) + 1) * PART).min(ended);
            let slice = Slice {
                day: from.div_euclid(DAY),
                part: from.rem_euclid(DAY) / PART,
                seconds: to - from,
            };
            from = to;
            slice
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slice(day: i64, part: i64, seconds: i64) -> Slice {
        Slice { day, part, seconds }
    }

    #[test]
    fn play_is_cut_where_a_part_of_a_day_ends() {
        let cut = |ended, seconds| slices(ended, seconds).collect::<Vec<_>>();
        assert_eq!(cut(DAY + 100, 100), [slice(1, 0, 100)]);
        assert_eq!(cut(DAY, 100), [slice(0, 3, 100)]);
        assert_eq!(cut(DAY + 50, 80), [slice(0, 3, 30), slice(1, 0, 50)]);
        assert_eq!(
            cut(2 * PART + 1, PART + 2),
            [slice(0, 0, 1), slice(0, 1, PART), slice(0, 2, 1)]
        );
        assert_eq!(cut(DAY, 0), []);
        // A clock set before 1970 counts as 1970 elsewhere; the hours before it stay apart.
        assert_eq!(cut(10, 20), [slice(-1, 3, 10), slice(0, 0, 10)]);
    }
}
