//! The home: what to go on with, what is new, and the media that the player has.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};

use jiff::{SignedDuration, Timestamp};

use crate::title::{Medium, Title};

const MOST_RESUMED: usize = 12;
const MOST_NEW: usize = 12;
const NEW: SignedDuration = SignedDuration::from_hours(60 * 24);

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Home {
    /// The last left first.
    pub resumed: Vec<Title>,
    /// The last come first, each medium in its turn.
    pub new: Vec<Title>,
    /// Those that the player has something of, and the podcasts, which are looked for from
    /// their page.
    pub media: Vec<Medium>,
}

impl Home {
    /// `started` is what the player is in, and `held` is all that has a page.
    pub fn new(started: &[Title], held: &[Title], now: Timestamp) -> Self {
        let resumed = resumed(started);
        let seen: HashSet<_> = resumed.iter().map(Title::page).collect();
        let is_new = |title: &&Title| {
            let age = title.added.map(|added| now.duration_since(added));
            // An episode is told by its podcast.
            title.part_of.is_none()
                && age.is_some_and(|age| age <= NEW)
                && !seen.contains(title.page())
        };
        let new = in_turn(held.iter().filter(is_new));
        let mut media: BTreeSet<_> = started.iter().chain(held).map(|it| it.medium).collect();
        media.insert(Medium::Podcasts);
        Self {
            new,
            resumed,
            media: media.into_iter().collect(),
        }
    }
}

/// One of each page: of two books of a series, the last that was opened.
fn resumed(started: &[Title]) -> Vec<Title> {
    let mut started: Vec<_> = started
        .iter()
        .filter_map(|title| Some((title.reached?.at, title)))
        .collect();
    started.sort_by_key(|(at, _)| Reverse(*at));
    let mut seen = HashSet::new();
    started
        .into_iter()
        .filter(|(_, title)| seen.insert(title.page()))
        .take(MOST_RESUMED)
        .map(|(_, title)| title.clone())
        .collect()
}

/// Takes the last of each medium, then the one before: a whole collection of music that
/// came at once hides no film.
fn in_turn<'a>(titles: impl Iterator<Item = &'a Title>) -> Vec<Title> {
    let mut media = BTreeMap::<_, Vec<_>>::new();
    for title in titles {
        media.entry(title.medium).or_default().push(title);
    }
    let mut media: Vec<_> = media
        .into_values()
        .map(|mut titles| {
            titles.sort_by_key(|title| Reverse(title.added));
            VecDeque::from(titles)
        })
        .collect();
    let mut new = Vec::new();
    while new.len() < MOST_NEW {
        let mut turn: Vec<_> = media.iter_mut().filter_map(VecDeque::pop_front).collect();
        if turn.is_empty() {
            break;
        }
        turn.sort_by_key(|title| Reverse(title.added));
        new.extend(turn.into_iter().cloned());
    }
    new.truncate(MOST_NEW);
    new
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::title::{Id, Pictures, Reached};

    const DAY: i64 = 24 * 3600;
    const NOW: i64 = 1000 * DAY;

    fn day(day: i64) -> Option<Timestamp> {
        Timestamp::from_second(day * DAY).ok()
    }

    fn title(medium: Medium, name: &str, added: i64) -> Title {
        Title {
            id: Id::Album(name.to_owned()),
            part_of: None,
            medium,
            name: name.to_owned(),
            number: None,
            by: String::new(),
            length: None,
            added: day(added),
            reached: None,
            pictures: Pictures::default(),
        }
    }

    fn left(name: &str, part_of: &str, at: i64) -> Title {
        Title {
            part_of: Some(Id::Album(part_of.to_owned())),
            reached: Some(Reached {
                share: 0.5,
                at: day(at),
            }),
            ..title(Medium::Books, name, 0)
        }
    }

    fn home(started: &[Title], held: &[Title]) -> Home {
        let now = Timestamp::from_second(NOW).unwrap_or_default();
        Home::new(started, held, now)
    }

    fn names(titles: &[Title]) -> Vec<&str> {
        titles.iter().map(|title| title.name.as_str()).collect()
    }

    #[test]
    fn one_goes_on_with_what_was_left_last() {
        let home = home(&[left("old", "a", 900), left("last", "b", 990)], &[]);
        assert_eq!(names(&home.resumed), ["last", "old"]);
    }

    #[test]
    fn a_series_is_resumed_once() {
        let started = [left("one", "a", 900), left("two", "a", 990)];
        assert_eq!(names(&home(&started, &[]).resumed), ["two"]);
    }

    #[test]
    fn what_is_resumed_is_not_new() {
        let held = [
            title(Medium::Books, "a", 999),
            title(Medium::Books, "b", 998),
        ];
        let home = home(&[left("one", "a", 990)], &held);
        assert_eq!(names(&home.new), ["b"]);
    }

    #[test]
    fn what_came_long_ago_or_at_an_unknown_time_is_not_new() {
        let unknown = Title {
            length: None,
            added: None,
            ..title(Medium::Books, "unknown", 0)
        };
        let held = [
            title(Medium::Books, "first day", 940),
            title(Medium::Books, "too old", 939),
            unknown,
        ];
        assert_eq!(names(&home(&[], &held).new), ["first day"]);
    }

    #[test]
    fn a_collection_that_came_at_once_hides_no_other_medium() {
        let albums: Vec<_> = (0..40).map(|album| format!("album {album}")).collect();
        let mut held: Vec<_> = albums
            .iter()
            .map(|name| title(Medium::Music, name, 999))
            .collect();
        held.push(title(Medium::Films, "film", 950));
        held.push(title(Medium::Books, "older book", 960));
        held.push(title(Medium::Books, "book", 970));
        let home = home(&[], &held);
        let expected = ["album 0", "book", "film", "album 1", "older book"];
        assert_eq!(names(&home.new)[..5], expected);
        assert_eq!(home.new.len(), MOST_NEW);
    }

    #[test]
    fn the_media_that_one_has_and_the_podcasts_are_told_in_the_order_of_their_pages() {
        let held = [title(Medium::Music, "a", 1), title(Medium::Films, "b", 1)];
        let home = home(&[left("book", "c", 990)], &held);
        let expected = [
            Medium::Films,
            Medium::Music,
            Medium::Podcasts,
            Medium::Books,
        ];
        assert_eq!(home.media, expected);
    }
}
