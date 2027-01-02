//! Pictures that the processor draws, in memory that the application sees.

use std::os::fd::OwnedFd;

use bathynomos_player::film::Told;
use bathynomos_player::surfaces::{COUNT, Shape, Surface};
use libmpv2::Mpv;
use libmpv2_sys as sys;

use crate::renderer::{Renderer, parameter};
use crate::screen::{Board, Canvas};

#[derive(Default)]
pub struct Memory(Vec<Surface>);

impl Canvas for Memory {
    fn renderer(&self, mpv: &Mpv, board: &Board) -> anyhow::Result<Renderer> {
        let kind = parameter(
            sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
            sys::MPV_RENDER_API_TYPE_SW.as_ptr().cast_mut(),
        );
        Ok(Renderer::new(mpv, board, &[kind])?)
    }

    fn fit(&mut self, shape: Shape) -> anyhow::Result<(Told, Vec<OwnedFd>)> {
        let mut files = Vec::new();
        self.0.clear();
        for _ in 0..COUNT {
            let (surface, file) = Surface::new(&shape)?;
            self.0.push(surface);
            files.push(file);
        }
        Ok((Told::Surfaces(shape), files))
    }

    fn count(&self) -> usize {
        self.0.len()
    }

    fn draw(&self, renderer: &Renderer, shape: &Shape, place: usize) -> anyhow::Result<()> {
        let mut size = shape.sides();
        let mut stride = shape.stride();
        Ok(renderer.draw(&[
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                size.as_mut_ptr(),
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                // Opaque: with `rgb0`, the last byte of a pixel would be 0.
                c"rgba".as_ptr().cast_mut(),
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                &raw mut stride,
            ),
            parameter(
                sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                self.0[place].pixels(),
            ),
        ])?)
    }
}
