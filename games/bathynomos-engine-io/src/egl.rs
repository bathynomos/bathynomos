//! The OpenGL ES context, and the Wayland surfaces it draws to.
//!
//! EGL takes raw Wayland pointers, so this module is the only place that
//! hands them over.
#![allow(unsafe_code)]

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::mem;
use std::os::unix::ffi::OsStrExt as _;
use std::path::PathBuf;
use std::rc::Rc;

use anyhow::Context as _;
use glow::HasContext as _;
use khronos_egl as egl;
use wayland_client::Connection;
use wayland_client::Proxy;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_egl::WlEglSurface;

/// `EGL_PLATFORM_WAYLAND_KHR`, from `EGL_KHR_platform_wayland`.
const PLATFORM_WAYLAND: egl::Enum = 0x31D8;

/// `EGL_DEVICE_EXT`, from `EGL_EXT_device_query`.
const DEVICE: egl::Int = 0x322C;
/// `EGL_DRM_RENDER_NODE_FILE_EXT`, from `EGL_EXT_device_drm_render_node`.
const RENDER_NODE_FILE: egl::Int = 0x3377;

/// `eglQueryDisplayAttribEXT`.
type QueryDisplay = unsafe extern "system" fn(*mut c_void, egl::Int, *mut egl::Attrib) -> u32;
/// `eglQueryDeviceStringEXT`.
type QueryDevice = unsafe extern "system" fn(*mut c_void, egl::Int) -> *const c_char;

type Instance = egl::Instance<egl::Static>;

/// What the driver says of the GPU.
pub struct Description {
    /// The GPU and its driver, in their own words.
    pub name: String,
    /// The longest side of a picture that it draws, in pixels.
    pub largest_picture: u32,
}

/// The configuration with the fewest bits for each pixel, eight for each
/// colour. EGL lists the deepest colours first, which not every display shows
/// without a conversion.
fn choose_config(egl: &Instance, display: egl::Display) -> anyhow::Result<egl::Config> {
    let mut configs = Vec::with_capacity(
        egl.get_config_count(display)
            .context("cannot count the EGL configurations")?,
    );
    egl.choose_config(
        display,
        &[
            egl::SURFACE_TYPE,
            egl::WINDOW_BIT,
            egl::RENDERABLE_TYPE,
            egl::OPENGL_ES3_BIT,
            egl::RED_SIZE,
            8,
            egl::GREEN_SIZE,
            8,
            egl::BLUE_SIZE,
            8,
            egl::NONE,
        ],
        &mut configs,
    )
    .context("cannot choose an EGL configuration")?;
    let mut smallest = None;
    for config in configs {
        let size = egl
            .get_config_attrib(display, config, egl::BUFFER_SIZE)
            .context("cannot read an EGL configuration")?;
        if smallest.is_none_or(|(least, _)| size < least) {
            smallest = Some((size, config));
        }
    }
    let (_, config) = smallest.context("no EGL configuration renders OpenGL ES 3 to a window")?;
    Ok(config)
}

/// The OpenGL ES 3 context the host draws with, on every [`Surface`].
pub struct Gpu {
    egl: Instance,
    display: egl::Display,
    config: egl::Config,
    context: egl::Context,
    // Keeps the `wl_display` that `display` uses open; dropped last.
    _connection: Connection,
}

impl Gpu {
    /// Creates the context, current once a surface is made so.
    pub fn new(connection: &Connection) -> anyhow::Result<Gpu> {
        let egl = Instance::new(egl::Static);
        let native_display = connection.backend().display_ptr().cast::<c_void>();
        // SAFETY: the pointer is the live `wl_display` of `connection`, which
        // `Gpu` keeps open until after EGL is terminated; the platform
        // matches it.
        let display = unsafe {
            egl.get_platform_display(PLATFORM_WAYLAND, native_display, &[egl::ATTRIB_NONE])
        }
        .context("no EGL display for the Wayland connection")?;
        egl.initialize(display).context("cannot initialize EGL")?;
        egl.bind_api(egl::OPENGL_ES_API)
            .context("EGL has no OpenGL ES")?;
        let config = choose_config(&egl, display)?;
        let context = egl
            .create_context(
                display,
                config,
                None,
                &[egl::CONTEXT_MAJOR_VERSION, 3, egl::NONE],
            )
            .context("cannot create an OpenGL ES 3 context")?;
        Ok(Gpu {
            egl,
            display,
            config,
            context,
            _connection: connection.clone(),
        })
    }

    /// Asks the driver about the GPU. The context is current without a surface afterwards.
    pub fn description(&self) -> anyhow::Result<Description> {
        self.egl
            .make_current(self.display, None, None, Some(self.context))
            .context("cannot make the OpenGL ES context current")?;
        // SAFETY: the context is current on this thread, and the functions are called
        // only now.
        let gl = unsafe { functions(&self.egl) };
        let (renderer, version) = gpu_strings(&gl);
        // SAFETY: the context is current.
        let largest = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) };
        Ok(Description {
            name: format!("{renderer}, {version}"),
            largest_picture: u32::try_from(largest)?,
        })
    }

    /// The display of the context, for what makes images of its own.
    pub fn display(&self) -> egl::Display {
        self.display
    }

    /// The file through which programs render with this GPU, such as `/dev/dri/renderD128`.
    /// `None` when the processor draws.
    pub fn render_node(&self) -> Option<PathBuf> {
        let extensions = self.egl.query_string(None, egl::EXTENSIONS).ok()?;
        extensions
            .to_str()
            .ok()?
            .split(' ')
            .find(|&extension| extension == "EGL_EXT_device_query")?;
        let query_display = self.egl.get_proc_address("eglQueryDisplayAttribEXT")?;
        let query_device = self.egl.get_proc_address("eglQueryDeviceStringEXT")?;
        // SAFETY: the extension is there, and gives the two functions these types. The display
        // is initialized, and its device lives as long as the process, with its texts. A name
        // that the device does not know gives a null text.
        unsafe {
            let query_display = mem::transmute::<extern "system" fn(), QueryDisplay>(query_display);
            let query_device = mem::transmute::<extern "system" fn(), QueryDevice>(query_device);
            let mut device: egl::Attrib = 0;
            if query_display(self.display.as_ptr(), DEVICE, &raw mut device) != egl::TRUE {
                return None;
            }
            let file = query_device(device as *mut c_void, RENDER_NODE_FILE);
            (!file.is_null())
                .then(|| PathBuf::from(OsStr::from_bytes(CStr::from_ptr(file).to_bytes())))
        }
    }

    /// Whether the context is current and draws to `surface`.
    fn is_current(&self, surface: egl::Surface) -> bool {
        self.egl.get_current_context() == Some(self.context)
            && self.egl.get_current_surface(egl::DRAW) == Some(surface)
    }

    fn make_current(&self, surface: egl::Surface) -> anyhow::Result<()> {
        if self.is_current(surface) {
            return Ok(());
        }
        self.egl
            .make_current(
                self.display,
                Some(surface),
                Some(surface),
                Some(self.context),
            )
            .context("cannot make the OpenGL ES context current")
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // Errors are irrelevant here: the process is leaving the display.
        let _ = self.egl.destroy_context(self.display, self.context);
        let _ = self.egl.terminate(self.display);
    }
}

/// The OpenGL ES functions of the current context.
///
/// # Safety
/// An OpenGL ES 3 context is current, and is again whenever they are called.
pub unsafe fn functions(egl: &Instance) -> glow::Context {
    // SAFETY: guaranteed by the caller; the loader returns the context's functions.
    unsafe {
        glow::Context::from_loader_function(|name| {
            egl.get_proc_address(name)
                .map_or(std::ptr::null(), |f| f as *const c_void)
        })
    }
}

/// What the current context reports of the GPU and its driver.
pub fn gpu_strings(gl: &glow::Context) -> (String, String) {
    // SAFETY: the context is current on this thread.
    unsafe {
        (
            gl.get_parameter_string(glow::RENDERER),
            gl.get_parameter_string(glow::VERSION),
        )
    }
}

/// A Wayland surface the context draws to. The objects made for one surface
/// belong to the context, and exist for the others too.
pub struct Surface {
    surface: egl::Surface,
    // Outlives `surface`, which draws into it.
    window: WlEglSurface,
    gl: Rc<glow::Context>,
    gpu: Rc<Gpu>,
}

impl Surface {
    /// Makes `surface` drawable at `width` x `height` pixels, and the context
    /// current on it.
    pub fn new(
        gpu: &Rc<Gpu>,
        surface: &WlSurface,
        width: i32,
        height: i32,
    ) -> anyhow::Result<Surface> {
        let window = WlEglSurface::new(surface.id(), width, height)
            .context("cannot create the EGL window")?;
        // SAFETY: `window` is a `wl_egl_window` of the same Wayland
        // connection as the display, and outlives the EGL surface (field
        // order and `Drop`).
        let egl_surface = unsafe {
            gpu.egl
                .create_window_surface(gpu.display, gpu.config, window.ptr().cast_mut(), None)
        }
        .context("cannot create the EGL window surface")?;
        gpu.make_current(egl_surface)?;
        // Presentation is paced by `wl_surface.frame`; a swap never waits.
        gpu.egl
            .swap_interval(gpu.display, 0)
            .context("cannot disable the swap interval")?;
        // SAFETY: the context is current on this thread, and its functions
        // are called only while it is.
        let gl = Rc::new(unsafe { functions(&gpu.egl) });
        Ok(Surface {
            surface: egl_surface,
            window,
            gl,
            gpu: Rc::clone(gpu),
        })
    }

    /// Has the context draw to this surface.
    pub fn make_current(&self) -> anyhow::Result<()> {
        self.gpu.make_current(self.surface)
    }

    /// The context's functions, for objects that delete themselves with them.
    pub fn gl(&self) -> &Rc<glow::Context> {
        &self.gl
    }

    /// Resizes the surface; takes effect at the next swap.
    pub fn resize(&self, width: i32, height: i32) {
        self.window.resize(width, height, 0, 0);
    }

    /// The size of the frame drawn since the last swap: still the former one
    /// if its buffer was taken before the surface was resized.
    pub fn drawn_size(&self) -> anyhow::Result<(i32, i32)> {
        let length = |attribute| {
            (self.gpu.egl)
                .query_surface(self.gpu.display, self.surface, attribute)
                .context("cannot read the size of the frame drawn")
        };
        Ok((length(egl::WIDTH)?, length(egl::HEIGHT)?))
    }

    /// Presents the frame drawn since the last swap and commits the surface.
    pub fn swap(&self) -> anyhow::Result<()> {
        self.make_current()?;
        self.gpu
            .egl
            .swap_buffers(self.gpu.display, self.surface)
            .context("cannot present a frame")
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        let gpu = &self.gpu;
        // Errors are irrelevant here: the process is leaving the display.
        if gpu.is_current(self.surface) {
            let _ = gpu.egl.make_current(gpu.display, None, None, None);
        }
        let _ = gpu.egl.destroy_surface(gpu.display, self.surface);
    }
}
