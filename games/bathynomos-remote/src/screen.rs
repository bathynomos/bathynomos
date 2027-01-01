//! The window, and what draws the pictures in it.
#![allow(unsafe_code)]

use std::rc::Rc;

use bathynomos_decoder::Picture;
use bathynomos_engine_io::egl::Gpu;
use bathynomos_engine_io::wayland::Events;
use bathynomos_engine_io::window::{Configured, Window, WindowError};
use wayland_client::QueueHandle;

use crate::painter::Painter;

/// The size of a window to which the compositor gives none.
const DEFAULT_SIZE: (u32, u32) = (1280, 720);

pub struct Screen {
    // Dropped before the window, on which its context is current.
    painter: Painter,
    window: Window,
}

impl Screen {
    pub fn new(gpu: &Rc<Gpu>, configured: Configured) -> Result<Self, WindowError> {
        let window = Window::new(gpu, configured, DEFAULT_SIZE)?;
        // SAFETY: making the window has its context current, on the only window there is. It is
        // made so again before the painter is used, and stays so until after it is dropped.
        let painter = unsafe { Painter::new(Rc::clone(window.gl()), gpu.display()) };
        Ok(Self {
            painter: painter.map_err(WindowError::Gpu)?,
            window,
        })
    }

    /// In pixels.
    pub fn size(&self) -> (u32, u32) {
        self.window.size()
    }

    pub fn request_size(&mut self, width: i32, height: i32) {
        self.window.request_size(width, height);
    }

    pub fn configure(&mut self, serial: u32) -> anyhow::Result<()> {
        self.window.configure(serial, DEFAULT_SIZE)
    }

    /// Takes the picture to draw from now on.
    pub fn show(&mut self, picture: Picture) -> anyhow::Result<()> {
        self.window.make_current()?;
        self.painter.show(picture)
    }

    /// Draws the last picture and commits it. With `paced`, the compositor is asked to say when
    /// it wants the next one.
    pub fn present(&self, queue: &QueueHandle<Events>, paced: bool) -> anyhow::Result<()> {
        self.window.make_current()?;
        self.painter.draw(self.window.size())?;
        self.window.commit(queue, paced.then_some(0))
    }
}
