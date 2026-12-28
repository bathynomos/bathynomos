//! The jump by letter or by page, on L2 and R2, in the library and in the
//! cities of a time zone (`docs/design/navigation.md`, "Button grammar").

use bathynomos_design::sounds::Sound;

use super::{Direction, Effect, Shell};
use crate::library::initial;
use crate::settings::LibrarySort;

impl Shell {
    /// L2 and R2 in the library: the first game of the letter before or after,
    /// by name, and otherwise a page of the grid. In the cities of a time zone,
    /// the first city of that letter. "All my games" does as the library.
    pub(super) fn jump(&mut self, forward: bool, repeat: bool) -> Vec<Effect> {
        let (moved, letter) = if self.cities_in_front() {
            let letter = self
                .zone_lists
                .as_mut()
                .and_then(|lists| lists.jump(forward));
            (letter.is_some(), letter)
        } else if self.elsewhere_grid_in_front() {
            self.jump_elsewhere(forward)
        } else if self.library_in_front() {
            self.jump_in_library(forward)
        } else {
            return Vec::new();
        };
        if moved {
            self.sound = self.move_sound(repeat);
            letter.map(Effect::ShowLetter).into_iter().collect()
        } else {
            self.sound = (!repeat).then_some(Sound::Boundary);
            let direction = if forward {
                Direction::Down
            } else {
                Direction::Up
            };
            self.boundary(Some(direction), repeat)
        }
    }

    /// Whether the focus moved, and the letter it reached by name.
    fn jump_in_library(&mut self, forward: bool) -> (bool, Option<String>) {
        let titles = self.in_tab();
        let by_letter =
            self.home.library_tab.is_sorted() && self.preferences.library_sort == LibrarySort::Name;
        if !by_letter {
            return (self.home.turn_page(forward, titles.len()), None);
        }
        let names = titles
            .iter()
            .map(|&game| self.library.get(game).map_or("", |game| &game.title));
        let Some((place, letter)) = first_of_letter(names, self.home.library_focus, forward) else {
            return (false, None);
        };
        self.home.library_focus = place;
        (true, Some(letter))
    }
}

/// The place of the first of `names`, sorted, under the letter before or after
/// that of `from`, and this letter; none past the last one.
pub(super) fn first_of_letter<'a>(
    names: impl Iterator<Item = &'a str>,
    from: usize,
    forward: bool,
) -> Option<(usize, String)> {
    let mut letters: Vec<_> = names.map(initial).collect();
    let place = first_of_next(&letters, from, forward)?;
    let letter = letters.swap_remove(place);
    Some((place, letter.unwrap_or_else(|| "#".to_owned())))
}

/// The first place of the run of equal elements after the one that holds
/// `from`, or before it; none past the last one.
fn first_of_next<T: PartialEq>(runs: &[T], from: usize, forward: bool) -> Option<usize> {
    let current = runs.get(from)?;
    if forward {
        (from..runs.len()).find(|&place| runs[place] != *current)
    } else {
        let last = (0..from).rev().find(|&place| runs[place] != *current)?;
        let before = (0..last).rev().find(|&place| runs[place] != runs[last]);
        Some(before.map_or(0, |place| place + 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jump_lands_on_the_first_of_the_next_letter() {
        let letters = ["#", "A", "A", "A", "C", "C"];
        let jumps = [
            (0, true, Some(1)),
            (2, true, Some(4)),
            (4, true, None),
            (5, false, Some(1)),
            (3, false, Some(0)),
            (0, false, None),
        ];
        for (from, forward, to) in jumps {
            assert_eq!(first_of_next(&letters, from, forward), to);
        }
        assert_eq!(first_of_next::<u8>(&[], 0, true), None);
    }
}
