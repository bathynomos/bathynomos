//! A fullscreen toplevel that the GPU draws to.

use std::rc::Rc;

use anyhow::Context as _;
use wayland_client::protocol::wl_callback::WlCallback;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Dispatch, QueueHandle};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel};

use crate::egl::{Gpu, Surface};

/// A toplevel whose first configure has arrived, before it can draw.
pub struct Configured {
    pub surface: WlSurface,
    pub xdg_surface: xdg_surface::XdgSurface,
    pub toplevel: xdg_toplevel::XdgToplevel,
    /// Size of the toplevel configure, zero when the compositor leaves it
    /// to the client.
    pub requested: (u32, u32),
    pub serial: u32,
}

/// Why the window cannot draw.
#[derive(Debug, thiserror::Error)]
pub enum WindowError {
    #[error("the GPU cannot draw the game: {0:#}")]
    Gpu(anyhow::Error),
    #[error(transparent)]
    Other(#[from] anyhow::Error),
}

struct Toplevel {
    surface: WlSurface,
    xdg_surface: xdg_surface::XdgSurface,
    toplevel: xdg_toplevel::XdgToplevel,
}

impl Drop for Toplevel {
    fn drop(&mut self) {
        self.toplevel.destroy();
        self.xdg_surface.destroy();
        self.surface.destroy();
    }
}

/// The toplevel of one screen.
// Fields drop in order: the EGL surface goes before the Wayland surface it
// draws into.
pub struct Window {
    surface: Surface,
    toplevel: Toplevel,
    /// Size from the latest toplevel configure; zero lets the window pick.
    requested: (u32, u32),
    size: (u32, u32),
}

impl Window {
    /// Acknowledges the first configure and sets up drawing at its size, or at
    /// the `native` one of the game when the compositor gives none.
    pub fn new(
        gpu: &Rc<Gpu>,
        configured: Configured,
        native: (u32, u32),
    ) -> Result<Window, WindowError> {
        let size = window_size(configured.requested, native);
        let (width, height) = to_i32(size)?;
        configured.xdg_surface.ack_configure(configured.serial);
        let surface =
            Surface::new(gpu, &configured.surface, width, height).map_err(WindowError::Gpu)?;
        Ok(Window {
            surface,
            toplevel: Toplevel {
                surface: configured.surface,
                xdg_surface: configured.xdg_surface,
                toplevel: configured.toplevel,
            },
            requested: configured.requested,
            size,
        })
    }

    /// Records the size of a toplevel configure, applied by the next
    /// `xdg_surface.configure`.
    pub fn request_size(&mut self, width: i32, height: i32) {
        self.requested = (
            u32::try_from(width).unwrap_or(0),
            u32::try_from(height).unwrap_or(0),
        );
    }

    /// Applies the configure sequence `serial`; the frames drawn after the next
    /// commit have the new size.
    pub fn configure(&mut self, serial: u32, native: (u32, u32)) -> anyhow::Result<()> {
        self.toplevel.xdg_surface.ack_configure(serial);
        let size = window_size(self.requested, native);
        if size != self.size {
            let (width, height) = to_i32(size)?;
            self.surface.resize(width, height);
            self.size = size;
        }
        Ok(())
    }

    /// In pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The context's functions, for objects that delete themselves with them.
    pub fn gl(&self) -> &Rc<glow::Context> {
        self.surface.gl()
    }

    /// Has the context draw to this window.
    pub fn make_current(&self) -> anyhow::Result<()> {
        self.surface.make_current()
    }

    /// Whether the frame drawn has the size of the window. The first one after a
    /// configure may still have the former size.
    pub fn is_drawn_at_size(&self) -> anyhow::Result<bool> {
        Ok(self.surface.drawn_size()? == to_i32(self.size)?)
    }

    /// Commits the frame drawn. With a `turn`, asks first for the frame callback
    /// that drives the next frame, which bears it.
    pub fn commit<D>(&self, queue: &QueueHandle<D>, turn: Option<u32>) -> anyhow::Result<()>
    where
        D: Dispatch<WlCallback, u32> + 'static,
    {
        if let Some(turn) = turn {
            self.toplevel.surface.frame(queue, turn);
        }
        self.surface.swap()
    }
}

/// A fullscreen toplevel always gets the output size; without one, the
/// game's native size is the only meaningful choice.
fn window_size(requested: (u32, u32), native: (u32, u32)) -> (u32, u32) {
    match requested {
        (0, _) | (_, 0) => (native.0.max(1), native.1.max(1)),
        size => size,
    }
}

fn to_i32(size: (u32, u32)) -> anyhow::Result<(i32, i32)> {
    Ok((
        i32::try_from(size.0).context("window width")?,
        i32::try_from(size.1).context("window height")?,
    ))
}
