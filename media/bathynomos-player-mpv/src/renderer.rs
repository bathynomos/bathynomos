//! What libmpv draws with.

#![allow(unsafe_code)]

use std::ffi::{c_int, c_void};
use std::ptr;

use libmpv2::Mpv;
use libmpv2_sys as sys;

use crate::screen::Board;

/// Dropped before the player that it is made of ends.
pub struct Renderer(*mut sys::mpv_render_context);

impl Renderer {
    /// Draws what `mpv` plays, and tells the `board` when something is new. The parameters are
    /// of the types that libmpv reads, here and in [`Self::draw`].
    pub fn new(
        mpv: &Mpv,
        board: &Board,
        parameters: &[sys::mpv_render_param],
    ) -> Result<Self, libmpv2::Error> {
        let mut renderer = ptr::null_mut();
        let mut parameters = [parameters, &[END]].concat();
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
        let board = ptr::from_ref(board).cast_mut().cast();
        // SAFETY: the thread that has the renderer keeps the board until it has dropped it.
        unsafe { sys::mpv_render_context_set_update_callback(renderer.0, Some(update), board) };
        Ok(renderer)
    }

    /// Whether there is a new picture, or the same to draw again.
    pub fn has_picture(&self) -> bool {
        // SAFETY: the renderer is valid.
        let told = unsafe { sys::mpv_render_context_update(self.0) };
        told & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0
    }

    /// Waits for the time of the picture.
    pub fn draw(&self, parameters: &[sys::mpv_render_param]) -> Result<(), libmpv2::Error> {
        let mut parameters = [parameters, &[END]].concat();
        // SAFETY: the renderer is valid, and the parameters outlive the call.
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

pub const fn parameter<T>(kind: sys::mpv_render_param_type, data: *mut T) -> sys::mpv_render_param {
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
    board.tell_due();
}
