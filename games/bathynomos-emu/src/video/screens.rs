//! The screens of the console, each in a window of its own.

use std::rc::Rc;

use bathynomos_engine::PictureSettings;
use bathynomos_engine_io::egl::Gpu;
use bathynomos_engine_io::screen::Screen;
use bathynomos_engine_io::window::{Configured, WindowError};
use wayland_client::protocol::wl_callback::WlCallback;
use wayland_client::{Dispatch, QueueHandle};

use super::cards::CardWindow;
use super::layout::Rect;
use super::split::TOUCH_SCREEN;
use super::{Cache, Game, Split, Window};
use crate::libretro::{Cards, Frame, FrameFormat, Geometry, HardwareFrame};
use crate::touch::{Mark, Point};

/// The game's picture, and how it is shown.
pub struct Presentation {
    pub format: FrameFormat,
    /// Of the core's whole picture.
    pub geometry: Geometry,
    /// Where the screens are in it, when the console has two.
    pub split: Option<Split>,
    /// Whether the second screen shows those of the memory cards.
    pub memory_cards: bool,
    pub settings: PictureSettings,
    pub game: Game,
    pub cache: Rc<Cache>,
}

/// The frame callback that drives the next frame of the game.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// The screen that asks for it.
    pub screen: usize,
    /// What it bears, to tell it from one asked before.
    pub turn: u32,
}

/// One window for each screen, screen 0 first.
pub struct Screens {
    /// Those of the core's picture.
    windows: Vec<Window>,
    /// The screen after them.
    cards: Option<CardWindow>,
    split: Option<Split>,
    settings: PictureSettings,
}

impl Screens {
    /// Acknowledges the first configure of the toplevel of each screen, and
    /// sets up drawing at their sizes.
    pub fn new(
        gpu: &Rc<Gpu>,
        mut toplevels: Vec<Configured>,
        presentation: &Presentation,
    ) -> Result<Screens, WindowError> {
        let split = presentation.split;
        let cards = (toplevels.pop_if(|_| presentation.memory_cards))
            .map(|toplevel| CardWindow::new(gpu, toplevel, &presentation.cache))
            .transpose()?;
        let windows = toplevels
            .into_iter()
            .enumerate()
            .map(|(screen, toplevel)| {
                let geometry = split.map_or(presentation.geometry, |split| split.geometry(screen));
                let touch_screen = split.is_some() && screen == TOUCH_SCREEN;
                Window::new(gpu, toplevel, geometry, touch_screen, presentation)
            })
            .collect::<Result<Vec<Window>, WindowError>>()?;
        Ok(Screens {
            windows,
            cards,
            split,
            settings: presentation.settings,
        })
    }

    /// Records the size of a toplevel configure of `screen`, applied by its
    /// next `xdg_surface.configure`.
    pub fn request_size(&mut self, screen: usize, width: i32, height: i32) {
        match (self.windows.get_mut(screen), &mut self.cards) {
            (Some(window), _) => window.request_size(width, height),
            (None, Some(cards)) => cards.window.request_size(width, height),
            (None, None) => {}
        }
    }

    /// Applies the configure sequence `serial` of `screen`.
    pub fn configure(&mut self, screen: usize, serial: u32) -> anyhow::Result<()> {
        match (self.windows.get_mut(screen), &mut self.cards) {
            (Some(window), _) => window.configure(serial),
            (None, Some(cards)) => cards.configure(serial),
            (None, None) => Ok(()),
        }
    }

    /// Records the shape of the core's picture. The shape of each of two
    /// screens is the console's, whatever the core says of the whole.
    pub fn set_geometry(&mut self, geometry: Geometry) {
        if self.split.is_none() {
            for window in &mut self.windows {
                window.set_geometry(geometry);
            }
        }
    }

    /// Takes what the memory cards show.
    pub fn set_cards(&mut self, cards: Cards) {
        if let Some(window) = &mut self.cards {
            window.set_cards(cards);
        }
    }

    pub fn settings(&self) -> PictureSettings {
        self.settings
    }

    /// Changes how the picture is drawn, from the next frame drawn.
    pub fn set_settings(&mut self, settings: PictureSettings) {
        self.settings = settings;
    }

    /// Settles what "Original screen" draws, each screen on the output that
    /// `shown_on` gives for it.
    pub fn settle(&mut self, shown_on: impl Fn(usize) -> Screen) {
        for (screen, window) in self.windows.iter_mut().enumerate() {
            window.settle(self.settings, shown_on(screen));
        }
    }

    /// Takes a frame from the core into the GPU, each screen its own part.
    pub fn upload(&mut self, frame: &Frame<'_>) -> anyhow::Result<()> {
        let Some(split) = self.split else {
            return self
                .windows
                .iter_mut()
                .try_for_each(|window| window.upload(frame));
        };
        let regions = split.regions((frame.width, frame.height))?;
        for (window, region) in self.windows.iter_mut().zip(regions) {
            let part = frame
                .region(region.x, region.y, region.width, region.height)
                .ok_or_else(|| anyhow::anyhow!("the core's picture has no part {region}"))?;
            window.upload(&part)?;
        }
        Ok(())
    }

    /// Takes a frame the core drew with the GPU, each screen its own part.
    pub fn copy(&mut self, frame: &HardwareFrame) -> anyhow::Result<()> {
        let Some(split) = self.split else {
            let (width, height) = frame.size;
            let whole = Rect {
                x: 0,
                y: 0,
                width,
                height,
            };
            return self
                .windows
                .iter_mut()
                .try_for_each(|window| window.copy(frame, whole));
        };
        let regions = split.regions(frame.size)?;
        self.windows
            .iter_mut()
            .zip(regions)
            .try_for_each(|(window, region)| window.copy(frame, region))
    }

    /// Tells that one frame of the game passed.
    pub fn frame_passed(&mut self) {
        for window in &mut self.windows {
            window.frame_passed();
        }
    }

    /// Tells that the game is paused on its latest frame.
    pub fn frame_stays(&mut self) {
        for window in &mut self.windows {
            window.frame_stays();
        }
    }

    /// The point (`x`, `y`) of the surface of `screen` in parts of the touch
    /// screen, if it is the one touched.
    pub fn touch_point(&self, screen: usize, x: f64, y: f64) -> Option<Point> {
        (screen == TOUCH_SCREEN).then(|| self.windows[screen].picture_part(self.settings, x, y))
    }

    /// The point `at` of the touch screen as a libretro pointer over the
    /// core's whole picture.
    pub fn pointer(&self, at: Point) -> (i16, i16) {
        self.split.map_or((0, 0), |split| split.pointer(at))
    }

    /// Draws the latest frame on every screen, with `mark` on the touch
    /// screen, and commits them. With `pace`, its screen asks for the frame
    /// callback that drives the next frame: the two screens may be on outputs
    /// of different refresh rates, and the game follows one.
    ///
    /// The commits follow each other once every screen is drawn, so that two
    /// screens on one output show the same frame of the game.
    ///
    /// A frame that still had the former size of a window is drawn again: a paused game has
    /// no next one to correct it.
    pub fn present<D>(
        &mut self,
        queue: &QueueHandle<D>,
        pace: Option<Pace>,
        mark: Option<Mark>,
    ) -> anyhow::Result<()>
    where
        D: Dispatch<WlCallback, u32> + 'static,
    {
        if !self.draw(queue, pace, mark)? {
            self.draw(queue, None, mark)?;
        }
        Ok(())
    }

    /// Draws and commits every screen. Returns whether each had the size of its window.
    fn draw<D>(
        &mut self,
        queue: &QueueHandle<D>,
        pace: Option<Pace>,
        mark: Option<Mark>,
    ) -> anyhow::Result<bool>
    where
        D: Dispatch<WlCallback, u32> + 'static,
    {
        let mut at_size = true;
        for window in &mut self.windows {
            window.draw(self.settings, mark)?;
            at_size &= window.window.is_drawn_at_size()?;
        }
        let turn = |screen| pace.filter(|pace| pace.screen == screen).map(|p| p.turn);
        let cards_turn = turn(self.windows.len());
        let mut drawn_cards = None;
        if let Some(cards) = &mut self.cards
            && cards.draw(cards_turn.is_some())?
        {
            at_size &= !cards.stale;
            drawn_cards = Some(&cards.window);
        }
        for (screen, window) in self.windows.iter().chain(drawn_cards).enumerate() {
            window.window.commit(queue, turn(screen))?;
        }
        Ok(at_size)
    }
}
