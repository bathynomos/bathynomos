//! Pictures that the chip draws, in memory of its own that the application draws from.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::fs::File;
use std::os::fd::{AsRawFd as _, OwnedFd};
use std::{mem, ptr};

use anyhow::{Context as _, bail, ensure};
use bathynomos_player::film::Told;
use bathynomos_player::surfaces::{COUNT_ON_CHIP, Layout, Plane, Shape};
use gbm::{BufferObject, BufferObjectFlags, Device, Format, Modifier};
use glow::HasContext as _;
use khronos_egl as egl;
use libmpv2::Mpv;
use libmpv2_sys as sys;

use crate::renderer::{Renderer, parameter};
use crate::screen::{Board, Canvas};

/// `EGL_PLATFORM_GBM_KHR`, from `EGL_KHR_platform_gbm`.
const PLATFORM_GBM: egl::Enum = 0x31D7;
/// `EGL_NATIVE_PIXMAP_KHR`, from `EGL_KHR_image_pixmap`.
const NATIVE_PIXMAP: egl::Enum = 0x30B0;
/// What the chip may take to draw a picture, in nanoseconds.
const LONGEST: i32 = 1_000_000_000;

type Egl = egl::Instance<egl::Static>;
/// `glEGLImageTargetTexture2DOES`, from `GL_OES_EGL_image`.
type ImageToTexture = unsafe extern "system" fn(u32, *mut c_void);

/// The functions of OpenGL are called on the thread that made it, where its context is
/// current until it is dropped.
pub struct Chip {
    gl: glow::Context,
    image_to_texture: ImageToTexture,
    targets: Vec<Target>,
    display: Display,
    /// What decodes opens the chip through its file too. The display is of it: it is closed
    /// last.
    device: Device<File>,
}

/// Its contexts end with it.
struct Display {
    egl: Egl,
    it: egl::Display,
}

impl Drop for Display {
    fn drop(&mut self) {
        // What fails here ends with the process.
        let _ = self.egl.make_current(self.it, None, None, None);
        let _ = self.egl.terminate(self.it);
    }
}

/// A picture, and what has it drawn on.
struct Target {
    texture: glow::Texture,
    framebuffer: glow::Framebuffer,
    buffer: BufferObject<()>,
}

impl Chip {
    /// The one with this render node.
    pub fn open(node: &str) -> anyhow::Result<Self> {
        let device = Device::new(File::options().read(true).write(true).open(node)?)?;
        let egl = Egl::new(egl::Static);
        let native = gbm::AsRaw::as_raw(&device).cast_mut().cast();
        // SAFETY: the device is valid, and closed after the display: here it is made before, and
        // in what is given it comes last.
        let display =
            unsafe { egl.get_platform_display(PLATFORM_GBM, native, &[egl::ATTRIB_NONE]) }?;
        let owned = Display { egl, it: display };
        let egl = &owned.egl;
        egl.initialize(display)?;
        let extensions = egl.query_string(Some(display), egl::EXTENSIONS)?;
        let extensions = extensions.to_string_lossy();
        for needed in ["EGL_KHR_surfaceless_context", "EGL_KHR_image_pixmap"] {
            ensure!(
                extensions.split(' ').any(|it| it == needed),
                "the driver has no {needed}"
            );
        }
        egl.bind_api(egl::OPENGL_ES_API)?;
        let wanted = [egl::RENDERABLE_TYPE, egl::OPENGL_ES3_BIT, egl::NONE];
        let config = egl
            .choose_first_config(display, &wanted)?
            .context("the driver has no OpenGL ES 3")?;
        let version = [egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE];
        let context = egl.create_context(display, config, None, &version)?;
        egl.make_current(display, None, None, Some(context))?;
        // SAFETY: the context is current, and the functions are those of this driver.
        let gl = unsafe {
            glow::Context::from_loader_function(|name| {
                let found = egl.get_proc_address(name);
                found.map_or(ptr::null(), |function| function as *const c_void)
            })
        };
        let image_to_texture = egl
            .get_proc_address("glEGLImageTargetTexture2DOES")
            .filter(|_| gl.supported_extensions().contains("GL_OES_EGL_image"))
            .context("the driver does not draw on memory that is shared")?;
        // SAFETY: the function has this type in `GL_OES_EGL_image`.
        let image_to_texture =
            unsafe { mem::transmute::<extern "system" fn(), ImageToTexture>(image_to_texture) };
        let chip = Self {
            gl,
            image_to_texture,
            targets: Vec::new(),
            display: owned,
            device,
        };
        // Some drivers only refuse once they are asked for memory.
        let target = chip.target(&Shape {
            number: 0,
            width: 64,
            height: 64,
        })?;
        chip.delete(&target);
        Ok(chip)
    }

    fn target(&self, shape: &Shape) -> anyhow::Result<Target> {
        let (width, height) = (shape.width, shape.height);
        let usage = BufferObjectFlags::RENDERING;
        let buffer = self
            .device
            .create_buffer_object(width, height, Format::Xrgb8888, usage)?;
        // SAFETY: the buffer is valid, and the image is only used while it is.
        let image = unsafe {
            self.display.egl.create_image(
                self.display.it,
                egl::Context::from_ptr(egl::NO_CONTEXT),
                NATIVE_PIXMAP,
                egl::ClientBuffer::from_ptr(gbm::AsRaw::as_raw(&buffer).cast_mut().cast()),
                &[egl::ATTRIB_NONE],
            )
        }?;
        let gl = &self.gl;
        // SAFETY: the context is current.
        let target = unsafe {
            let texture = gl.create_texture().map_err(anyhow::Error::msg)?;
            let framebuffer = gl.create_framebuffer().map_err(anyhow::Error::msg)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            (self.image_to_texture)(glow::TEXTURE_2D, image.as_ptr());
            gl.bind_texture(glow::TEXTURE_2D, None);
            Target {
                texture,
                framebuffer,
                buffer,
            }
        };
        // The texture keeps the memory.
        self.display.egl.destroy_image(self.display.it, image)?;
        // SAFETY: as above.
        let status = unsafe {
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target.framebuffer));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(target.texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            status
        };
        if status != glow::FRAMEBUFFER_COMPLETE {
            self.delete(&target);
            bail!("the driver does not draw on memory that is shared: {status:#x}");
        }
        Ok(target)
    }

    /// Not every driver makes who reads a picture wait until it is drawn.
    fn finish(&self) -> anyhow::Result<()> {
        // SAFETY: the context is current.
        unsafe {
            let fence = self.gl.fence_sync(glow::SYNC_GPU_COMMANDS_COMPLETE, 0);
            let fence = fence.map_err(anyhow::Error::msg)?;
            let flush = glow::SYNC_FLUSH_COMMANDS_BIT;
            let waited = self.gl.client_wait_sync(fence, flush, LONGEST);
            self.gl.delete_sync(fence);
            ensure!(
                matches!(waited, glow::ALREADY_SIGNALED | glow::CONDITION_SATISFIED),
                "the chip does not end a picture"
            );
        }
        Ok(())
    }

    fn delete(&self, target: &Target) {
        // SAFETY: the context is current, and both are of it.
        unsafe {
            self.gl.delete_framebuffer(target.framebuffer);
            self.gl.delete_texture(target.texture);
        }
    }

    fn clear(&mut self) {
        for target in mem::take(&mut self.targets) {
            self.delete(&target);
        }
    }
}

/// What gives a picture to another process.
fn share(buffer: &BufferObject<()>) -> anyhow::Result<(Layout, Vec<OwnedFd>)> {
    let places = 0..i32::try_from(buffer.plane_count())?;
    let planes = places.clone().map(|place| Plane {
        offset: buffer.offset(place),
        pitch: buffer.stride_for_plane(place),
    });
    let layout = Layout {
        modifier: Some(buffer.modifier())
            .filter(|it| *it != Modifier::Invalid)
            .map(u64::from),
        planes: planes.collect(),
    };
    let files = places.map(|place| buffer.fd_for_plane(place));
    Ok((layout, files.collect::<Result<_, _>>()?))
}

impl Canvas for Chip {
    fn renderer(&self, mpv: &Mpv, board: &Board) -> anyhow::Result<Renderer> {
        let mut functions = sys::mpv_opengl_init_params {
            get_proc_address: Some(find),
            get_proc_address_ctx: ptr::from_ref(&self.display.egl).cast_mut().cast(),
        };
        let mut decoder = sys::mpv_opengl_drm_params_v2 {
            fd: -1,
            crtc_id: -1,
            connector_id: -1,
            atomic_request_ptr: ptr::null_mut(),
            render_fd: self.device.as_raw_fd(),
        };
        let renderer = Renderer::new(
            mpv,
            board,
            &[
                parameter(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
                    sys::MPV_RENDER_API_TYPE_OPENGL.as_ptr().cast_mut(),
                ),
                parameter(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                    &raw mut functions,
                ),
                parameter(
                    sys::mpv_render_param_type_MPV_RENDER_PARAM_DRM_DISPLAY_V2,
                    &raw mut decoder,
                ),
            ],
        );
        Ok(renderer?)
    }

    fn fit(&mut self, shape: Shape) -> anyhow::Result<(Told, Vec<OwnedFd>)> {
        self.clear();
        let (mut layouts, mut files) = (Vec::new(), Vec::new());
        for _ in 0..COUNT_ON_CHIP {
            let target = self.target(&shape)?;
            let shared = share(&target.buffer);
            self.targets.push(target);
            let (layout, its_files) = shared?;
            layouts.push(layout);
            files.extend(its_files);
        }
        Ok((Told::Buffers(shape, layouts), files))
    }

    fn count(&self) -> usize {
        self.targets.len()
    }

    fn draw(&self, renderer: &Renderer, shape: &Shape, place: usize) -> anyhow::Result<()> {
        let [w, h] = shape.sides();
        let mut target = sys::mpv_opengl_fbo {
            fbo: self.targets[place].framebuffer.0.get().try_into()?,
            w,
            h,
            internal_format: glow::RGBA8.cast_signed(),
        };
        renderer.draw(&[parameter(
            sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
            &raw mut target,
        )])?;
        self.finish()
    }
}

impl Drop for Chip {
    fn drop(&mut self) {
        self.clear();
    }
}

/// Called by libmpv while [`Renderer::new`] runs.
unsafe extern "C" fn find(egl: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: it is what was given with this function, and the name is a text.
    let (egl, name) = unsafe { (&*egl.cast::<Egl>(), CStr::from_ptr(name)) };
    let found = name.to_str().ok().and_then(|it| egl.get_proc_address(it));
    found.map_or(ptr::null_mut(), |function| function as *mut c_void)
}
