//! The screens of the memory cards, together on the second screen of the game.

use std::rc::Rc;

use bathynomos_engine::{Picture, PictureSettings, Surround};
use bathynomos_engine_io::egl::Gpu;
use bathynomos_engine_io::window::{Configured, WindowError};

use super::{Cache, Game, Presentation, Window};
use crate::libretro::{CARD_SCREEN, Cards, Frame, FrameFormat, Geometry, PixelFormat};

/// The screen of a card is a greenish glass without a light, whose dark points are blue: the
/// colours that Flycast gives them.
const LIGHT: u32 = 0x0087_A186;
const DARK: u32 = 0x0032_365D;
const BLACK: u32 = 0;

/// Between two cards, in their own points.
const GAP: u32 = 2;

const FORMAT: PixelFormat = PixelFormat::Xrgb8888;

/// The points stay points, whatever the player chose for the picture of the game.
const SETTINGS: PictureSettings = PictureSettings {
    picture: Picture::Sharp,
    surround: Surround::Black,
    fill_screen: false,
};

/// The window of the cards. It is drawn when something in it changes, and not at each frame of
/// the game.
pub struct CardWindow {
    pub(super) window: Window,
    cards: Cards,
    /// What the window shows is not the latest, or not at its size.
    pub(super) stale: bool,
}

impl CardWindow {
    pub fn new(
        gpu: &Rc<Gpu>,
        configured: Configured,
        cache: &Rc<Cache>,
    ) -> Result<CardWindow, WindowError> {
        let geometry = geometry(CARD_SCREEN);
        let presentation = Presentation {
            format: FrameFormat::Memory(FORMAT),
            geometry,
            split: None,
            memory_cards: false,
            settings: SETTINGS,
            game: Game::new(None, 0.0),
            cache: Rc::clone(cache),
        };
        Ok(CardWindow {
            window: Window::new(gpu, configured, geometry, false, &presentation)?,
            cards: Cards::default(),
            stale: true,
        })
    }

    pub fn configure(&mut self, serial: u32) -> anyhow::Result<()> {
        self.stale = true;
        self.window.configure(serial)
    }

    pub fn set_cards(&mut self, cards: Cards) {
        self.stale |= cards != self.cards;
        self.cards = cards;
    }

    /// Draws the cards if something changed, or if the picture is `asked` for. Returns whether
    /// there is one to commit.
    pub fn draw(&mut self, asked: bool) -> anyhow::Result<bool> {
        if !self.stale && !asked {
            return Ok(false);
        }
        let picture = Sheet::new(&self.cards, self.window.window.size());
        self.window.set_geometry(geometry(picture.size));
        self.window.window.make_current()?;
        self.window
            .renderer
            .upload(self.window.window.gl(), &picture.frame())?;
        self.window.draw(SETTINGS, None)?;
        self.stale = !self.window.window.is_drawn_at_size()?;
        Ok(true)
    }
}

fn geometry((width, height): (u32, u32)) -> Geometry {
    Geometry {
        width,
        height,
        max_width: width,
        max_height: height,
        aspect: width as f32 / height as f32,
    }
}

/// The screens of the cards in one picture, in the order of the players.
struct Sheet {
    size: (u32, u32),
    pixels: Vec<u8>,
}

impl Sheet {
    /// In the number of columns that shows them the largest in a `window` of pixels. Without a
    /// card it is black.
    fn new(cards: &Cards, window: (u32, u32)) -> Sheet {
        let screens: Vec<_> = cards.screens().collect();
        let count = screens.len().max(1) as u32;
        let size = |columns: u32| {
            let span = |cards: u32, length: u32| cards * (length + GAP) - GAP;
            let rows = count.div_ceil(columns);
            (span(columns, CARD_SCREEN.0), span(rows, CARD_SCREEN.1))
        };
        let scale = |columns: u32| {
            let (width, height) = size(columns);
            let across = f64::from(window.0) / f64::from(width);
            across.min(f64::from(window.1) / f64::from(height))
        };
        let columns = (1..=count)
            .max_by(|&one, &other| scale(one).total_cmp(&scale(other)))
            .unwrap_or(1);
        let (width, height) = size(columns);
        let mut pixels = vec![BLACK; (width * height) as usize];
        for (index, screen) in (0..).zip(screens) {
            let left = index % columns * (CARD_SCREEN.0 + GAP);
            let top = index / columns * (CARD_SCREEN.1 + GAP);
            for (point, dark) in (0..).zip(screen.points()) {
                let (x, y) = (left + point % CARD_SCREEN.0, top + point / CARD_SCREEN.0);
                pixels[(y * width + x) as usize] = if dark { DARK } else { LIGHT };
            }
        }
        Sheet {
            size: (width, height),
            pixels: pixels.into_iter().flat_map(u32::to_ne_bytes).collect(),
        }
    }

    fn frame(&self) -> Frame<'_> {
        let (width, height) = self.size;
        Frame {
            pixels: &self.pixels,
            width,
            height,
            pitch: width as usize * FORMAT.bytes_per_pixel(),
            format: FORMAT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libretro::card_screens::{cards, one_point};

    fn pixel(sheet: &Sheet, x: u32, y: u32) -> u32 {
        let at = 4 * (y * sheet.size.0 + x) as usize;
        u32::from_ne_bytes(sheet.pixels[at..at + 4].try_into().unwrap_or_default())
    }

    #[test]
    fn one_card_has_the_whole_picture() {
        let sheet = Sheet::new(&cards(&[one_point(5, 3)]), (480, 1080));
        assert_eq!(sheet.size, CARD_SCREEN);
        let dark = (0..48 * 32).filter(|at| pixel(&sheet, at % 48, at / 48) == DARK);
        assert_eq!(dark.collect::<Vec<_>>(), [3 * 48 + 5]);
        assert_eq!(pixel(&sheet, 0, 0), LIGHT);
    }

    #[test]
    fn several_cards_go_where_they_are_the_largest() {
        let size = |count: u32, window| {
            let screens: Vec<_> = (0..count).map(|_| one_point(0, 0)).collect();
            Sheet::new(&cards(&screens), window).size
        };
        // Beside the game, then on a display of their own.
        assert_eq!(size(2, (480, 1080)), (48, 66));
        assert_eq!(size(4, (480, 1080)), (48, 134));
        assert_eq!(size(4, (1280, 800)), (98, 66));
        // Under the game.
        assert_eq!(size(3, (800, 320)), (148, 32));
    }

    #[test]
    fn the_cards_follow_the_order_of_the_players_on_black() {
        let screens = [0, 1, 2].map(|x| one_point(x, 0));
        let sheet = Sheet::new(&cards(&screens), (1280, 800));
        assert_eq!(sheet.size, (98, 66));
        for (x, y) in [(0, 0), (50 + 1, 0), (2, 34)] {
            assert_eq!(pixel(&sheet, x, y), DARK, "{x} {y}");
        }
        for (x, y) in [(48, 0), (0, 32), (50, 34), (97, 65)] {
            assert_eq!(pixel(&sheet, x, y), BLACK, "{x} {y}");
        }
    }

    #[test]
    fn without_a_card_nothing_is_lit() {
        let sheet = Sheet::new(&Cards::default(), (480, 1080));
        assert!(sheet.pixels.iter().all(|&byte| byte == 0));
    }
}
