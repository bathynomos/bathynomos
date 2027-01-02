//! `bathynomos_remote_display_v1`: the display that another device shows, its
//! pictures and its touches.
//!
//! Its program is on a Wayland display of its own, which has this protocol
//! and `wl_shm` and nothing else, so it reaches neither the seat nor the
//! windows. The pictures are copied into memory that it shares: the access
//! to that memory is `unsafe`, and this module is the only place that takes
//! it.
#![allow(unsafe_code)]

use std::collections::BTreeSet;
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use smithay::backend::input::TouchSlot;
use smithay::reexports::wayland_server::backend::ClientId;
use smithay::reexports::wayland_server::protocol::wl_buffer::WlBuffer;
use smithay::reexports::wayland_server::protocol::wl_shm::Format;
use smithay::reexports::wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
};
use smithay::utils::{Physical, Point, Raw, Size};
use smithay::wayland::shm::{BufferData, ShmState, with_buffer_contents, with_buffer_contents_mut};
use smithay::wayland::socket::ListeningSocketSource;

use crate::accept::Resilient;
use crate::display_source;
use crate::input::monotonic_ms;
use crate::protocols::bathynomos_remote_display::bathynomos_remote_display_manager_v1::{
    self, BathynomosRemoteDisplayManagerV1,
};
use crate::protocols::bathynomos_remote_display::bathynomos_remote_display_v1::{
    self, BathynomosRemoteDisplayV1,
};
use crate::remote;
use crate::state::{Bathynomos, State};

/// Name of its Wayland socket in `$XDG_RUNTIME_DIR`.
const SOCKET_NAME: &str = "wayland-bathynomos-remote";

const VERSION: u32 = 1;
const MAX_SIDE: u32 = 4096;
const MAX_FINGERS: u32 = 32;
const BYTES_PER_PIXEL: usize = 4;

/// The slots of its fingers start here, above those of the touch screens of
/// the machine.
const FIRST_SLOT: u32 = 0x1000_0000;

/// Opens the socket, and returns the handle with which events are flushed.
pub fn listen(bathynomos: &Bathynomos) -> anyhow::Result<DisplayHandle> {
    let display: Display<State> = Display::new()?;
    let mut handle = display.handle();
    ShmState::new::<State>(&handle, Vec::new());
    handle.create_global::<State, BathynomosRemoteDisplayManagerV1, ()>(VERSION, ());
    let clients = handle.clone();
    let socket = Resilient::new(ListeningSocketSource::with_name(SOCKET_NAME)?, SOCKET_NAME);
    bathynomos
        .loop_handle
        .insert_source(socket, move |stream: UnixStream, _, _| {
            if let Err(error) = handle.insert_client(stream, Arc::new(())) {
                tracing::warn!(%error, "rejected a client of the remote display");
            }
        })
        .map_err(|e| e.error)?;
    display_source::insert(&bathynomos.loop_handle, display)?;
    Ok(clients)
}

/// A picture that the program asked for.
pub struct Capture {
    object: BathynomosRemoteDisplayV1,
    buffer: WlBuffer,
    size: Size<i32, Physical>,
}

impl Capture {
    /// None if `buffer` cannot hold a picture.
    fn new(object: &BathynomosRemoteDisplayV1, buffer: WlBuffer) -> Option<Capture> {
        let size = with_buffer_contents(&buffer, |_, length, data| picture_size(length, &data));
        Some(Capture {
            object: object.clone(),
            buffer,
            size: size.ok().flatten()?,
        })
    }

    pub fn size(&self) -> Size<i32, Physical> {
        self.size
    }

    /// Copies `picture`, whose rows of `size` follow one another, in the
    /// buffer. Memory that the program took back is a protocol error, which
    /// smithay posts.
    pub fn write(&self, picture: &[u8]) -> anyhow::Result<()> {
        let fits = with_buffer_contents_mut(&self.buffer, |memory, length, data| {
            if picture_size(length, &data) != Some(self.size) {
                return false;
            }
            let row = self.size.w as usize * BYTES_PER_PIXEL;
            let rows = picture.chunks_exact(row).take(self.size.h as usize);
            for (line, pixels) in rows.enumerate() {
                let start = data.offset as usize + line * data.stride as usize;
                // SAFETY: `memory` is valid for `length` bytes, in which
                // `picture_size` found room for every row of the picture, and
                // `pixels` is our own memory.
                unsafe {
                    memory
                        .add(start)
                        .copy_from_nonoverlapping(pixels.as_ptr(), row)
                };
            }
            true
        })?;
        anyhow::ensure!(fits, "the buffer holds the picture no longer");
        Ok(())
    }

    /// Tells the program whether the picture was drawn and written.
    pub fn finish(self, is_drawn: bool) {
        if is_drawn {
            self.object.ready();
        } else {
            self.object.failed();
        }
    }
}

/// The size of the picture that a buffer of `data` holds in a pool of
/// `length` bytes, if it is one that a picture can be copied to.
fn picture_size(length: usize, data: &BufferData) -> Option<Size<i32, Physical>> {
    let side = |side: i32| usize::try_from(side).ok().filter(|side| *side > 0);
    let (width, height) = (side(data.width)?, side(data.height)?);
    let offset = usize::try_from(data.offset).ok()?;
    let stride = side(data.stride)?;
    let row = width.checked_mul(BYTES_PER_PIXEL)?;
    let end = stride
        .checked_mul(height - 1)?
        .checked_add(offset)?
        .checked_add(row)?;
    let fits = data.format == Format::Xrgb8888
        && width.max(height) <= MAX_SIDE as usize
        && stride >= row
        && end <= length;
    fits.then(|| (data.width, data.height).into())
}

/// Data of a `bathynomos_remote_display_v1`.
pub struct DisplayData {
    /// False for one that was refused, whose client is disconnected.
    connected: bool,
    size: Size<i32, Physical>,
    fingers: Mutex<BTreeSet<u32>>,
}

impl DisplayData {
    fn fingers(&self) -> MutexGuard<'_, BTreeSet<u32>> {
        self.fingers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The point from 0 to 1 across the display.
    fn point(&self, x: f64, y: f64) -> Point<f64, Raw> {
        let across = |position: f64, side: i32| (position / f64::from(side)).clamp(0.0, 1.0);
        Point::from((across(x, self.size.w), across(y, self.size.h)))
    }
}

fn slot(finger: u32) -> TouchSlot {
    Some(FIRST_SLOT + finger).into()
}

impl GlobalDispatch<BathynomosRemoteDisplayManagerV1, ()> for State {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<BathynomosRemoteDisplayManagerV1>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init(resource, ());
    }
}

impl Dispatch<BathynomosRemoteDisplayManagerV1, ()> for State {
    fn request(
        state: &mut Self,
        _client: &Client,
        manager: &BathynomosRemoteDisplayManagerV1,
        request: bathynomos_remote_display_manager_v1::Request,
        _data: &(),
        _handle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            bathynomos_remote_display_manager_v1::Request::Destroy => {}
            bathynomos_remote_display_manager_v1::Request::CreateDisplay {
                display,
                width,
                height,
            } => {
                let size = Size::from((width as i32, height as i32));
                let sides = 1..=MAX_SIDE;
                let in_range = sides.contains(&width) && sides.contains(&height);
                let connected = in_range && state.remote.is_none();
                let data = DisplayData {
                    connected,
                    size,
                    fingers: Mutex::default(),
                };
                data_init.init(display, data);
                if connected {
                    state.connect_remote_display(size);
                } else if in_range {
                    manager.post_error(
                        bathynomos_remote_display_manager_v1::Error::DisplayExists,
                        "there is a remote display already",
                    );
                } else {
                    manager.post_error(
                        bathynomos_remote_display_manager_v1::Error::Size,
                        format!("no display is {width}x{height}"),
                    );
                }
            }
        }
    }
}

impl Dispatch<BathynomosRemoteDisplayV1, DisplayData> for State {
    fn request(
        state: &mut Self,
        _client: &Client,
        object: &BathynomosRemoteDisplayV1,
        request: bathynomos_remote_display_v1::Request,
        display: &DisplayData,
        _handle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        let refuse_finger = |finger: u32| {
            object.post_error(
                bathynomos_remote_display_v1::Error::Finger,
                format!("finger {finger} cannot do that"),
            );
        };
        match request {
            bathynomos_remote_display_v1::Request::Destroy => {}
            bathynomos_remote_display_v1::Request::Capture { buffer } => {
                let Some(capture) = Capture::new(object, buffer) else {
                    object.post_error(
                        bathynomos_remote_display_v1::Error::Buffer,
                        "the buffer cannot hold a picture",
                    );
                    return;
                };
                if !state.capture_remote_display(capture) {
                    object.post_error(
                        bathynomos_remote_display_v1::Error::CapturePending,
                        "a capture waits for its picture already",
                    );
                }
            }
            bathynomos_remote_display_v1::Request::TouchDown { finger, x, y } => {
                if finger >= MAX_FINGERS || !display.fingers().insert(finger) {
                    refuse_finger(finger);
                    return;
                }
                // As on the touch screens of the machine, no finger lands while another
                // session has it.
                if state.backend.is_active() {
                    let point = display.point(x, y);
                    state.touch_down(remote::NAME, slot(finger), point, monotonic_ms());
                }
            }
            bathynomos_remote_display_v1::Request::TouchMotion { finger, x, y } => {
                if !display.fingers().contains(&finger) {
                    refuse_finger(finger);
                    return;
                }
                state.touch_motion(slot(finger), display.point(x, y), monotonic_ms());
            }
            bathynomos_remote_display_v1::Request::TouchUp { finger } => {
                if !display.fingers().remove(&finger) {
                    refuse_finger(finger);
                    return;
                }
                state.touch_up(slot(finger), monotonic_ms());
            }
            bathynomos_remote_display_v1::Request::TouchFrame => state.touch_frame(),
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: ClientId,
        _object: &BathynomosRemoteDisplayV1,
        display: &DisplayData,
    ) {
        if display.connected {
            state.disconnect_remote_display();
        }
    }
}
