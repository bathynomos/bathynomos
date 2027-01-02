//! The screens of the memory cards of a console whose cards have one: the Dreamcast.

/// The size of the screen of a card, in its own points.
pub const CARD_SCREEN: (u32, u32) = (48, 32);

/// A screen has a bit for each of its points.
pub(super) const SCREEN_BYTES: usize = (CARD_SCREEN.0 * CARD_SCREEN.1 / 8) as usize;

const PORTS: usize = 4;

/// What the screen of a card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardScreen([u8; SCREEN_BYTES]);

impl CardScreen {
    /// `points` as the game writes them, from the last one to the first: the card is upside down
    /// in the controller.
    pub(super) fn from_raw(points: [u8; SCREEN_BYTES]) -> CardScreen {
        CardScreen(points)
    }

    /// Its points from the top left, row after row: whether each is dark.
    pub fn points(&self) -> impl Iterator<Item = bool> {
        let bytes = self.0.iter().rev();
        bytes.flat_map(|byte| (0..8).map(move |bit| byte >> bit & 1 == 1))
    }
}

/// The screen of the card of each controller that has one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cards([Option<CardScreen>; PORTS]);

impl Cards {
    /// Records what the card of `port` shows, or that it is gone. Returns whether the console
    /// has this port.
    pub(super) fn set(&mut self, port: usize, screen: Option<CardScreen>) -> bool {
        let Some(card) = self.0.get_mut(port) else {
            return false;
        };
        *card = screen;
        true
    }

    /// The cards that are there, in the order of the players.
    pub fn screens(&self) -> impl Iterator<Item = &CardScreen> {
        self.0.iter().flatten()
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A screen whose only dark point is the one at (`x`, `y`).
    pub fn one_point(x: u32, y: u32) -> CardScreen {
        let last = CARD_SCREEN.0 * CARD_SCREEN.1 - 1;
        let bit = last - (y * CARD_SCREEN.0 + x);
        let mut points = [0; SCREEN_BYTES];
        points[(bit / 8) as usize] = 0x80 >> (bit % 8);
        CardScreen::from_raw(points)
    }

    /// Cards in the first controllers.
    pub fn cards(screens: &[CardScreen]) -> Cards {
        let mut cards = Cards::default();
        for (port, &screen) in screens.iter().enumerate() {
            assert!(cards.set(port, Some(screen)));
        }
        cards
    }

    #[test]
    fn the_first_point_a_game_writes_is_the_last_of_the_screen() {
        let mut points = [0; SCREEN_BYTES];
        points[0] = 0x80;
        let dark = |screen: CardScreen| screen.points().position(|dark| dark);
        assert_eq!(dark(CardScreen::from_raw(points)), Some(48 * 32 - 1));
        for (x, y) in [(0, 0), (47, 0), (5, 3), (0, 31)] {
            assert_eq!(dark(one_point(x, y)), Some((y * 48 + x) as usize));
        }
    }

    #[test]
    fn a_card_that_is_gone_leaves_the_others_in_order() {
        let (first, second) = (one_point(0, 0), one_point(1, 0));
        let mut cards = Cards::default();
        assert!(cards.set(2, Some(second)) && cards.set(0, Some(first)));
        assert!(cards.screens().eq([&first, &second]));
        assert!(cards.set(0, None));
        assert!(cards.screens().eq([&second]));
        assert!(!cards.set(PORTS, Some(first)));
    }
}
