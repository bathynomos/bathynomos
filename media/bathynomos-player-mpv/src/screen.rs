//! Has libmpv draw the pictures of a film in memory that the application sees.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_void};
use std::fs::File;
use std::ptr;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use anyhow::Context as _;
use bathynomos_player::film::Told;
use bathynomos_player::surfaces::{COUNT, Shape, Surface};
use bathynomos_player::wire::Wire;
use libmpv2::Mpv;
use libmpv2_sys as sys;
use tracing::error;

/// Draws until it is dropped, which is before the player ends.
pub struct Screen {
    board: Arc<Board>,
    drawer: Option<JoinHandle<()>>,
}

/// What the thread that draws waits for.
#[derive(Default)]
struct Board {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The size that the application asks for, until the surfaces have it.
    asked: Option<(u32, u32)>,
    /// libmpv has something new.
    is_due: bool,
    /// The application looks at those of the last surfaces that are false.
    free: [bool; COUNT],
    surfaces: u64,
    is_over: bool,
}

/// What libmpv draws with.
struct Renderer(*mut sys::mpv_render_context);

// SAFETY: libmpv lets any thread use it, one at a time.
unsafe impl Send for Renderer {}

impl Screen {
    /// Tells `wire` of the pictures of what `mpv` plays. Nothing plays before that.
    pub fn new(mpv: Arc<Mpv>, wire: Arc<Wire>) -> anyhow::Result<Self> {
        let board = Arc::new(Board::default());
        let renderer = Renderer::new(&mpv, &board).context("libmpv draws nothing")?;
        let drawer = {
            let board = Arc::clone(&board);
            thread::Builder::new()
                .name("screen".into())
                .spawn(move || {
                    if let Err(error) = draw(&renderer, &board, &wire) {
                        error!("the film is not drawn any more: {error:#}");
                    }
                    // libmpv wants what draws to end before it does.
                    drop((renderer, mpv));
                })?
        };
        Ok(Self {
            board,
            drawer: Some(drawer),
        })
    }

    pub fn fit(&self, width: u32, height: u32) {
        let mut state = self.board.lock();
        state.asked = (width > 0 && height > 0).then_some((width, height));
        self.board.changed.notify_one();
    }

    pub fn free(&self, surfaces: u64, place: usize) {
        let mut state = self.board.lock();
        if state.surfaces == surfaces
            && let Some(free) = state.free.get_mut(place)
        {
            *free = true;
            self.board.changed.notify_one();
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.board.lock().is_over = true;
        self.board.changed.notify_one();
        if let Some(drawer) = self.drawer.take()
            && drawer.join().is_err()
        {
            error!("what draws the film failed");
        }
    }
}

impl Board {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What is to be done next.
enum Work {
    /// To draw the picture in this place.
    Draw(usize),
    /// To make surfaces of this size.
    Fit(u32, u32),
    End,
}

/// Waits for it.
fn next(board: &Board, has_surfaces: bool) -> Work {
    let mut state = board.lock();
    loop {
        if state.is_over {
            return Work::End;
        }
        if let Some((width, height)) = state.asked.take() {
            return Work::Fit(width, height);
        }
        let free = state.free.iter().position(|free| *free);
        if let Some(place) = free.filter(|_| state.is_due && has_surfaces) {
            state.is_due = false;
            return Work::Draw(place);
        }
        state = board
            .changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

fn draw(renderer: &Renderer, board: &Board, wire: &Wire) -> anyhow::Result<()> {
    let mut surfaces: Option<(Shape, Vec<Surface>)> = None;
    let mut has_drawn = false;
    loop {
        match next(board, surfaces.is_some()) {
            Work::End => return Ok(()),
            Work::Fit(width, height) => {
                let number = surfaces.as_ref().map_or(0, |(shape, _)| shape.number) + 1;
                let shape = Shape {
                    number,
                    width,
                    height,
                };
                let mut made = Vec::new();
                let mut files = Vec::new();
                for _ in 0..COUNT {
                    let (surface, file) = Surface::new(&shape)?;
                    made.push(surface);
                    files.push(file);
                }
                wire.send(&Told::Surfaces(shape), &files)?;
                surfaces = Some((shape, made));
                let mut state = board.lock();
                (state.surfaces, state.free) = (number, [true; COUNT]);
                // The film may be paused: its picture is drawn again at this size.
                state.is_due |= has_drawn;
            }
            Work::Draw(place) => {
                let Some((shape, surfaces)) = &surfaces else {
                    continue;
                };
                // Something else than a picture may be new.
                if !renderer.has_picture() && !has_drawn {
                    continue;
                }
                renderer.draw(shape, &surfaces[place])?;
                has_drawn = true;
                board.lock().free[place] = false;
                wire.send(&Told::Drawn(place), &[] as &[File])?;
            }
        }
    }
}

impl Renderer {
    fn new(mpv: &Mpv, board: &Arc<Board>) -> Result<Self, libmpv2::Error> {
        let mut renderer = ptr::null_mut();
        let mut parameters = [
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                sys::MPV_RENDER_API_TYPE_SW.as_ptr().cast_mut(),
            ),
            END,
        ];
        // SAFETY: the client is valid and outlives what is made, and so do the parameters
        // the call.
        check(unsafe {
            sys::mpv_render_context_create(
                &raw mut renderer,
                mpv.ctx.as_ptr(),
                parameters.as_mut_ptr(),
            )
        })?;
        let renderer = Self(renderer);
        let board = Arc::as_ptr(board).cast_mut().cast();
        // SAFETY: the board outlives the renderer, which the thread that has it drops first.
        unsafe { sys::mpv_render_context_set_update_callback(renderer.0, Some(update), board) };
        Ok(renderer)
    }

    /// Whether there is a new picture, or the same to draw again.
    fn has_picture(&self) -> bool {
        // SAFETY: the renderer is valid.
        let told = unsafe { sys::mpv_render_context_update(self.0) };
        told & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0
    }

    /// Waits for the time of the picture.
    fn draw(&self, shape: &Shape, surface: &Surface) -> Result<(), libmpv2::Error> {
        let side = |side: u32| c_int::try_from(side).unwrap_or(c_int::MAX);
        let mut size = [side(shape.width), side(shape.height)];
        let mut stride = shape.stride();
        let mut parameters = [
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr(),
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                c"rgb0".as_ptr().cast_mut(),
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                &raw mut stride,
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                surface.pixels(),
            ),
            END,
        ];
        // SAFETY: the renderer is valid, the surface has this shape, and every parameter is
        // of the type that libmpv reads.
        check(unsafe { sys::mpv_render_context_render(self.0, parameters.as_mut_ptr()) })
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: nothing uses it any more, and the client still is.
        unsafe { sys::mpv_render_context_free(self.0) };
    }
}

const END: sys::mpv_render_param = parameter(
    sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
    ptr::null_mut::<c_void>(),
);

const fn parameter<T>(kind: sys::mpv_render_param_type, data: *mut T) -> sys::mpv_render_param {
    sys::mpv_render_param {
        type_: kind,
        data: data.cast(),
    }
}

fn check(result: c_int) -> Result<(), libmpv2::Error> {
    if result < 0 {
        Err(libmpv2::Error::Raw(result))
    } else {
        Ok(())
    }
}

/// Called by libmpv, which must not be called from here.
unsafe extern "C" fn update(board: *mut c_void) {
    // SAFETY: it is what was given with this function.
    let board = unsafe { &*board.cast::<Board>() };
    board.lock().is_due = true;
    board.changed.notify_one();
}
