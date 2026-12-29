//! A fullscreen window, drawn by the processor, which is white and one text field, or plays videos.

use std::collections::VecDeque;
use std::fs::File;
use std::io::Write as _;
use std::os::fd::AsFd as _;

use anyhow::{Context, Result, anyhow};
use rustix::fs::MemfdFlags;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_buffer::WlBuffer,
    wl_callback::{self, WlCallback},
    wl_compositor::WlCompositor,
    wl_keyboard::{self, KeyState, WlKeyboard},
    wl_registry::WlRegistry,
    wl_seat::{self, WlSeat},
    wl_shm,
    wl_shm::WlShm,
    wl_shm_pool::WlShmPool,
    wl_surface::WlSurface,
    wl_touch::{self, WlTouch},
};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::text_input::zv3::client::{
    zwp_text_input_manager_v3::ZwpTextInputManagerV3,
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};

const BYTES_PER_PIXEL: i32 = 4;

const WHITE: u32 = 0x00FF_FFFF;

/// The code of the Enter key in a `wl_keyboard`.
const ENTER: u32 = 28;

/// What the window takes from the player.
pub enum Input<'a> {
    /// Text, in one field; the function is called with what is typed.
    Text(&'a mut dyn FnMut(&str) -> Result<()>),
    /// A video, played at once. A tap of a finger plays the one that the function gives, and
    /// closes the window once it gives none.
    Videos(Vec<u32>, &'a mut dyn FnMut() -> Result<Option<Vec<u32>>>),
}

struct Window {
    /// Whether the window waits for the seat to have a touch screen.
    awaits_touch: bool,
    shm: WlShm,
    surface: WlSurface,
    /// The size to draw next, in pixels.
    size: (i32, i32),
    configured: Result<bool>,
    /// The text of the field that the compositor has not applied yet.
    committed: String,
    /// What was typed and not yet told, Enter as a new line.
    typed: String,
    /// The colour of the picture, and those of the frames to show after it.
    colour: u32,
    frames: VecDeque<u32>,
    tapped: bool,
    closed: bool,
}

/// Shows the window until the compositor or the player closes it, and calls `shown` once its
/// first picture is with the compositor.
pub fn show(mut input: Input<'_>, shown: impl FnOnce() -> Result<()>) -> Result<()> {
    let connection = Connection::connect_to_env().context("no Wayland compositor")?;
    let (globals, mut queue) = registry_queue_init::<Window>(&connection)?;
    let handle = queue.handle();
    let compositor: WlCompositor = globals.bind(&handle, 1..=4, ())?;
    let shell: XdgWmBase = globals.bind(&handle, 1..=1, ())?;
    let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
    if let Input::Text(_) = input {
        seat.get_keyboard(&handle, ());
        let text_inputs: ZwpTextInputManagerV3 = globals.bind(&handle, 1..=1, ())?;
        text_inputs.get_text_input(&seat, &handle, ());
    }
    let surface = compositor.create_surface(&handle, ());
    let toplevel = shell
        .get_xdg_surface(&surface, &handle, ())
        .get_toplevel(&handle, ());
    toplevel.set_title("Test program".to_owned());
    toplevel.set_fullscreen(None);
    surface.commit();

    let mut window = Window {
        awaits_touch: matches!(input, Input::Videos(..)),
        shm: globals.bind(&handle, 1..=1, ())?,
        surface,
        size: (1280, 720),
        configured: Ok(false),
        committed: String::new(),
        typed: String::new(),
        colour: WHITE,
        frames: match &mut input {
            Input::Videos(first, _) => std::mem::take(first).into(),
            Input::Text(_) => VecDeque::new(),
        },
        tapped: false,
        closed: false,
    };
    while !std::mem::replace(&mut window.configured, Ok(false))? {
        queue.blocking_dispatch(&mut window)?;
    }
    queue.roundtrip(&mut window)?;
    shown()?;
    while !window.closed {
        queue.blocking_dispatch(&mut window)?;
        std::mem::replace(&mut window.configured, Ok(false))?;
        let text = std::mem::take(&mut window.typed);
        if let Input::Text(typed) = &mut input
            && !text.is_empty()
        {
            typed(&text)?;
        }
        if std::mem::take(&mut window.tapped)
            && let Input::Videos(_, next) = &mut input
        {
            match next()? {
                Some(frames) => {
                    window.frames = frames.into();
                    window.draw(&handle)?;
                }
                None => window.closed = true,
            }
        }
    }
    Ok(())
}

impl Window {
    /// Draws the next frame, and asks to be told when to draw the one after it.
    fn draw(&mut self, handle: &QueueHandle<Self>) -> Result<()> {
        if let Some(colour) = self.frames.pop_front() {
            self.colour = colour;
        }
        let (width, height) = self.size;
        let length = width
            .checked_mul(height * BYTES_PER_PIXEL)
            .ok_or_else(|| anyhow!("a window of {width}x{height}"))?;
        let mut pixels = File::from(rustix::fs::memfd_create("picture", MemfdFlags::CLOEXEC)?);
        let size = usize::try_from(length / BYTES_PER_PIXEL)?;
        pixels.write_all(&self.colour.to_le_bytes().repeat(size))?;
        let pool = self.shm.create_pool(pixels.as_fd(), length, handle, ());
        let stride = width * BYTES_PER_PIXEL;
        let format = wl_shm::Format::Xrgb8888;
        let buffer = pool.create_buffer(0, width, height, stride, format, handle, ());
        pool.destroy();
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface.damage_buffer(0, 0, width, height);
        if !self.frames.is_empty() {
            self.surface.frame(handle, ());
        }
        self.surface.commit();
        Ok(())
    }
}

impl Dispatch<XdgSurface, ()> for Window {
    fn event(
        window: &mut Self,
        surface: &XdgSurface,
        event: xdg_surface::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            surface.ack_configure(serial);
            window.configured = window.draw(handle).map(|()| true);
        }
    }
}

impl Dispatch<XdgToplevel, ()> for Window {
    fn event(
        window: &mut Self,
        _: &XdgToplevel,
        event: xdg_toplevel::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                window.size = (width, height);
            }
            xdg_toplevel::Event::Close => window.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Window {
    fn event(
        window: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
            && capabilities.contains(wl_seat::Capability::Touch)
            && std::mem::take(&mut window.awaits_touch)
        {
            seat.get_touch(handle, ());
        }
    }
}

impl Dispatch<WlTouch, ()> for Window {
    fn event(
        window: &mut Self,
        _: &WlTouch,
        event: wl_touch::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_touch::Event::Up { .. } = event {
            window.tapped = true;
        }
    }
}

impl Dispatch<WlCallback, ()> for Window {
    fn event(
        window: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        (): &(),
        _: &Connection,
        handle: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event
            && let Err(error) = window.draw(handle)
        {
            window.configured = Err(error);
        }
    }
}

impl Dispatch<XdgWmBase, ()> for Window {
    fn event(
        _: &mut Self,
        shell: &XdgWmBase,
        event: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            shell.pong(serial);
        }
    }
}

impl Dispatch<ZwpTextInputV3, ()> for Window {
    fn event(
        window: &mut Self,
        text_input: &ZwpTextInputV3,
        event: zwp_text_input_v3::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwp_text_input_v3::Event::Enter { .. } => {
                text_input.enable();
                text_input.commit();
            }
            zwp_text_input_v3::Event::Leave { .. } => {
                text_input.disable();
                text_input.commit();
            }
            zwp_text_input_v3::Event::CommitString { text } => {
                window.committed = text.unwrap_or_default();
            }
            zwp_text_input_v3::Event::Done { .. } => {
                window.typed.extend(window.committed.drain(..))
            }
            _ => {}
        }
    }
}

impl Dispatch<WlKeyboard, ()> for Window {
    fn event(
        window: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_keyboard::Event::Key {
            key: ENTER,
            state: WEnum::Value(KeyState::Pressed),
            ..
        } = event
        {
            window.typed.push('\n');
        }
    }
}

impl Dispatch<WlBuffer, ()> for Window {
    fn event(
        _: &mut Self,
        buffer: &WlBuffer,
        _: wayland_client::protocol::wl_buffer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Released, its one event: each picture has a buffer of its own.
        buffer.destroy();
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Window {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Window: WlCompositor);
delegate_noop!(Window: WlShmPool);
delegate_noop!(Window: ZwpTextInputManagerV3);
delegate_noop!(Window: ignore WlShm);
delegate_noop!(Window: ignore WlSurface);
